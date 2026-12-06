//! Typed identifiers, state machines, and core domain records for OMEGA.
//!
//! This crate is dependency-light: it depends only on pure data crates and the
//! error model. It performs no I/O and knows nothing about runtimes, providers,
//! or storage.

use omega_error::{ErrorCategory, OmegaError, Retryability};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, str::FromStr};
use uuid::Uuid;

/// Version of the serialized domain format produced by this crate.
pub const SCHEMA_VERSION: u32 = 1;

fn invalid_id() -> OmegaError {
    OmegaError::new(
        "id.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "value is not a valid identifier",
    )
}

macro_rules! define_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Creates a new, randomly generated identifier.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Returns the underlying UUID value.
            pub fn as_uuid(self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl FromStr for $name {
            type Err = OmegaError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s).map(Self).map_err(|_| invalid_id())
            }
        }
    };
}

define_id!(UserSessionId, "Identifies a user session.");
define_id!(ProjectId, "Identifies a user project.");
define_id!(WorkspaceId, "Identifies a workspace within a project.");
define_id!(ConversationId, "Identifies a conversation.");
define_id!(MessageId, "Identifies a single message.");
define_id!(TaskId, "Identifies a task.");
define_id!(PlanId, "Identifies a plan.");
define_id!(StepId, "Identifies a plan step.");
define_id!(AgentId, "Identifies an agent profile instance.");
define_id!(AgentRunId, "Identifies one execution of an agent.");
define_id!(ProviderId, "Identifies a configured provider.");
define_id!(ModelId, "Identifies a model within a provider.");
define_id!(
    ToolId,
    "Identifies a capability that performs an operation."
);
define_id!(SkillId, "Identifies a procedural knowledge package.");
define_id!(PluginId, "Identifies an installed plugin package.");
define_id!(
    CapabilityId,
    "Identifies an entry in the unified capability registry."
);
define_id!(ExecutionId, "Identifies a managed subprocess execution.");
define_id!(ProcessId, "Identifies a managed OS process.");
define_id!(TerminalSessionId, "Identifies a terminal session.");
define_id!(BrowserSessionId, "Identifies an isolated browser session.");
define_id!(OperationId, "Identifies an operation request.");
define_id!(EventId, "Identifies an event.");
define_id!(ApprovalId, "Identifies a human approval record.");
define_id!(CheckpointId, "Identifies a recoverable checkpoint.");
define_id!(ArtifactId, "Identifies a stored large artifact.");
define_id!(ImprovementId, "Identifies an improvement proposal.");
define_id!(
    CandidateId,
    "Identifies a candidate implementation revision."
);
define_id!(ValidationId, "Identifies a validation record.");
define_id!(ReleaseId, "Identifies a release artifact.");
define_id!(CorrelationId, "Correlates work across subsystems.");

/// Lifecycle of a task. Invalid transitions are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Created,
    ContextPreparing,
    Planning,
    Ready,
    Running,
    WaitingForApproval,
    WaitingForCapability,
    WaitingForSubagent,
    Verifying,
    Suspended,
    Completed,
    PartiallyCompleted,
    Failed,
    Cancelled,
    Interrupted,
}

impl TaskState {
    /// Returns true when the transition is permitted by the state machine.
    pub fn can_transition(self, next: Self) -> bool {
        use TaskState::{
            Cancelled, Completed, ContextPreparing, Created, Failed, Interrupted,
            PartiallyCompleted, Planning, Ready, Running, Suspended, Verifying, WaitingForApproval,
            WaitingForCapability, WaitingForSubagent,
        };
        matches!(
            (self, next),
            (Created, ContextPreparing | Cancelled)
                | (ContextPreparing, Planning | Failed | Cancelled)
                | (Planning, Ready | Failed | Cancelled)
                | (Ready, Running | Suspended | Cancelled)
                | (
                    Running,
                    WaitingForApproval
                        | WaitingForCapability
                        | WaitingForSubagent
                        | Verifying
                        | Suspended
                        | Completed
                        | PartiallyCompleted
                        | Failed
                        | Cancelled
                        | Interrupted
                )
                | (WaitingForApproval, Running | Cancelled | Interrupted)
                | (WaitingForCapability, Running | Cancelled | Interrupted)
                | (WaitingForSubagent, Running | Cancelled | Interrupted)
                | (
                    Verifying,
                    Completed | PartiallyCompleted | Failed | Cancelled
                )
                | (Suspended, Ready | Cancelled)
        )
    }

    /// Applies a permitted transition, returning a typed error otherwise.
    pub fn transition(self, next: Self) -> Result<Self, OmegaError> {
        if self.can_transition(next) {
            Ok(next)
        } else {
            Err(OmegaError::new(
                "state.transition_invalid",
                ErrorCategory::Policy,
                Retryability::Never,
                "task state transition is not permitted",
            )
            .with_context("from", super_safe_name(self))
            .with_context("to", super_safe_name(next)))
        }
    }

    /// Returns true when no further transitions are allowed.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed
                | Self::PartiallyCompleted
                | Self::Failed
                | Self::Cancelled
                | Self::Interrupted
        )
    }
}

fn super_safe_name(state: TaskState) -> omega_error::SafeValue {
    omega_error::SafeValue::Code(format!("{state:?}"))
}

/// Lifecycle of an approval record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalState {
    Pending,
    Granted,
    Denied,
    Expired,
    Consumed,
    Revoked,
}

/// A SHA-256 digest over canonical request bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestDigest([u8; 32]);

impl RequestDigest {
    /// Computes a digest over the supplied bytes.
    pub fn compute(bytes: &[u8]) -> Self {
        let array: [u8; 32] = Sha256::digest(bytes).into();
        Self(array)
    }

    /// Returns the digest bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// A structured action requested by the agent. Tool identifiers are typed,
/// never free-form strings produced by model output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRequest {
    id: OperationId,
    tool: ToolId,
    workspace: Option<WorkspaceId>,
    arguments: serde_json::Value,
}

impl ActionRequest {
    /// Creates an action request.
    pub fn new(
        id: OperationId,
        tool: ToolId,
        workspace: Option<WorkspaceId>,
        arguments: serde_json::Value,
    ) -> Self {
        Self {
            id,
            tool,
            workspace,
            arguments,
        }
    }

    /// Returns the operation identifier.
    pub fn id(&self) -> OperationId {
        self.id
    }

    /// Returns the requested tool identifier.
    pub fn tool(&self) -> ToolId {
        self.tool
    }

    /// Returns the target workspace, if any.
    pub fn workspace(&self) -> Option<WorkspaceId> {
        self.workspace
    }

    /// Returns the structured arguments.
    pub fn arguments(&self) -> &serde_json::Value {
        &self.arguments
    }

    /// Computes a digest binding the exact request, including its arguments.
    pub fn digest(&self) -> RequestDigest {
        let canonical = serde_json::to_vec(self).unwrap_or_default();
        RequestDigest::compute(&canonical)
    }
}

/// A human approval bound to one exact request digest and scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    id: ApprovalId,
    request_digest: RequestDigest,
    scope: String,
    policy_version: u32,
    expires_at_ms: u64,
    state: ApprovalState,
}

impl Approval {
    /// Creates an approval in the `Granted` state.
    pub fn new(
        id: ApprovalId,
        request_digest: RequestDigest,
        scope: impl Into<String>,
        policy_version: u32,
        expires_at_ms: u64,
    ) -> Self {
        Self {
            id,
            request_digest,
            scope: scope.into(),
            policy_version,
            expires_at_ms,
            state: ApprovalState::Granted,
        }
    }

    /// Returns the approval identifier.
    pub fn id(&self) -> ApprovalId {
        self.id
    }

    /// Returns the current state.
    pub fn state(&self) -> ApprovalState {
        self.state
    }

    /// Returns true when the approval has expired at the supplied time.
    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms >= self.expires_at_ms
    }

    /// Returns true when this approval authorizes the exact request, scope and
    /// policy version at the supplied time. Consumption is checked separately.
    pub fn matches(
        &self,
        request: &ActionRequest,
        scope: &str,
        policy_version: u32,
        now_ms: u64,
    ) -> bool {
        !self.is_expired(now_ms)
            && self.state == ApprovalState::Granted
            && self.request_digest == request.digest()
            && self.scope == scope
            && self.policy_version == policy_version
    }

    /// Consumes a granted approval. A second call is rejected as a replay.
    pub fn consume(&mut self) -> Result<(), OmegaError> {
        match self.state {
            ApprovalState::Granted => {
                self.state = ApprovalState::Consumed;
                Ok(())
            }
            ApprovalState::Consumed => Err(OmegaError::new(
                "approval.replay",
                ErrorCategory::Authorization,
                Retryability::AfterApproval,
                "approval has already been consumed",
            )),
            _ => Err(OmegaError::new(
                "approval.not_granted",
                ErrorCategory::Authorization,
                Retryability::AfterApproval,
                "approval is not in a granted state",
            )),
        }
    }
}

/// Trust classification of a capability descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustStatus {
    BuiltIn,
    Verified,
    Untrusted,
    Quarantined,
}

/// Lifecycle classification of a capability descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStatus {
    Active,
    Disabled,
    Deprecated,
    Revoked,
}

/// A versioned envelope for serialized domain records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versioned<T> {
    version: u32,
    payload: T,
}

impl<T> Versioned<T> {
    /// Wraps a payload with the current schema version.
    pub fn new(payload: T) -> Self {
        Self {
            version: SCHEMA_VERSION,
            payload,
        }
    }

    /// Returns the schema version.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Returns a reference to the payload.
    pub fn payload(&self) -> &T {
        &self.payload
    }

    /// Consumes the envelope and returns the payload.
    pub fn into_payload(self) -> T {
        self.payload
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_distinct_types() {
        let a = TaskId::new();
        let b = PlanId::new();
        assert_ne!(a.as_uuid(), b.as_uuid());
        let parsed: TaskId = a.to_string().parse().expect("valid uuid");
        assert_eq!(a, parsed);
        let bad: Result<TaskId, _> = "not-a-uuid".parse();
        assert!(bad.is_err());
        assert_eq!(bad.expect_err("must fail").code(), "id.invalid");
    }

    #[test]
    fn task_state_permits_only_declared_transitions() {
        assert_eq!(
            TaskState::Created.transition(TaskState::ContextPreparing),
            Ok(TaskState::ContextPreparing)
        );
        assert!(TaskState::Created.transition(TaskState::Completed).is_err());
        assert!(TaskState::Completed.transition(TaskState::Running).is_err());
        assert!(TaskState::Completed.is_terminal());
        assert!(!TaskState::Running.is_terminal());
    }

    #[test]
    fn approval_binds_to_exact_request_and_scope() {
        let tool: ToolId = ToolId::new();
        let op = OperationId::new();
        let request =
            ActionRequest::new(op, tool, None, serde_json::json!({"path": "src/main.rs"}));
        let digest = request.digest();
        let mut approval = Approval::new(ApprovalId::new(), digest, "workspace.write", 1, 10_000);

        assert!(approval.matches(&request, "workspace.write", 1, 9_999));
        assert!(!approval.matches(&request, "network", 1, 9_999));
        assert!(!approval.matches(&request, "workspace.write", 2, 9_999));
        assert!(!approval.matches(&request, "workspace.write", 1, 10_000));

        // A modified request (different arguments) must not match.
        let modified =
            ActionRequest::new(op, tool, None, serde_json::json!({"path": "src/other.rs"}));
        assert!(!approval.matches(&modified, "workspace.write", 1, 9_999));

        approval.consume().expect("first consume succeeds");
        assert_eq!(approval.state(), ApprovalState::Consumed);
        assert_eq!(
            approval.consume().expect_err("replay must fail").code(),
            "approval.replay"
        );
    }

    #[test]
    fn versioned_envelope_round_trips() {
        let envelope = Versioned::new("payload".to_owned());
        assert_eq!(envelope.version(), SCHEMA_VERSION);
        let json = serde_json::to_string(&envelope).expect("serialize");
        let back: Versioned<String> = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, envelope);
    }
}
