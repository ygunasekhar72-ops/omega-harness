//! Agent task records, evidence, checkpoints and context budgeting.

use omega_provider::model::Message;
use omega_types::{
    CheckpointId, ProjectId, RequestDigest, StepId, TaskId, TaskState, UserSessionId,
};
use serde::{Deserialize, Serialize};

/// One recorded agent action and its outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStep {
    /// Step identifier.
    pub id: StepId,
    /// Human-readable action description.
    pub description: String,
    /// Tool identifier, when the step invoked a tool.
    pub tool_id: Option<String>,
    /// Whether the step succeeded.
    pub success: bool,
    /// Wall-clock timestamp in milliseconds.
    pub timestamp_ms: u64,
}

/// Evidence bound to an exact operation and result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    /// Stable evidence identifier.
    pub id: StepId,
    /// Operation that produced the evidence.
    pub operation: String,
    /// Digest of the exact request and result.
    pub digest: RequestDigest,
    /// Whether the operation succeeded.
    pub success: bool,
    /// Bounded observation text.
    pub observation: String,
}

impl EvidenceRecord {
    /// Creates a record with a digest over operation, success and observation.
    pub fn new(
        id: StepId,
        operation: impl Into<String>,
        success: bool,
        observation: impl Into<String>,
    ) -> Self {
        let operation = operation.into();
        let observation = observation.into();
        let canonical = serde_json::to_vec(&serde_json::json!({
            "operation": operation,
            "success": success,
            "observation": observation,
        }))
        .unwrap_or_default();
        Self {
            id,
            operation,
            digest: RequestDigest::compute(&canonical),
            success,
            observation,
        }
    }
}

/// A user task under execution by the agent runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentTask {
    /// Task identifier.
    pub id: TaskId,
    /// Owning user session.
    pub session: UserSessionId,
    /// Owning project, when set.
    pub project: Option<ProjectId>,
    /// Original user objective, preserved unchanged.
    pub objective: String,
    /// Explicit acceptance requirements.
    pub requirements: Vec<String>,
    /// Current lifecycle state.
    pub state: TaskState,
    /// Conversation messages in order.
    pub messages: Vec<Message>,
    /// Executed steps.
    pub steps: Vec<AgentStep>,
    /// Verification evidence.
    pub evidence: Vec<EvidenceRecord>,
    /// Persisted checkpoint identifiers.
    pub checkpoints: Vec<CheckpointId>,
    /// Number of model turns used.
    pub turns: u32,
    /// Creation timestamp in milliseconds.
    pub created_at_ms: u64,
    /// Last update timestamp in milliseconds.
    pub updated_at_ms: u64,
}

impl AgentTask {
    /// Creates a task in the `Created` state.
    pub fn new(
        session: UserSessionId,
        project: Option<ProjectId>,
        objective: impl Into<String>,
        requirements: Vec<String>,
    ) -> Self {
        let now = now_ms();
        Self {
            id: TaskId::new(),
            session,
            project,
            objective: objective.into(),
            requirements,
            state: TaskState::Created,
            messages: Vec::new(),
            steps: Vec::new(),
            evidence: Vec::new(),
            checkpoints: Vec::new(),
            turns: 0,
            created_at_ms: now,
            updated_at_ms: now,
        }
    }

    /// Applies a checked state transition.
    pub fn transition(&mut self, next: TaskState) -> omega_error::Result<()> {
        self.state = self.state.transition(next)?;
        self.updated_at_ms = now_ms();
        Ok(())
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Explicit token budget for assembled context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBudget {
    /// Maximum estimated tokens for the assembled conversation.
    pub max_estimated_tokens: u32,
}

impl ContextBudget {
    /// Creates a budget, rejecting zero.
    pub fn new(max_estimated_tokens: u32) -> omega_error::Result<Self> {
        if max_estimated_tokens == 0 {
            return Err(omega_error::OmegaError::new(
                "context.budget_invalid",
                omega_error::ErrorCategory::Validation,
                omega_error::Retryability::Never,
                "context token budget must be greater than zero",
            ));
        }
        Ok(Self {
            max_estimated_tokens,
        })
    }

    /// Estimates tokens from characters. This is an estimate, not provider usage.
    pub fn estimate(messages: &[Message]) -> u32 {
        let characters: usize = messages
            .iter()
            .flat_map(|message| {
                message.parts.iter().map(|part| match part {
                    omega_provider::model::ContentPart::Text { text } => text.len(),
                    omega_provider::model::ContentPart::Image { url, .. } => url.len(),
                    omega_provider::model::ContentPart::File { name, data_ref } => {
                        name.len() + data_ref.len()
                    }
                })
            })
            .sum();
        u32::try_from(characters.div_ceil(4)).unwrap_or(u32::MAX)
    }

    /// Keeps the trusted system message plus the most recent messages that fit.
    pub fn fit(&self, system: String, messages: &[Message]) -> Vec<Message> {
        let system_message = Message::text(omega_provider::model::Role::System, system);
        let system_tokens = Self::estimate(std::slice::from_ref(&system_message));
        let mut selected = Vec::new();
        let mut used = system_tokens;
        for message in messages.iter().rev() {
            let tokens = Self::estimate(std::slice::from_ref(message));
            if used.saturating_add(tokens) > self.max_estimated_tokens {
                break;
            }
            used = used.saturating_add(tokens);
            selected.push(message.clone());
        }
        selected.reverse();
        let mut result = vec![system_message];
        result.extend(selected);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_starts_in_created_and_rejects_invalid_transition() {
        let mut task = AgentTask::new(UserSessionId::new(), None, "test", Vec::new());
        assert_eq!(task.state, TaskState::Created);
        assert!(task.transition(TaskState::ContextPreparing).is_ok());
        assert!(task.transition(TaskState::Completed).is_err());
    }

    #[test]
    fn evidence_digest_changes_with_content() {
        let id = StepId::new();
        let first = EvidenceRecord::new(id, "file.read", true, "ok");
        let second = EvidenceRecord::new(id, "file.read", true, "different");
        assert_ne!(first.digest, second.digest);
    }

    #[test]
    fn context_budget_keeps_recent_messages() {
        let budget = ContextBudget::new(40).expect("budget");
        let messages: Vec<Message> = (0..10)
            .map(|index| Message::text(omega_provider::model::Role::User, "x".repeat(40 + index)))
            .collect();
        let fitted = budget.fit("system".to_owned(), &messages);
        assert!(fitted.len() <= messages.len());
        assert_eq!(fitted[0].role, omega_provider::model::Role::System);
        assert!(ContextBudget::estimate(&fitted) <= 40);
    }
}
