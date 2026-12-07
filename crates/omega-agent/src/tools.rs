//! Minimal built-in workspace tools. Every invocation requires a `ToolPermit`.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::{PermissionScope, ToolPermit};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Bounded result of one tool invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// Observation text returned to the model.
    pub output: String,
    /// Number of output bytes retained.
    pub bytes: u64,
    /// True when output was explicitly truncated.
    pub truncated: bool,
}

/// Registry of built-in, read-only workspace tools.
pub struct ToolRegistry {
    root: PathBuf,
    max_output: u64,
}

impl ToolRegistry {
    /// Creates a registry rooted at an existing workspace directory.
    pub fn new(root: &Path, max_output: u64) -> Result<Self> {
        if max_output == 0 {
            return Err(invalid("max_output", "must be greater than zero"));
        }
        let canonical = std::fs::canonicalize(root)
            .map_err(|_| invalid("root", "workspace root could not be resolved"))?;
        Ok(Self {
            root: canonical,
            max_output,
        })
    }

    /// Returns the tool identifiers this registry can execute.
    pub fn names(&self) -> Vec<&'static str> {
        vec![
            "workspace.list",
            "file.read",
            "file.search",
            "file.hash",
            "file.write",
        ]
    }

    /// Returns the canonical workspace root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Executes a tool only when the permit matches the exact request.
    pub fn execute(
        &self,
        tool_id: &str,
        arguments: &Value,
        permit: &ToolPermit,
    ) -> Result<ToolResult> {
        if !self.names().contains(&tool_id) {
            return Err(invalid("tool_id", "tool is not registered"));
        }
        let required_scope = if tool_id == "file.write" {
            PermissionScope::WorkspaceWrite
        } else {
            PermissionScope::WorkspaceRead
        };
        if permit.scope() != required_scope {
            return Err(OmegaError::new(
                "tool.scope_mismatch",
                ErrorCategory::Authorization,
                Retryability::Never,
                "permit does not grant the required workspace scope",
            ));
        }
        let path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("path", "a path string is required"))?;
        let resolved = self.resolve(path)?;
        let (permitted_tool, permitted_path) = permit
            .resource()
            .split_once('\u{1f}')
            .ok_or_else(permit_mismatch)?;
        let permitted_canonical =
            std::fs::canonicalize(permitted_path).map_err(|_| permit_mismatch())?;
        if permitted_tool != tool_id || permitted_canonical != resolved {
            return Err(permit_mismatch());
        }
        let raw = match tool_id {
            "workspace.list" => self.list(&resolved)?,
            "file.read" => std::fs::read(&resolved).map_err(|_| {
                OmegaError::new(
                    "tool.read_failed",
                    ErrorCategory::Execution,
                    Retryability::Never,
                    "file could not be read",
                )
            })?,
            "file.search" => {
                let pattern = arguments
                    .get("pattern")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("pattern", "a pattern string is required"))?;
                self.search(&resolved, pattern)?.into_bytes()
            }
            // Read-only hash lets a model obtain the base version needed for a
            // conflict-safe `file.write` without computing a digest itself.
            "file.hash" => {
                let bytes = std::fs::read(&resolved).map_err(|_| {
                    OmegaError::new(
                        "tool.read_failed",
                        ErrorCategory::Execution,
                        Retryability::Never,
                        "file could not be read",
                    )
                })?;
                format!("hash={}", hash_bytes(&bytes)).into_bytes()
            }
            "file.write" => {
                let content = arguments
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("content", "a content string is required"))?;
                let expected = arguments
                    .get("expected_hash")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("expected_hash", "expected base hash is required"))?;
                self.write(&resolved, content, expected)?.into_bytes()
            }
            _ => return Err(invalid("tool_id", "tool is not registered")),
        };
        Ok(bound_output(raw, self.max_output))
    }

    fn resolve(&self, path: &str) -> Result<PathBuf> {
        let candidate = self.root.join(path);
        let canonical = std::fs::canonicalize(&candidate).map_err(|_| {
            OmegaError::new(
                "tool.path_unresolvable",
                ErrorCategory::Validation,
                Retryability::Never,
                "path does not exist inside the workspace",
            )
        })?;
        if !canonical.starts_with(&self.root) {
            return Err(OmegaError::new(
                "tool.path_escape",
                ErrorCategory::Authorization,
                Retryability::Never,
                "path escapes the authorized workspace",
            ));
        }
        Ok(canonical)
    }

    fn list(&self, path: &Path) -> Result<Vec<u8>> {
        let entries = std::fs::read_dir(path).map_err(|_| {
            OmegaError::new(
                "tool.list_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "directory could not be listed",
            )
        })?;
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names.join("\n").into_bytes())
    }

    fn search(&self, path: &Path, pattern: &str) -> Result<String> {
        let content = std::fs::read_to_string(path).map_err(|_| {
            OmegaError::new(
                "tool.read_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "file could not be read as UTF-8",
            )
        })?;
        let matches: Vec<String> = content
            .lines()
            .enumerate()
            .filter(|(_, line)| line.contains(pattern))
            .take(200)
            .map(|(index, line)| format!("{}: {line}", index + 1))
            .collect();
        Ok(matches.join("\n"))
    }

    fn write(&self, path: &Path, content: &str, expected_hash: &str) -> Result<String> {
        let current = std::fs::read(path).unwrap_or_default();
        let current_hash = hash_bytes(&current);
        if current_hash != expected_hash {
            return Err(OmegaError::new(
                "tool.conflict",
                ErrorCategory::Conflict,
                Retryability::AfterUserAction,
                "file changed since the expected base version; no write was performed",
            )
            .with_context("observed_hash", SafeValue::Code(current_hash)));
        }
        let temporary = path.with_extension(format!("omega-tmp-{}", std::process::id()));
        std::fs::write(&temporary, content).map_err(|_| {
            OmegaError::new(
                "tool.write_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "temporary file could not be written",
            )
        })?;
        std::fs::rename(&temporary, path).map_err(|_| {
            let _ = std::fs::remove_file(&temporary);
            OmegaError::new(
                "tool.write_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "atomic rename failed; original file was preserved",
            )
        })?;
        Ok(format!(
            "wrote {} bytes, new_hash={}",
            content.len(),
            hash_bytes(content.as_bytes())
        ))
    }
}

fn hash_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn bound_output(raw: Vec<u8>, limit: u64) -> ToolResult {
    let allowed = usize::try_from(limit).unwrap_or(usize::MAX);
    if raw.len() <= allowed {
        return ToolResult {
            bytes: raw.len() as u64,
            output: String::from_utf8_lossy(&raw).into_owned(),
            truncated: false,
        };
    }
    let mut retained = raw;
    retained.truncate(allowed);
    ToolResult {
        bytes: allowed as u64,
        output: format!(
            "{}\n[OUTPUT TRUNCATED at {allowed} bytes; full artifact not retained]",
            String::from_utf8_lossy(&retained)
        ),
        truncated: true,
    }
}

fn permit_mismatch() -> OmegaError {
    OmegaError::new(
        "auth.permit_mismatch",
        ErrorCategory::Authorization,
        Retryability::Never,
        "permit does not authorize this exact tool request",
    )
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "tool.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "tool request is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::{AuthorizationRequest, Decision, Origin, Policy, PolicyFile};
    use omega_types::OperationId;

    fn temp_dir(label: &str) -> PathBuf {
        // Counter first: a clock reading is not unique across threads on macOS.
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "omega-agent-{label}-{}-{seq}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        path
    }

    fn policy_for(root: &Path, tools: Vec<String>) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_workspace_roots: vec![root.to_string_lossy().into_owned()],
            allowed_tool_ids: tools,
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    #[test]
    fn matching_permit_executes_bounded_read() {
        let root = temp_dir("read");
        std::fs::write(root.join("sample.txt"), b"hello omega").expect("write");
        let registry = ToolRegistry::new(&root, 64).expect("registry");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let arguments = serde_json::json!({"path": "sample.txt"});
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", root.join("sample.txt").display()),
        );
        let permit = policy.issue_tool_permit(&request).expect("permit");
        let result = registry
            .execute("file.read", &arguments, &permit)
            .expect("execute");
        assert_eq!(result.output, "hello omega");
        assert!(!result.truncated);
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn permit_does_not_authorize_modified_arguments() {
        let root = temp_dir("modified");
        std::fs::write(root.join("a.txt"), b"a").expect("write");
        std::fs::write(root.join("b.txt"), b"b").expect("write");
        let registry = ToolRegistry::new(&root, 64).expect("registry");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", root.join("a.txt").display()),
        );
        let permit = policy.issue_tool_permit(&request).expect("permit");
        let err = registry
            .execute("file.read", &serde_json::json!({"path": "b.txt"}), &permit)
            .expect_err("modified path must be rejected");
        assert_eq!(err.code(), "auth.permit_mismatch");
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn path_outside_workspace_is_denied() {
        let root = temp_dir("inside");
        let outside = temp_dir("outside");
        std::fs::write(outside.join("secret.txt"), b"secret").expect("write");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", outside.join("secret.txt").display()),
        );
        let decision = policy.decide(&request);
        assert_eq!(decision.decision(), Decision::Deny);
        assert_eq!(decision.reason(), "path.outside_workspace");
        std::fs::remove_dir_all(&root).expect("cleanup root");
        std::fs::remove_dir_all(&outside).expect("cleanup outside");
    }

    #[test]
    fn write_requires_correct_base_hash_and_detects_conflicts() {
        let root = temp_dir("write");
        let file = root.join("notes.txt");
        std::fs::write(&file, b"original").expect("write");
        let registry = ToolRegistry::new(&root, 4096).expect("registry");
        let policy = policy_for(&root, vec!["file.write".to_owned()]);
        let absolute = format!("file.write\u{1f}{}", file.display());
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceWrite,
            absolute,
        );
        let permit = policy.issue_tool_permit(&request).expect("permit");

        let conflict = registry
            .execute(
                "file.write",
                &serde_json::json!({
                    "path": "notes.txt",
                    "content": "changed",
                    "expected_hash": hash_bytes(b"stale")
                }),
                &permit,
            )
            .expect_err("stale base must conflict");
        assert_eq!(conflict.code(), "tool.conflict");
        assert_eq!(std::fs::read(&file).expect("read"), b"original");

        let result = registry
            .execute(
                "file.write",
                &serde_json::json!({
                    "path": "notes.txt",
                    "content": "changed",
                    "expected_hash": hash_bytes(b"original")
                }),
                &permit,
            )
            .expect("write");
        assert!(result.output.contains("new_hash="));
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "changed");
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn large_output_is_explicitly_truncated() {
        let root = temp_dir("truncate");
        std::fs::write(root.join("large.txt"), vec![b'x'; 5_000]).expect("write");
        let registry = ToolRegistry::new(&root, 16).expect("registry");
        let policy = policy_for(&root, vec!["file.read".to_owned()]);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", root.join("large.txt").display()),
        );
        let permit = policy.issue_tool_permit(&request).expect("permit");
        let result = registry
            .execute(
                "file.read",
                &serde_json::json!({"path": "large.txt"}),
                &permit,
            )
            .expect("execute");
        assert!(result.truncated);
        assert_eq!(result.bytes, 16);
        std::fs::remove_dir_all(&root).expect("cleanup");
    }
}
