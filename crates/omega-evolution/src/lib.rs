//! Governed capability evolution: evidence, proposals, lifecycle and continuation.
//!
//! Agent-facing APIs can only create, inspect and attach evidence. Approval,
//! release and rollback exist only on the trusted API. An in-process module
//! boundary is not an adversarial boundary; a separate supervisor is required
//! before this claim can be strengthened.

use omega_capabilities::GapReason;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::PermissionScope;
use omega_types::{CandidateId, ImprovementId, ProjectId, ReleaseId, TaskId, ValidationId};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

/// Self-improvement permission level (directive section 39).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementLevel {
    Disabled,
    CapabilityProposals,
    ModularDevelopment,
    CoreEngineering,
}

impl ImprovementLevel {
    /// Parses a numeric level, rejecting values above 3.
    pub fn from_u8(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Disabled),
            1 => Ok(Self::CapabilityProposals),
            2 => Ok(Self::ModularDevelopment),
            3 => Ok(Self::CoreEngineering),
            _ => Err(OmegaError::new(
                "evolution.level_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "improvement level must be 0-3",
            )),
        }
    }

    /// Returns true when proposals may be created.
    pub fn permits_proposals(self) -> bool {
        self >= Self::CapabilityProposals
    }
}

/// Typed proposal lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalState {
    Draft,
    Submitted,
    UnderReview,
    DevelopmentAuthorized,
    CandidateAvailable,
    ValidationPending,
    ValidationFailed,
    ValidationPassed,
    ApprovalPending,
    Approved,
    Rejected,
    Withdrawn,
    Expired,
    Released,
    RolledBack,
}

impl ProposalState {
    /// Applies a checked transition.
    pub fn transition(self, next: Self) -> Result<Self> {
        let allowed = matches!(
            (self, next),
            (
                Self::Draft,
                Self::Submitted | Self::Withdrawn | Self::Expired
            ) | (
                Self::Submitted,
                Self::UnderReview | Self::Rejected | Self::Withdrawn
            ) | (
                Self::UnderReview,
                Self::DevelopmentAuthorized | Self::Rejected | Self::Withdrawn
            ) | (
                Self::DevelopmentAuthorized,
                Self::CandidateAvailable | Self::Rejected | Self::Withdrawn
            ) | (
                Self::CandidateAvailable,
                Self::ValidationPending | Self::Rejected | Self::Withdrawn
            ) | (
                Self::ValidationPending,
                Self::ValidationPassed | Self::ValidationFailed | Self::Rejected
            ) | (
                Self::ValidationFailed,
                Self::ValidationPending | Self::Rejected | Self::Withdrawn
            ) | (
                Self::ValidationPassed,
                Self::ApprovalPending | Self::Rejected
            ) | (Self::ApprovalPending, Self::Approved | Self::Rejected)
                | (Self::Approved, Self::Released | Self::RolledBack)
                | (Self::Released, Self::RolledBack)
        );
        if allowed {
            Ok(next)
        } else {
            Err(OmegaError::new(
                "evolution.transition_invalid",
                ErrorCategory::Policy,
                Retryability::Never,
                "improvement proposal transition is not permitted",
            )
            .with_context("from", SafeValue::Code(format!("{self:?}")))
            .with_context("to", SafeValue::Code(format!("{next:?}"))))
        }
    }
}

/// Evidence-backed capability gap report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityGapReport {
    /// Report identifier.
    pub id: ImprovementId,
    /// Task that encountered the gap.
    pub task: TaskId,
    /// Project context, when available.
    pub project: Option<ProjectId>,
    /// Classification; never inferred merely from model failure.
    pub reason: GapReason,
    /// Evidence supporting the classification.
    pub evidence: String,
    /// Number of capabilities searched before reporting.
    pub searched: u32,
    /// Creation timestamp in milliseconds.
    pub created_at_ms: u64,
}

/// An explicit improvement proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImprovementProposal {
    /// Proposal identifier.
    pub id: ImprovementId,
    /// Originating task.
    pub originating_task: TaskId,
    /// Project context.
    pub project: Option<ProjectId>,
    /// Gap evidence report.
    pub gap: CapabilityGapReport,
    /// Component targeted by the change.
    pub target_component: String,
    /// Current version of that component.
    pub current_version: String,
    /// Proposed change description.
    pub proposed_change: String,
    /// Expected benefit.
    pub expected_benefit: String,
    /// Alternatives considered.
    pub alternatives: Vec<String>,
    /// Required permissions.
    pub required_permissions: Vec<PermissionScope>,
    /// Dependency references.
    pub dependencies: Vec<String>,
    /// Compatibility impact.
    pub compatibility_impact: String,
    /// Security considerations.
    pub security_considerations: String,
    /// Resource requirements.
    pub resource_requirements: String,
    /// Acceptance criteria.
    pub acceptance_criteria: Vec<String>,
    /// Validation plan.
    pub validation_plan: String,
    /// Rollback requirements.
    pub rollback_requirements: String,
    /// Creation timestamp.
    pub created_at_ms: u64,
}

impl ImprovementProposal {
    /// Creates a proposal skeleton. Remaining fields are set by explicit builders.
    pub fn new(
        id: ImprovementId,
        originating_task: TaskId,
        project: Option<ProjectId>,
        gap: CapabilityGapReport,
        target_component: impl Into<String>,
    ) -> Self {
        Self {
            id,
            originating_task,
            project,
            gap,
            target_component: target_component.into(),
            current_version: String::new(),
            proposed_change: String::new(),
            expected_benefit: String::new(),
            alternatives: Vec::new(),
            required_permissions: Vec::new(),
            dependencies: Vec::new(),
            compatibility_impact: String::new(),
            security_considerations: String::new(),
            resource_requirements: String::new(),
            acceptance_criteria: Vec::new(),
            validation_plan: String::new(),
            rollback_requirements: String::new(),
            created_at_ms: now_ms(),
        }
    }

    /// Sets the current version and proposed change.
    pub fn with_change(
        mut self,
        current_version: impl Into<String>,
        proposed_change: impl Into<String>,
        expected_benefit: impl Into<String>,
    ) -> Self {
        self.current_version = current_version.into();
        self.proposed_change = proposed_change.into();
        self.expected_benefit = expected_benefit.into();
        self
    }

    /// Sets acceptance criteria.
    pub fn with_acceptance(mut self, criteria: Vec<String>) -> Self {
        self.acceptance_criteria = criteria;
        self
    }
}

/// Original task state preserved while an improvement is developed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskContinuation {
    /// Original task identifier.
    pub task: TaskId,
    /// Original requirements.
    pub requirements: Vec<String>,
    /// Completed steps.
    pub completed_steps: Vec<String>,
    /// Remaining steps.
    pub remaining_steps: Vec<String>,
    /// Relevant file revisions.
    pub file_revisions: Vec<String>,
    /// Verification state label.
    pub verification_state: String,
    /// Existing approvals.
    pub approvals: Vec<String>,
    /// Associated improvement proposal.
    pub proposal: ImprovementId,
    /// Resource budget label.
    pub budget: String,
}

impl TaskContinuation {
    /// Creates a continuation, preserving all supplied state verbatim.
    pub fn new(
        task: TaskId,
        proposal: ImprovementId,
        requirements: Vec<String>,
        remaining_steps: Vec<String>,
    ) -> Self {
        Self {
            task,
            requirements,
            completed_steps: Vec::new(),
            remaining_steps,
            file_revisions: Vec::new(),
            verification_state: String::new(),
            approvals: Vec::new(),
            proposal,
            budget: String::new(),
        }
    }

    /// Sets completed steps and file revisions.
    pub fn with_history(
        mut self,
        completed_steps: Vec<String>,
        file_revisions: Vec<String>,
    ) -> Self {
        self.completed_steps = completed_steps;
        self.file_revisions = file_revisions;
        self
    }

    /// Sets verification state, approvals and budget.
    pub fn with_state(
        mut self,
        verification_state: impl Into<String>,
        approvals: Vec<String>,
        budget: impl Into<String>,
    ) -> Self {
        self.verification_state = verification_state.into();
        self.approvals = approvals;
        self.budget = budget.into();
        self
    }

    /// Returns remaining steps by reference.
    pub fn pending_steps(&self) -> &[String] {
        &self.remaining_steps
    }
}

/// Proposal ledger. Persistable so governance survives CLI invocations.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ProposalStore {
    entries: HashMap<ImprovementId, (ImprovementProposal, ProposalState, Vec<String>)>,
    continuations: HashMap<ImprovementId, TaskContinuation>,
}

impl ProposalStore {
    /// Loads a ledger from JSON. A missing file yields an empty ledger.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        serde_json::from_str(&raw).map_err(|err| {
            OmegaError::new(
                "evolution.store_invalid",
                ErrorCategory::Storage,
                Retryability::Never,
                "proposal ledger is not valid JSON",
            )
            .with_context("detail", SafeValue::Code(err.to_string()))
        })
    }

    /// Atomically writes the ledger so a crash cannot leave a partial file.
    pub fn save(&self, path: &Path) -> Result<()> {
        let raw = serde_json::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("omega-tmp-{}", std::process::id()));
        std::fs::write(&temporary, raw)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }
}

/// Governance configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GovernanceConfig {
    /// Current permission level.
    pub level: ImprovementLevel,
}

impl Default for GovernanceConfig {
    fn default() -> Self {
        Self {
            level: ImprovementLevel::Disabled,
        }
    }
}

/// Agent-facing API. Deliberately has no approval or release methods.
pub struct AgentProposalApi {
    store: Arc<Mutex<ProposalStore>>,
    config: GovernanceConfig,
}

impl AgentProposalApi {
    /// Creates an API over a shared store.
    pub fn new(store: Arc<Mutex<ProposalStore>>, config: GovernanceConfig) -> Self {
        Self { store, config }
    }

    /// Reports a capability gap when the configured level permits proposals.
    pub fn report_gap(
        &self,
        task: TaskId,
        project: Option<ProjectId>,
        reason: GapReason,
        evidence: impl Into<String>,
        searched: u32,
    ) -> Result<CapabilityGapReport> {
        if !self.config.level.permits_proposals() {
            return Err(disabled());
        }
        Ok(CapabilityGapReport {
            id: ImprovementId::new(),
            task,
            project,
            reason,
            evidence: evidence.into(),
            searched,
            created_at_ms: now_ms(),
        })
    }

    /// Creates a draft proposal.
    pub fn create(&self, proposal: ImprovementProposal) -> Result<ImprovementId> {
        if !self.config.level.permits_proposals() {
            return Err(disabled());
        }
        let id = proposal.id;
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        if store.entries.contains_key(&id) {
            return Err(OmegaError::new(
                "evolution.duplicate",
                ErrorCategory::Conflict,
                Retryability::Never,
                "proposal already exists",
            ));
        }
        store
            .entries
            .insert(id, (proposal, ProposalState::Draft, Vec::new()));
        Ok(id)
    }

    /// Inspects a proposal and its state.
    pub fn inspect(&self, id: ImprovementId) -> Result<(ImprovementProposal, ProposalState)> {
        let store = self.store.lock().map_err(|_| poisoned())?;
        let (proposal, state, _) = store.entries.get(&id).ok_or_else(not_found)?;
        Ok((proposal.clone(), *state))
    }

    /// Attaches supporting evidence. Never changes the lifecycle state.
    pub fn attach_evidence(&self, id: ImprovementId, evidence: impl Into<String>) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let entry = store.entries.get_mut(&id).ok_or_else(not_found)?;
        entry.2.push(evidence.into());
        Ok(())
    }

    /// Records a continuation for an original task.
    pub fn record_continuation(&self, continuation: TaskContinuation) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        store
            .continuations
            .insert(continuation.proposal, continuation);
        Ok(())
    }

    /// Returns a stored continuation for review.
    pub fn continuation(&self, proposal: ImprovementId) -> Result<TaskContinuation> {
        let store = self.store.lock().map_err(|_| poisoned())?;
        store
            .continuations
            .get(&proposal)
            .cloned()
            .ok_or_else(not_found)
    }
}

/// Trusted API for review, validation, approval and release transitions.
pub struct TrustedProposalApi {
    store: Arc<Mutex<ProposalStore>>,
}

impl TrustedProposalApi {
    /// Creates a trusted API over a shared store.
    pub fn new(store: Arc<Mutex<ProposalStore>>) -> Self {
        Self { store }
    }

    /// Applies a checked lifecycle transition.
    pub fn transition(&self, id: ImprovementId, next: ProposalState) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let entry = store.entries.get_mut(&id).ok_or_else(not_found)?;
        entry.1 = entry.1.transition(next)?;
        Ok(())
    }

    /// Records candidate revision and validation identifiers as evidence.
    pub fn record_validation(
        &self,
        id: ImprovementId,
        candidate: CandidateId,
        validation: ValidationId,
        digest: impl Into<String>,
    ) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let entry = store.entries.get_mut(&id).ok_or_else(not_found)?;
        entry.2.push(format!(
            "candidate={candidate} validation={validation} digest={}",
            digest.into()
        ));
        Ok(())
    }

    /// Records a release identifier as evidence.
    pub fn record_release(&self, id: ImprovementId, release: ReleaseId) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let entry = store.entries.get_mut(&id).ok_or_else(not_found)?;
        entry.2.push(format!("release={release}"));
        Ok(())
    }

    /// Returns attached evidence.
    pub fn evidence(&self, id: ImprovementId) -> Result<Vec<String>> {
        let store = self.store.lock().map_err(|_| poisoned())?;
        Ok(store.entries.get(&id).ok_or_else(not_found)?.2.clone())
    }
}

fn disabled() -> OmegaError {
    OmegaError::new(
        "evolution.disabled",
        ErrorCategory::Policy,
        Retryability::AfterUserAction,
        "self-improvement is disabled at the configured level",
    )
}

fn not_found() -> OmegaError {
    OmegaError::new(
        "evolution.not_found",
        ErrorCategory::NotFound,
        Retryability::Never,
        "improvement proposal does not exist",
    )
}

fn poisoned() -> OmegaError {
    OmegaError::new(
        "evolution.store_poisoned",
        ErrorCategory::Storage,
        Retryability::Never,
        "proposal store was poisoned",
    )
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap(task: TaskId) -> CapabilityGapReport {
        CapabilityGapReport {
            id: ImprovementId::new(),
            task,
            project: None,
            reason: GapReason::MissingCapability,
            evidence: "searched 12 capabilities".to_owned(),
            searched: 12,
            created_at_ms: now_ms(),
        }
    }

    fn proposal(task: TaskId) -> ImprovementProposal {
        let gap = gap(task);
        let mut item = ImprovementProposal::new(gap.id, task, None, gap, "omega-agent::tools")
            .with_change(
                "0.1.0",
                "add an approved write adapter",
                "complete the task",
            )
            .with_acceptance(vec!["write succeeds".to_owned()]);
        item.required_permissions = vec![PermissionScope::WorkspaceWrite];
        item
    }

    #[test]
    fn level_zero_disables_proposals() {
        let store = Arc::new(Mutex::new(ProposalStore::default()));
        let api = AgentProposalApi::new(
            store,
            GovernanceConfig {
                level: ImprovementLevel::Disabled,
            },
        );
        assert_eq!(
            api.report_gap(TaskId::new(), None, GapReason::MissingCapability, "x", 1)
                .expect_err("disabled")
                .code(),
            "evolution.disabled"
        );
    }

    #[test]
    fn agent_api_has_no_release_path() {
        let store = Arc::new(Mutex::new(ProposalStore::default()));
        let api = AgentProposalApi::new(
            Arc::clone(&store),
            GovernanceConfig {
                level: ImprovementLevel::CoreEngineering,
            },
        );
        let task = TaskId::new();
        let item = proposal(task);
        let id = api.create(item).expect("create");
        let (_, state) = api.inspect(id).expect("inspect");
        assert_eq!(state, ProposalState::Draft);
        api.attach_evidence(id, " behavioural evaluation ")
            .expect("evidence");
        let (_, state) = api.inspect(id).expect("inspect after evidence");
        // Attaching evidence must not advance the lifecycle.
        assert_eq!(state, ProposalState::Draft);
        assert!(store.lock().expect("lock").continuations.is_empty());
    }

    #[test]
    fn invalid_transitions_are_rejected() {
        assert!(
            ProposalState::Draft
                .transition(ProposalState::Approved)
                .is_err()
        );
        assert!(
            ProposalState::ValidationPassed
                .transition(ProposalState::Released)
                .is_err()
        );
        assert!(
            ProposalState::Approved
                .transition(ProposalState::Released)
                .is_ok()
        );
    }

    #[test]
    fn trusted_api_controls_approval_and_records_validation() {
        let store = Arc::new(Mutex::new(ProposalStore::default()));
        let agent = AgentProposalApi::new(
            Arc::clone(&store),
            GovernanceConfig {
                level: ImprovementLevel::CapabilityProposals,
            },
        );
        let trusted = TrustedProposalApi::new(Arc::clone(&store));
        let task = TaskId::new();
        let id = agent.create(proposal(task)).expect("create");
        for target in [
            ProposalState::Submitted,
            ProposalState::UnderReview,
            ProposalState::DevelopmentAuthorized,
            ProposalState::CandidateAvailable,
            ProposalState::ValidationPending,
            ProposalState::ValidationPassed,
            ProposalState::ApprovalPending,
            ProposalState::Approved,
        ] {
            trusted.transition(id, target).expect("transition");
        }
        trusted
            .record_validation(id, CandidateId::new(), ValidationId::new(), "abc123")
            .expect("validation");
        let release = ReleaseId::new();
        trusted.record_release(id, release).expect("release");
        trusted
            .transition(id, ProposalState::Released)
            .expect("release transition");
        let evidence = trusted.evidence(id).expect("evidence");
        assert!(evidence.iter().any(|item| item.contains("digest=abc123")));
        assert!(evidence.iter().any(|item| item.contains("release=")));
    }

    #[test]
    fn continuation_preserves_original_task_state() {
        let store = Arc::new(Mutex::new(ProposalStore::default()));
        let api = AgentProposalApi::new(
            store,
            GovernanceConfig {
                level: ImprovementLevel::ModularDevelopment,
            },
        );
        let task = TaskId::new();
        let id = ImprovementId::new();
        api.record_continuation(
            TaskContinuation::new(
                task,
                id,
                vec!["original requirement".to_owned()],
                vec!["write file".to_owned()],
            )
            .with_history(
                vec!["read file".to_owned()],
                vec!["src/main.rs@abc".to_owned()],
            )
            .with_state("verified", vec!["approval-1".to_owned()], "1000 tokens"),
        )
        .expect("continuation");
        let restored = api.continuation(id).expect("restore");
        assert_eq!(restored.task, task);
        assert_eq!(restored.requirements, vec!["original requirement"]);
        assert_eq!(restored.pending_steps(), vec!["write file"]);
    }
}
