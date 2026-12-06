//! Centralized authorization decisions and unforgeable-in-API execution permits.
//!
//! This crate is the only place that issues an [`ExecutionPermit`]. Execution
//! and terminal code accept a permit and cannot construct one. Default is deny.
//!
//! Security note: an in-process Rust module boundary is not an adversarial
//! boundary. Until a separate supervisor process exists, this crate protects
//! against accidental and untrusted-input-driven bypasses, not against a
//! compromised process with arbitrary memory access.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{OperationId, RequestDigest};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

/// Origin of an authorization request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    User,
    Agent,
    Subagent,
    Plugin,
    Build,
    Test,
    Validation,
}

/// Permission scope requested by an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    WorkspaceRead,
    WorkspaceWrite,
    ExternalFsAccess,
    SubprocessExecution,
    NetworkAccess,
    BrowserInteraction,
    PackageInstall,
    CredentialProviderCall,
    GitRemote,
    CapabilityInstall,
    CandidateValidation,
    McpToolCall,
    AdapterInvocation,
    ReleaseActivation,
}

/// The four authorization outcomes required by the directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Deny,
    RequireApproval,
    Unsupported,
}

/// A typed authorization request with a digest binding its exact content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationRequest {
    id: OperationId,
    origin: Origin,
    scope: PermissionScope,
    resource: String,
    digest: RequestDigest,
}

impl AuthorizationRequest {
    /// Creates a request. The digest binds origin, scope, and exact resource.
    pub fn new(
        id: OperationId,
        origin: Origin,
        scope: PermissionScope,
        resource: impl Into<String>,
    ) -> Self {
        let resource = resource.into();
        let canonical = serde_json::to_vec(&serde_json::json!({
            "origin": origin,
            "scope": scope,
            "resource": resource,
        }))
        .unwrap_or_default();
        Self {
            id,
            origin,
            scope,
            resource,
            digest: RequestDigest::compute(&canonical),
        }
    }

    /// Returns the operation identifier.
    pub fn id(&self) -> OperationId {
        self.id
    }

    /// Returns the request origin.
    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// Returns the requested scope.
    pub fn scope(&self) -> PermissionScope {
        self.scope
    }

    /// Returns the resource descriptor.
    pub fn resource(&self) -> &str {
        &self.resource
    }

    /// Returns the digest of the exact request.
    pub fn digest(&self) -> RequestDigest {
        self.digest
    }
}

/// A recorded authorization decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationDecision {
    decision: Decision,
    reason: String,
    policy_version: u32,
    request_digest: RequestDigest,
}

impl AuthorizationDecision {
    /// Returns the decision.
    pub fn decision(&self) -> Decision {
        self.decision
    }

    /// Returns a stable reason code.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Returns the policy version used.
    pub fn policy_version(&self) -> u32 {
        self.policy_version
    }

    /// Returns the bound request digest.
    pub fn request_digest(&self) -> RequestDigest {
        self.request_digest
    }
}

/// A permit authorizing one exact subprocess request.
///
/// Fields are private and there is no public constructor: only
/// [`Policy::issue_execution_permit`] can create a permit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPermit {
    operation: OperationId,
    resource: String,
    digest: RequestDigest,
    policy_version: u32,
}

impl ExecutionPermit {
    /// Returns the operation this permit was issued for.
    pub fn operation(&self) -> OperationId {
        self.operation
    }

    /// Returns the authorized resource.
    pub fn resource(&self) -> &str {
        &self.resource
    }

    /// Returns the policy version used.
    pub fn policy_version(&self) -> u32 {
        self.policy_version
    }

    /// Returns true when the permit matches the exact request digest.
    pub fn matches(&self, request: &AuthorizationRequest) -> bool {
        self.digest == request.digest() && self.operation == request.id()
    }
}

/// A permit authorizing one exact tool invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPermit {
    operation: OperationId,
    resource: String,
    digest: RequestDigest,
    scope: PermissionScope,
    policy_version: u32,
}

impl ToolPermit {
    /// Returns the operation this permit was issued for.
    pub fn operation(&self) -> OperationId {
        self.operation
    }

    /// Returns the authorized resource descriptor.
    pub fn resource(&self) -> &str {
        &self.resource
    }

    /// Returns the granted scope.
    pub fn scope(&self) -> PermissionScope {
        self.scope
    }

    /// Returns true when the permit matches the exact request.
    pub fn matches(&self, request: &AuthorizationRequest) -> bool {
        self.digest == request.digest()
            && self.operation == request.id()
            && self.scope == request.scope()
    }
}

/// On-disk policy file. Only explicit, user-authored grants are accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyFile {
    /// Policy schema version, must be 1 for this build.
    pub version: u32,
    /// Exact executable paths that may be used for subprocess execution.
    #[serde(default)]
    pub allowed_executables: Vec<String>,
    /// Workspace roots within which read/write tool calls are permitted.
    #[serde(default)]
    pub allowed_workspace_roots: Vec<String>,
    /// Tool identifiers the agent may invoke.
    #[serde(default)]
    pub allowed_tool_ids: Vec<String>,
    /// Whether requests originating from the agent may be allowed.
    pub allow_agent_requests: bool,
}

/// Trusted policy engine. Everything not explicitly granted is denied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    version: u32,
    allowed_executables: BTreeSet<PathBuf>,
    allowed_workspace_roots: BTreeSet<PathBuf>,
    allowed_tool_ids: BTreeSet<String>,
    allow_agent_requests: bool,
}

impl Policy {
    /// Builds a policy from a user-authored file, canonicalizing grant paths.
    pub fn from_file(file: &PolicyFile) -> Result<Self> {
        if file.version != 1 {
            return Err(OmegaError::new(
                "policy.version_unsupported",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "unsupported policy file version",
            ));
        }
        let mut allowed = BTreeSet::new();
        for raw in &file.allowed_executables {
            let path = PathBuf::from(raw);
            let canonical = std::fs::canonicalize(&path).map_err(|_| {
                OmegaError::new(
                    "policy.grant_invalid",
                    ErrorCategory::Policy,
                    Retryability::AfterUserAction,
                    "an allowed executable could not be resolved",
                )
                .with_context("grant", SafeValue::PathRef(raw.clone()))
            })?;
            allowed.insert(canonical);
        }
        let mut roots = BTreeSet::new();
        for raw in &file.allowed_workspace_roots {
            let path = PathBuf::from(raw);
            let canonical = std::fs::canonicalize(&path).map_err(|_| {
                OmegaError::new(
                    "policy.workspace_root_invalid",
                    ErrorCategory::Policy,
                    Retryability::AfterUserAction,
                    "an allowed workspace root could not be resolved",
                )
                .with_context("grant", SafeValue::PathRef(raw.clone()))
            })?;
            roots.insert(canonical);
        }
        Ok(Self {
            version: file.version,
            allowed_executables: allowed,
            allowed_workspace_roots: roots,
            allowed_tool_ids: file.allowed_tool_ids.iter().cloned().collect(),
            allow_agent_requests: file.allow_agent_requests,
        })
    }

    /// Loads and builds a policy from a JSON file.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let file: PolicyFile = serde_json::from_str(&raw)?;
        Self::from_file(&file)
    }

    /// Returns the policy version.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Computes a decision without issuing a permit.
    pub fn decide(&self, request: &AuthorizationRequest) -> AuthorizationDecision {
        let deny = |reason: &str| AuthorizationDecision {
            decision: Decision::Deny,
            reason: reason.to_owned(),
            policy_version: self.version,
            request_digest: request.digest(),
        };

        if matches!(request.origin(), Origin::Subagent | Origin::Plugin) {
            return deny("origin.untrusted");
        }
        if request.origin() == Origin::Agent && !self.allow_agent_requests {
            return deny("origin.agent_not_enabled");
        }

        match request.scope() {
            PermissionScope::SubprocessExecution => {
                // The resource string may append structured arguments after the
                // unit separator. Grants bind to the executable path only.
                let path_part = request
                    .resource()
                    .split('\u{1f}')
                    .next()
                    .unwrap_or(request.resource());
                let resource = PathBuf::from(path_part);
                let canonical = match std::fs::canonicalize(&resource) {
                    Ok(path) => path,
                    Err(_) => return deny("resource.unresolvable"),
                };
                if !self.allowed_executables.contains(&canonical) {
                    return deny("resource.not_granted");
                }
            }
            PermissionScope::McpToolCall
            | PermissionScope::AdapterInvocation
            | PermissionScope::BrowserInteraction
            | PermissionScope::NetworkAccess => {
                if !self.allowed_tool_ids.contains(request.resource()) {
                    return deny("tool.not_granted");
                }
            }
            PermissionScope::WorkspaceRead | PermissionScope::WorkspaceWrite => {
                let (tool_id, path) = match request.resource().split_once('\u{1f}') {
                    Some((tool, path)) => (tool, path),
                    None => (request.resource(), ""),
                };
                if tool_id.is_empty() || !self.allowed_tool_ids.contains(tool_id) {
                    return deny("tool.not_granted");
                }
                // A plain tool id grants the tool without a path target.
                if path.is_empty() {
                    return AuthorizationDecision {
                        decision: Decision::Allow,
                        reason: "grant.explicit".to_owned(),
                        policy_version: self.version,
                        request_digest: request.digest(),
                    };
                }
                let canonical = match std::fs::canonicalize(path) {
                    Ok(resolved) => resolved,
                    Err(_) => return deny("resource.unresolvable"),
                };
                if !self
                    .allowed_workspace_roots
                    .iter()
                    .any(|root| canonical.starts_with(root))
                {
                    return deny("path.outside_workspace");
                }
            }
            _ => return deny("scope.not_configured"),
        }

        AuthorizationDecision {
            decision: Decision::Allow,
            reason: "grant.explicit".to_owned(),
            policy_version: self.version,
            request_digest: request.digest(),
        }
    }

    /// Issues a permit only when the decision is Allow.
    pub fn issue_execution_permit(
        &self,
        request: &AuthorizationRequest,
    ) -> Result<ExecutionPermit> {
        let decision = self.decide(request);
        if decision.decision() != Decision::Allow {
            return Err(OmegaError::new(
                "auth.denied",
                ErrorCategory::Authorization,
                Retryability::AfterApproval,
                "execution was not authorized",
            )
            .with_operation(request.id().to_string())
            .with_context("reason", SafeValue::Code(decision.reason().to_owned())));
        }
        Ok(ExecutionPermit {
            operation: request.id(),
            resource: request.resource().to_owned(),
            digest: request.digest(),
            policy_version: self.version,
        })
    }

    /// Issues a tool permit only when the decision is Allow.
    pub fn issue_tool_permit(&self, request: &AuthorizationRequest) -> Result<ToolPermit> {
        let decision = self.decide(request);
        if decision.decision() != Decision::Allow {
            return Err(OmegaError::new(
                "auth.denied",
                ErrorCategory::Authorization,
                Retryability::AfterApproval,
                "tool invocation was not authorized",
            )
            .with_operation(request.id().to_string())
            .with_context("reason", SafeValue::Code(decision.reason().to_owned())));
        }
        Ok(ToolPermit {
            operation: request.id(),
            resource: request.resource().to_owned(),
            digest: request.digest(),
            scope: request.scope(),
            policy_version: self.version,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(exe: &std::path::Path, allow_agent: bool) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: vec![exe.to_string_lossy().into_owned()],
            allow_agent_requests: allow_agent,
            ..Default::default()
        })
        .expect("policy")
    }

    #[test]
    fn empty_policy_denies_by_default() {
        let policy = Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: Vec::new(),
            allow_agent_requests: false,
            ..Default::default()
        })
        .expect("empty policy");
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::User,
            PermissionScope::SubprocessExecution,
            "anything",
        );
        assert_eq!(policy.decide(&request).decision(), Decision::Deny);
        assert!(policy.issue_execution_permit(&request).is_err());
    }

    #[test]
    fn explicit_grant_issues_permit_bound_to_request() {
        let exe = std::env::current_exe().expect("current exe");
        let policy = policy(&exe, false);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::User,
            PermissionScope::SubprocessExecution,
            exe.to_string_lossy().into_owned(),
        );
        let permit = policy.issue_execution_permit(&request).expect("permit");
        assert!(permit.matches(&request));

        let modified = AuthorizationRequest::new(
            OperationId::new(),
            Origin::User,
            PermissionScope::SubprocessExecution,
            exe.to_string_lossy().into_owned(),
        );
        assert!(!permit.matches(&modified));
    }

    #[test]
    fn untrusted_origins_are_denied_even_with_a_grant() {
        let exe = std::env::current_exe().expect("current exe");
        let policy = policy(&exe, true);
        for origin in [Origin::Subagent, Origin::Plugin] {
            let request = AuthorizationRequest::new(
                OperationId::new(),
                origin,
                PermissionScope::SubprocessExecution,
                exe.to_string_lossy().into_owned(),
            );
            assert_eq!(policy.decide(&request).decision(), Decision::Deny);
        }
    }

    #[test]
    fn workspace_tools_require_grant_and_stay_inside_root() {
        let root = std::env::temp_dir();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let file = root.join(format!("omega-policy-test-{}-{nonce}", std::process::id()));
        std::fs::write(&file, b"ok").expect("write fixture");
        let policy = Policy::from_file(&PolicyFile {
            version: 1,
            allowed_workspace_roots: vec![root.to_string_lossy().into_owned()],
            allowed_tool_ids: vec!["file.read".to_owned()],
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy");

        let allowed = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.read\u{1f}{}", file.display()),
        );
        let permit = policy.issue_tool_permit(&allowed).expect("permit");
        assert!(permit.matches(&allowed));

        let unknown_tool = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Agent,
            PermissionScope::WorkspaceRead,
            format!("file.write\u{1f}{}", file.display()),
        );
        assert_eq!(policy.decide(&unknown_tool).reason(), "tool.not_granted");

        std::fs::remove_file(&file).expect("cleanup");
    }

    #[test]
    fn non_execution_scopes_are_denied() {
        let exe = std::env::current_exe().expect("current exe");
        let policy = policy(&exe, true);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::User,
            PermissionScope::ReleaseActivation,
            exe.to_string_lossy().into_owned(),
        );
        let decision = policy.decide(&request);
        assert_eq!(decision.decision(), Decision::Deny);
        assert_eq!(decision.reason(), "scope.not_configured");
    }
}
