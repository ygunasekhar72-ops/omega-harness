//! Versioned plugin manifests with explicit permission requests.
//!
//! A plugin manifest declares requested permissions. Only the user-controlled
//! registry can activate a plugin; manifests cannot grant themselves anything.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::PermissionScope;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Declared resource limits for a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLimits {
    /// Maximum memory bytes.
    pub max_memory_bytes: u64,
    /// Maximum execution milliseconds.
    pub max_runtime_ms: u64,
}

/// Versioned plugin manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Unique plugin name.
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Compatible harness API version.
    pub api_compatibility: String,
    /// Entry point descriptor.
    pub entry: String,
    /// Permissions the plugin requests.
    pub requested_permissions: Vec<PermissionScope>,
    /// Capability ids provided by the plugin.
    pub provides: Vec<String>,
    /// Supported platform labels.
    pub platforms: Vec<String>,
    /// Declared limits.
    pub limits: PluginLimits,
    /// Integrity digest supplied by the installer.
    pub integrity: String,
}

impl PluginManifest {
    /// Validates structural constraints at the boundary.
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty()
            || self.name.len() > 64
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(invalid("name", "must be lowercase alphanumeric or hyphen"));
        }
        if self.version.split('.').count() != 3
            || self
                .version
                .split('.')
                .any(|part| part.parse::<u64>().is_err())
        {
            return Err(invalid("version", "must be numeric semver (x.y.z)"));
        }
        if self.api_compatibility != "1" {
            return Err(invalid("api_compatibility", "unsupported API version"));
        }
        if self.entry.is_empty() {
            return Err(invalid("entry", "must not be empty"));
        }
        if self.integrity.len() < 8 {
            return Err(invalid("integrity", "digest appears missing"));
        }
        if self.limits.max_runtime_ms == 0 {
            return Err(invalid(
                "limits",
                "max_runtime_ms must be greater than zero",
            ));
        }
        Ok(())
    }

    /// Returns true when a requested permission is within the manifest's own requests.
    pub fn requests(&self, scope: PermissionScope) -> bool {
        self.requested_permissions.contains(&scope)
    }
}

/// Plugin lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginState {
    Discovered,
    Active,
    Disabled,
    Revoked,
    Quarantined,
}

/// Registry of known plugins and their user-granted state.
#[derive(Debug, Default)]
pub struct PluginRegistry {
    plugins: HashMap<String, (PluginManifest, PluginState, Vec<PermissionScope>)>,
}

impl PluginRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a validated manifest in `Discovered` state.
    pub fn register(&mut self, manifest: PluginManifest) -> Result<()> {
        manifest.validate()?;
        if self.plugins.contains_key(&manifest.name) {
            return Err(OmegaError::new(
                "plugin.duplicate",
                ErrorCategory::Conflict,
                Retryability::Never,
                "plugin is already registered",
            ));
        }
        self.plugins.insert(
            manifest.name.clone(),
            (manifest, PluginState::Discovered, Vec::new()),
        );
        Ok(())
    }

    /// Activates a plugin with an explicit grant subset. Requests are never auto-approved.
    pub fn activate(&mut self, name: &str, grants: Vec<PermissionScope>) -> Result<()> {
        let entry = self.plugins.get_mut(name).ok_or_else(|| {
            OmegaError::new(
                "plugin.not_found",
                ErrorCategory::NotFound,
                Retryability::Never,
                "plugin is not registered",
            )
        })?;
        if entry.1 == PluginState::Revoked || entry.1 == PluginState::Quarantined {
            return Err(OmegaError::new(
                "plugin.ineligible",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "plugin cannot be activated in its current state",
            ));
        }
        if grants.iter().any(|scope| !entry.0.requests(*scope)) {
            return Err(OmegaError::new(
                "plugin.grant_exceeds_request",
                ErrorCategory::Policy,
                Retryability::Never,
                "grant contains a permission the manifest did not request",
            ));
        }
        entry.1 = PluginState::Active;
        entry.2 = grants;
        Ok(())
    }

    /// Deactivates a plugin without deleting it.
    pub fn deactivate(&mut self, name: &str) -> Result<()> {
        let entry = self.plugins.get_mut(name).ok_or_else(not_found)?;
        entry.1 = PluginState::Disabled;
        Ok(())
    }

    /// Revokes a plugin permanently within this registry.
    pub fn revoke(&mut self, name: &str) -> Result<()> {
        let entry = self.plugins.get_mut(name).ok_or_else(not_found)?;
        entry.1 = PluginState::Revoked;
        entry.2.clear();
        Ok(())
    }

    /// Quarantines a plugin pending review.
    pub fn quarantine(&mut self, name: &str) -> Result<()> {
        let entry = self.plugins.get_mut(name).ok_or_else(not_found)?;
        entry.1 = PluginState::Quarantined;
        entry.2.clear();
        Ok(())
    }

    /// Returns the granted scopes for an active plugin.
    pub fn grants(&self, name: &str) -> Result<Vec<PermissionScope>> {
        let entry = self.plugins.get(name).ok_or_else(not_found)?;
        if entry.1 != PluginState::Active {
            return Err(OmegaError::new(
                "plugin.inactive",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "plugin is not active",
            ));
        }
        Ok(entry.2.clone())
    }

    /// Returns the capability ids provided by an active plugin.
    pub fn capabilities(&self, name: &str) -> Result<Vec<String>> {
        let _ = self.grants(name)?;
        Ok(self.plugins.get(name).expect("checked").0.provides.clone())
    }

    /// Returns the state of a plugin.
    pub fn state(&self, name: &str) -> Result<PluginState> {
        Ok(self.plugins.get(name).ok_or_else(not_found)?.1)
    }
}

fn not_found() -> OmegaError {
    OmegaError::new(
        "plugin.not_found",
        ErrorCategory::NotFound,
        Retryability::Never,
        "plugin is not registered",
    )
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "plugin.invalid_manifest",
        ErrorCategory::Validation,
        Retryability::AfterUserAction,
        "plugin manifest is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> PluginManifest {
        PluginManifest {
            name: "sample-plugin".to_owned(),
            version: "1.0.0".to_owned(),
            api_compatibility: "1".to_owned(),
            entry: "wasm:main".to_owned(),
            requested_permissions: vec![PermissionScope::WorkspaceRead],
            provides: vec!["sample.tool".to_owned()],
            platforms: vec!["windows".to_owned()],
            limits: PluginLimits {
                max_memory_bytes: 64 * 1024 * 1024,
                max_runtime_ms: 5_000,
            },
            integrity: "0123456789abcdef".to_owned(),
        }
    }

    #[test]
    fn manifest_validation_rejects_bad_fields() {
        assert!(manifest().validate().is_ok());
        let mut bad = manifest();
        bad.version = "not-semver".to_owned();
        assert_eq!(
            bad.validate().expect_err("version").code(),
            "plugin.invalid_manifest"
        );
    }

    #[test]
    fn plugin_cannot_self_grant_unrequested_permission() {
        let mut registry = PluginRegistry::new();
        registry.register(manifest()).expect("register");
        let err = registry
            .activate("sample-plugin", vec![PermissionScope::ReleaseActivation])
            .expect_err("grant must be rejected");
        assert_eq!(err.code(), "plugin.grant_exceeds_request");
        assert_eq!(
            registry.state("sample-plugin").expect("state"),
            PluginState::Discovered
        );
    }

    #[test]
    fn activation_grants_only_explicit_subset() {
        let mut registry = PluginRegistry::new();
        registry.register(manifest()).expect("register");
        registry
            .activate("sample-plugin", vec![PermissionScope::WorkspaceRead])
            .expect("activate");
        assert_eq!(registry.grants("sample-plugin").expect("grants").len(), 1);
        assert_eq!(
            registry.capabilities("sample-plugin").expect("caps").len(),
            1
        );
        registry.revoke("sample-plugin").expect("revoke");
        assert!(registry.activate("sample-plugin", Vec::new()).is_err());
    }
}
