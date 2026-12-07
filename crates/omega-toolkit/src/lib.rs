//! One execution path for every catalogue tool.
//!
//! Every tool id returns a typed outcome. Local handlers do real work; tools
//! that need an external service return `toolkit.external_dependency_required`
//! with the exact dependency named, never a fake success.

pub mod handlers;
pub mod handlers_code;
pub mod handlers_db;
pub mod handlers_extra;
pub mod handlers_more;
pub mod handlers_systems;
pub mod network;

use omega_catalogue::Catalogue;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::{AuthorizationRequest, Origin, PermissionScope, ToolPermit};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// A tool invocation with structured arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRequest {
    /// Catalogue tool identifier.
    pub id: String,
    /// Structured arguments.
    pub arguments: Value,
    /// Workspace root used by path-based tools.
    pub workspace: PathBuf,
}

impl ToolRequest {
    /// Creates a request.
    pub fn new(id: impl Into<String>, arguments: Value, workspace: PathBuf) -> Self {
        Self {
            id: id.into(),
            arguments,
            workspace,
        }
    }
}

/// Observable tool result.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolOutput {
    /// Tool identifier.
    pub tool: String,
    /// Structured result.
    pub output: Value,
    /// Bounded human-readable summary.
    pub summary: String,
    /// Integrity metadata, when the tool produced an artifact.
    pub digest: Option<String>,
}

impl ToolOutput {
    /// Creates an output.
    pub fn new(tool: impl Into<String>, output: Value, summary: impl Into<String>) -> Self {
        let summary = summary.into();
        Self {
            tool: tool.into(),
            output,
            summary: summary.chars().take(500).collect(),
            digest: None,
        }
    }

    /// Attaches a digest.
    pub fn with_digest(mut self, digest: impl Into<String>) -> Self {
        self.digest = Some(digest.into());
        self
    }
}

/// Executes catalogue tools behind an authorization permit.
pub struct ToolExecutor {
    catalogue: Catalogue,
    state: handlers::ToolState,
}

impl ToolExecutor {
    /// Loads the catalogue and creates an executor.
    pub fn new(catalogue_root: &Path) -> Result<Self> {
        Ok(Self {
            catalogue: Catalogue::load(catalogue_root)?,
            state: handlers::ToolState::default(),
        })
    }

    /// Returns the catalogue used by this executor.
    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }

    /// Issues a permit with the scope declared by the catalogue entry.
    pub fn permit(
        &self,
        operation: omega_types::OperationId,
        id: &str,
        policy: &omega_policy::Policy,
    ) -> Result<ToolPermit> {
        let entry = self.catalogue.tool(id).ok_or_else(|| {
            denied(
                "toolkit.unknown_tool",
                "tool id is not in the validated catalogue",
            )
        })?;
        policy.issue_tool_permit(&AuthorizationRequest::new(
            operation,
            Origin::Agent,
            required_scope(entry, id),
            id,
        ))
    }

    /// Executes one tool. The permit must match the exact tool id and scope.
    pub fn execute(&self, request: &ToolRequest, permit: &ToolPermit) -> Result<ToolOutput> {
        let entry = self.catalogue.tool(&request.id).ok_or_else(|| {
            denied(
                "toolkit.unknown_tool",
                "tool id is not in the validated catalogue",
            )
        })?;
        let auth = AuthorizationRequest::new(
            permit.operation(),
            Origin::Agent,
            permit.scope(),
            &request.id,
        );
        if !permit.matches(&auth) || permit.resource() != request.id {
            return Err(denied(
                "auth.permit_mismatch",
                "permit does not authorize this tool",
            ));
        }
        if !entry.required_permissions.is_empty()
            && !entry.required_permissions.contains(&permit.scope())
        {
            return Err(denied(
                "auth.scope_not_granted",
                "permit scope does not satisfy the tool's declared permissions",
            )
            .with_context(
                "required",
                SafeValue::Code(format!("{:?}", entry.required_permissions)),
            ));
        }

        if let Some(output) = handlers::dispatch(&request.id, request, &self.state)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = handlers_extra::dispatch(&request.id, request)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = handlers_db::dispatch(&request.id, request)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = handlers_code::dispatch(&request.id, request)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = handlers_more::dispatch(&request.id, request)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = handlers_systems::dispatch(&request.id, request, &self.state)? {
            let digest = format!(
                "{:x}",
                Sha256::digest(format!("{}:{}", request.id, output.output).as_bytes())
            );
            return Ok(output.with_digest(digest));
        }
        if let Some(output) = network::dispatch(&request.id, request)? {
            return Ok(output);
        }

        Err(OmegaError::new(
            "toolkit.external_dependency_required",
            ErrorCategory::Unsupported,
            Retryability::AfterUserAction,
            "tool has no local execution handler",
        )
        .with_context("tool", SafeValue::Text(request.id.clone()))
        .with_context("category", SafeValue::Text(entry.category_title.clone()))
        .with_context(
            "guidance",
            SafeValue::Text(external_guidance(entry.category)),
        ))
    }
}

fn external_guidance(category: u32) -> String {
    match category {
        5 => "requires configured web search and fetch providers",
        6 => "requires browser interaction through omega-browser",
        10 => "requires DAP debugger or platform debug adapter",
        11 => "requires a profiler for the target runtime",
        14 => "requires container and service integrations",
        15 => "requires configured network endpoints",
        23 => "requires authorized device or hardware access",
        _ => "requires an external integration selected by the user",
    }
    .to_owned()
}

/// Chooses the narrowest catalogue-declared scope that fits the tool id.
pub fn required_scope(entry: &omega_catalogue::ToolEntry, id: &str) -> PermissionScope {
    if entry.required_permissions.is_empty() {
        return PermissionScope::WorkspaceRead;
    }
    let mutating = [
        "write", "delete", "move", "rename", "create", "remove", "edit",
    ]
    .iter()
    .any(|word| id.contains(word));
    if mutating
        && entry
            .required_permissions
            .contains(&PermissionScope::WorkspaceWrite)
    {
        return PermissionScope::WorkspaceWrite;
    }
    entry.required_permissions[0]
}

fn denied(code: &'static str, message: &'static str) -> OmegaError {
    OmegaError::new(
        code,
        ErrorCategory::Authorization,
        Retryability::Never,
        message,
    )
}

/// Generates a tool permit using the catalogue-declared scope.
pub fn permit_for(
    operation: omega_types::OperationId,
    id: &str,
    catalogue: &Catalogue,
    policy: &omega_policy::Policy,
) -> Result<ToolPermit> {
    let entry = catalogue.tool(id).ok_or_else(|| {
        denied(
            "toolkit.unknown_tool",
            "tool id is not in the validated catalogue",
        )
    })?;
    policy.issue_tool_permit(&AuthorizationRequest::new(
        operation,
        Origin::Agent,
        required_scope(entry, id),
        id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::{Policy, PolicyFile};
    use serde_json::json;

    fn root() -> PathBuf {
        PathBuf::from("../../config/catalogue")
    }

    fn workspace(label: &str) -> PathBuf {
        // Tests in this module run in parallel. A PID-only name made them share
        // one fixture directory, so a sibling's cleanup removed the file this
        // test was about to write (Os error 5 on Windows). A clock reading alone
        // is no better: macOS coarsens SystemTime to microseconds, so two
        // threads can read the same value. The counter is what makes it unique.
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "omega-toolkit-{label}-{}-{seq}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create");
        std::fs::write(path.join("sample.txt"), b"omega toolkit sample").expect("write");
        path
    }

    fn policy() -> Policy {
        let ids: Vec<String> = Catalogue::load(&root())
            .expect("catalogue")
            .tools()
            .iter()
            .map(|item| item.id.clone())
            .collect();
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_tool_ids: ids,
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    #[test]
    fn every_catalogue_tool_has_a_dispatch_outcome() {
        let executor = ToolExecutor::new(&root()).expect("executor");
        let policy = policy();
        let workspace = workspace("catalogue");
        let mut executed = 0usize;
        let mut unsupported = 0usize;
        for entry in executor.catalogue().tools() {
            // Some scopes need a permit resource this catalogue-id test
            // cannot express. Denial is the correct fail-closed outcome.
            let permit = match permit_for(
                omega_types::OperationId::new(),
                &entry.id,
                executor.catalogue(),
                &policy,
            ) {
                Ok(permit) => permit,
                Err(err) => {
                    assert_eq!(err.code(), "auth.denied");
                    unsupported += 1;
                    continue;
                }
            };
            let request = ToolRequest::new(
                &entry.id,
                json!({"path": "sample.txt", "text": "omega toolkit sample", "value": 2}),
                workspace.clone(),
            );
            match executor.execute(&request, &permit) {
                Ok(output) => {
                    assert_eq!(output.tool, entry.id);
                    assert!(output.digest.is_some());
                    executed += 1;
                }
                Err(err) => {
                    assert!(
                        err.code().starts_with("toolkit.") && err.code() != "toolkit.unknown_tool",
                        "unexpected error for {}: {}",
                        entry.id,
                        err.code()
                    );
                    unsupported += 1;
                }
            }
        }
        assert_eq!(executed + unsupported, 468);
        assert!(executed >= 60, "expected a substantial local handler set");
        // An exercised mutating tool may have renamed or removed the fixture.
        let _ = std::fs::remove_dir_all(workspace);
    }

    #[test]
    fn declared_scope_is_required() {
        let executor = ToolExecutor::new(&root()).expect("executor");
        let policy = policy();
        let workspace = workspace("scope");
        let weak = policy
            .issue_tool_permit(&AuthorizationRequest::new(
                omega_types::OperationId::new(),
                Origin::Agent,
                PermissionScope::WorkspaceRead,
                "http_request",
            ))
            .expect("weak permit");
        let request = ToolRequest::new(
            "http_request",
            json!({"url": "https://example.invalid"}),
            workspace.clone(),
        );
        assert_eq!(
            executor.execute(&request, &weak).expect_err("scope").code(),
            "auth.scope_not_granted"
        );
        let strong = permit_for(
            omega_types::OperationId::new(),
            "http_request",
            executor.catalogue(),
            &policy,
        )
        .expect("network permit");
        assert_eq!(strong.scope(), PermissionScope::NetworkAccess);
        std::fs::remove_dir_all(workspace).expect("cleanup");
    }

    #[test]
    fn permit_mismatch_is_rejected() {
        let executor = ToolExecutor::new(&root()).expect("executor");
        let policy = policy();
        let workspace = workspace("mismatch");
        let permit = permit_for(
            omega_types::OperationId::new(),
            "read_file",
            executor.catalogue(),
            &policy,
        )
        .expect("permit");
        let request = ToolRequest::new("write_file", json!({"path": "x"}), workspace);
        assert_eq!(
            executor
                .execute(&request, &permit)
                .expect_err("mismatch")
                .code(),
            "auth.permit_mismatch"
        );
    }
}
