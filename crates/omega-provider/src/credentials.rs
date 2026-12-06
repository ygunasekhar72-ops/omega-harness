//! Credential references. Raw secrets never enter domain types, logs, or errors.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use omega_types::ProviderId;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fmt};

/// An opaque reference to a credential. Contains no secret value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CredentialRef {
    /// Provider the credential belongs to.
    pub provider: ProviderId,
    /// Store-specific key or environment variable name.
    pub key: String,
}

impl CredentialRef {
    /// Creates a credential reference.
    pub fn new(provider: ProviderId, key: impl Into<String>) -> Self {
        Self {
            provider,
            key: key.into(),
        }
    }
}

/// A source of secret values. Implementations must never log returned values.
pub trait SecretStore: Send + Sync {
    /// Resolves a reference to a secret value.
    fn get(&self, reference: &CredentialRef) -> Result<String>;
}

fn missing_credential() -> OmegaError {
    OmegaError::new(
        "credential.missing",
        ErrorCategory::Authorization,
        Retryability::AfterUserAction,
        "configured credential could not be resolved",
    )
}

/// Test/local store that holds values in memory. Debug output is redacted.
#[derive(Default)]
pub struct InMemorySecretStore {
    values: HashMap<String, String>,
}

impl InMemorySecretStore {
    /// Creates a store with one credential.
    pub fn with(provider: ProviderId, key: impl Into<String>, value: impl Into<String>) -> Self {
        let mut values = HashMap::new();
        values.insert(format!("{}:{}", provider, key.into()), value.into());
        Self { values }
    }

    /// Inserts a credential.
    pub fn insert(&mut self, reference: CredentialRef, value: impl Into<String>) {
        self.values.insert(
            format!("{}:{}", reference.provider, reference.key),
            value.into(),
        );
    }
}

impl SecretStore for InMemorySecretStore {
    fn get(&self, reference: &CredentialRef) -> Result<String> {
        self.values
            .get(&format!("{}:{}", reference.provider, reference.key))
            .cloned()
            .ok_or_else(missing_credential)
    }
}

impl fmt::Debug for InMemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InMemorySecretStore")
            .field("credentials", &self.values.len())
            .finish_non_exhaustive()
    }
}

/// Reads secrets from environment variables named by the reference key.
///
/// The OS credential store is not yet implemented; this adapter is explicit
/// and must not be used to write secrets to disk.
#[derive(Debug, Default)]
pub struct EnvSecretStore;

impl SecretStore for EnvSecretStore {
    fn get(&self, reference: &CredentialRef) -> Result<String> {
        std::env::var(&reference.key).map_err(|_| missing_credential())
    }
}

/// Reads a credential from a local file with owner-only permissions.
///
/// This is not an OS credential manager: on Windows it restricts the ACL to
/// the current user; on Unix it sets mode 0600. It is suitable for local-first
/// deployments where no OS vault is configured, and must not be described as
/// an OS credential store.
#[derive(Debug, Default)]
pub struct ProtectedFileSecretStore;

impl ProtectedFileSecretStore {
    /// Writes a credential to `path` with owner-only access.
    pub fn write(&self, path: &std::path::Path, value: &str) -> Result<()> {
        std::fs::write(path, value)?;
        restrict_to_owner(path)?;
        Ok(())
    }
}

impl SecretStore for ProtectedFileSecretStore {
    fn get(&self, reference: &CredentialRef) -> Result<String> {
        let value = std::fs::read_to_string(&reference.key)?;
        let value = value.trim();
        if value.is_empty() {
            return Err(missing_credential());
        }
        Ok(value.to_owned())
    }
}

#[cfg(unix)]
fn restrict_to_owner(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(windows)]
fn restrict_to_owner(path: &std::path::Path) -> Result<()> {
    use std::process::Command;
    // Account display names may not resolve in icacls (case/domain quirks).
    // Resolve the current user's SID instead, which is unambiguous.
    let sid = Command::new("whoami")
        .args(["/user"])
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| {
                    line.split_whitespace()
                        .find(|word| word.starts_with("S-1-5-"))
                })
                .map(str::to_owned)
        })
        .ok_or_else(|| {
            OmegaError::new(
                "credential.acl_failed",
                ErrorCategory::Storage,
                Retryability::AfterUserAction,
                "current user SID could not be resolved",
            )
        })?;
    let grant = format!("*{sid}:(R,W)");
    let status = Command::new("icacls")
        .arg(path)
        .args(["/inheritance:r", "/grant", &grant])
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        _ => Err(OmegaError::new(
            "credential.acl_failed",
            ErrorCategory::Storage,
            Retryability::AfterUserAction,
            "credential file ACL could not be restricted",
        )),
    }
}

#[cfg(not(any(unix, windows)))]
fn restrict_to_owner(_path: &std::path::Path) -> Result<()> {
    Err(OmegaError::new(
        "credential.unsupported_platform",
        ErrorCategory::Unsupported,
        Retryability::Never,
        "protected credential files are unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_never_appears_in_debug_or_serialization() {
        let provider = ProviderId::new();
        let store = InMemorySecretStore::with(provider, "key", "super-secret-value");
        let debug = format!("{store:?}");
        assert!(!debug.contains("super-secret-value"));
        let reference = CredentialRef::new(provider, "key");
        let serialized = serde_json::to_string(&reference).expect("serialize");
        assert!(!serialized.contains("super-secret-value"));
        assert_eq!(store.get(&reference).expect("secret"), "super-secret-value");
    }

    #[test]
    fn missing_credential_is_typed() {
        let store = InMemorySecretStore::default();
        let err = store
            .get(&CredentialRef::new(ProviderId::new(), "absent"))
            .expect_err("must fail");
        assert_eq!(err.code(), "credential.missing");
    }

    #[test]
    fn protected_file_store_resolves_credential_reference() {
        let path = std::env::temp_dir().join(format!(
            "omega-protected-credential-{}.txt",
            std::process::id()
        ));
        let store = ProtectedFileSecretStore;
        store.write(&path, "local-secret").expect("write");
        let provider = ProviderId::new();
        let reference = CredentialRef::new(provider, path.to_string_lossy().into_owned());
        assert_eq!(store.get(&reference).expect("get"), "local-secret");
        let debug = format!("{store:?}");
        assert!(!debug.contains("local-secret"));
        std::fs::remove_file(path).expect("cleanup");
    }
}
