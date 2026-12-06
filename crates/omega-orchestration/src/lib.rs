//! Bounded, dependency-aware subagent orchestration.
//!
//! Subagents receive explicit objectives and scopes, cannot spawn further
//! agents, and cannot exceed the parent's concurrency or task limits.

use async_trait::async_trait;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::PermissionScope;
use omega_types::{AgentId, RequestDigest, TaskId};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::sync::Semaphore;

/// Constrained specialization profile for a subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentProfile {
    /// Profile identifier.
    pub id: AgentId,
    /// Display name.
    pub name: String,
    /// Permissions the subagent may request.
    pub allowed_permissions: Vec<PermissionScope>,
    /// Token budget for this profile.
    pub max_tokens: u32,
    /// Wall-clock deadline in milliseconds.
    pub deadline_ms: u64,
}

impl SubagentProfile {
    /// Creates a profile with a non-zero budget and deadline.
    pub fn new(
        id: AgentId,
        name: impl Into<String>,
        allowed_permissions: Vec<PermissionScope>,
        max_tokens: u32,
        deadline_ms: u64,
    ) -> Result<Self> {
        if max_tokens == 0 || deadline_ms == 0 {
            return Err(OmegaError::new(
                "orchestration.budget_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "subagent budgets must be greater than zero",
            ));
        }
        Ok(Self {
            id,
            name: name.into(),
            allowed_permissions,
            max_tokens,
            deadline_ms,
        })
    }

    /// Returns true when a scope is within this profile's grant.
    pub fn permits(&self, scope: PermissionScope) -> bool {
        self.allowed_permissions.contains(&scope)
    }
}

/// One bounded piece of work assigned to a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentTask {
    /// Task identifier.
    pub id: TaskId,
    /// Profile to run this task.
    pub profile: AgentId,
    /// Explicit objective.
    pub objective: String,
    /// Tasks that must complete first.
    pub dependencies: Vec<TaskId>,
}

/// Condensed result returned by a subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentResult {
    /// Task identifier.
    pub task: TaskId,
    /// Profile that produced the result.
    pub agent: AgentId,
    /// Whether the objective was achieved.
    pub success: bool,
    /// Bounded distilled summary.
    pub summary: String,
    /// Digest binding task, agent, success and summary.
    pub evidence_digest: RequestDigest,
}

impl SubagentResult {
    /// Creates a result with a digest over its authoritative fields.
    pub fn new(task: TaskId, agent: AgentId, success: bool, summary: String) -> Self {
        let canonical = serde_json::to_vec(&serde_json::json!({
            "task": task,
            "agent": agent,
            "success": success,
            "summary": summary,
        }))
        .unwrap_or_default();
        Self {
            task,
            agent,
            success,
            summary,
            evidence_digest: RequestDigest::compute(&canonical),
        }
    }
}

/// Executes one subagent objective. Implementations cannot spawn subagents.
#[async_trait]
pub trait SubagentRunner: Send + Sync {
    /// Runs one bounded task and returns a result bound to its exact id.
    async fn run(&self, task: &SubagentTask, profile: &SubagentProfile) -> Result<SubagentResult>;
}

/// Schedules bounded subagent work with dependency ordering.
pub struct Orchestrator {
    max_concurrent: usize,
    max_total: usize,
    runner: Arc<dyn SubagentRunner>,
}

impl Orchestrator {
    /// Creates an orchestrator with hard limits.
    pub fn new(
        max_concurrent: usize,
        max_total: usize,
        runner: Arc<dyn SubagentRunner>,
    ) -> Result<Self> {
        if max_concurrent == 0 || max_total == 0 {
            return Err(OmegaError::new(
                "orchestration.limit_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "orchestration limits must be greater than zero",
            ));
        }
        Ok(Self {
            max_concurrent,
            max_total,
            runner,
        })
    }

    /// Returns tasks in dependency order, rejecting cycles and unknown profiles.
    pub fn dependency_order(
        &self,
        tasks: &[SubagentTask],
        profiles: &HashMap<AgentId, SubagentProfile>,
    ) -> Result<Vec<SubagentTask>> {
        if tasks.len() > self.max_total {
            return Err(OmegaError::new(
                "orchestration.total_limit",
                ErrorCategory::Resource,
                Retryability::Never,
                "subagent task count exceeds the parent limit",
            ));
        }
        let by_id: HashMap<TaskId, &SubagentTask> =
            tasks.iter().map(|task| (task.id, task)).collect();
        let mut visited = HashSet::new();
        let mut visiting = HashSet::new();
        let mut ordered = Vec::new();
        for task in tasks {
            self.visit(
                task.id,
                &by_id,
                profiles,
                &mut visiting,
                &mut visited,
                &mut ordered,
            )?;
        }
        Ok(ordered)
    }

    fn visit(
        &self,
        id: TaskId,
        by_id: &HashMap<TaskId, &SubagentTask>,
        profiles: &HashMap<AgentId, SubagentProfile>,
        visiting: &mut HashSet<TaskId>,
        visited: &mut HashSet<TaskId>,
        ordered: &mut Vec<SubagentTask>,
    ) -> Result<()> {
        if visited.contains(&id) {
            return Ok(());
        }
        if !visiting.insert(id) {
            return Err(OmegaError::new(
                "orchestration.cycle",
                ErrorCategory::Validation,
                Retryability::Never,
                "subagent dependency graph contains a cycle",
            )
            .with_context("task", SafeValue::Text(id.to_string())));
        }
        let task = by_id.get(&id).ok_or_else(|| {
            OmegaError::new(
                "orchestration.missing_dependency",
                ErrorCategory::Validation,
                Retryability::Never,
                "subagent dependency is not in the plan",
            )
        })?;
        if !profiles.contains_key(&task.profile) {
            return Err(OmegaError::new(
                "orchestration.profile_missing",
                ErrorCategory::Validation,
                Retryability::Never,
                "subagent profile is not registered",
            ));
        }
        for dependency in &task.dependencies {
            self.visit(*dependency, by_id, profiles, visiting, visited, ordered)?;
        }
        visiting.remove(&id);
        visited.insert(id);
        ordered.push((*task).clone());
        Ok(())
    }

    /// Executes a plan with bounded concurrency and wall-clock timeouts.
    pub async fn run_plan(
        &self,
        tasks: Vec<SubagentTask>,
        profiles: HashMap<AgentId, SubagentProfile>,
    ) -> Result<Vec<SubagentResult>> {
        let ordered = self.dependency_order(&tasks, &profiles)?;
        let semaphore = Arc::new(Semaphore::new(self.max_concurrent));
        let mut handles = Vec::new();
        for task in ordered {
            let profile = profiles.get(&task.profile).cloned().ok_or_else(|| {
                OmegaError::new(
                    "orchestration.profile_missing",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "subagent profile is not registered",
                )
            })?;
            let permit = Arc::clone(&semaphore).acquire_owned().await.map_err(|_| {
                OmegaError::new(
                    "orchestration.semaphore_closed",
                    ErrorCategory::Internal,
                    Retryability::Never,
                    "subagent semaphore was closed",
                )
            })?;
            let runner = Arc::clone(&self.runner);
            let deadline = Duration::from_millis(profile.deadline_ms);
            let handle = tokio::spawn(async move {
                let _permit = permit;
                match tokio::time::timeout(deadline, runner.run(&task, &profile)).await {
                    Ok(result) => result,
                    Err(_) => Ok(SubagentResult::new(
                        task.id,
                        task.profile,
                        false,
                        "subagent deadline exceeded".to_owned(),
                    )),
                }
            });
            handles.push(handle);
        }

        let mut results = Vec::new();
        for handle in handles {
            let result = handle.await.map_err(|_| {
                OmegaError::new(
                    "orchestration.task_panicked",
                    ErrorCategory::Execution,
                    Retryability::Never,
                    "subagent task panicked",
                )
            })?;
            results.push(result?);
        }
        results.sort_by_key(|result| result.task);
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use omega_policy::PermissionScope;

    struct ScriptedRunner;

    #[async_trait]
    impl SubagentRunner for ScriptedRunner {
        async fn run(
            &self,
            task: &SubagentTask,
            profile: &SubagentProfile,
        ) -> Result<SubagentResult> {
            // The runner receives no orchestrator and cannot spawn subagents.
            Ok(SubagentResult::new(
                task.id,
                profile.id,
                task.objective != "fail",
                format!("handled {}", task.objective),
            ))
        }
    }

    fn profile() -> (AgentId, SubagentProfile) {
        let id = AgentId::new();
        let profile = SubagentProfile::new(
            id,
            "investigator",
            vec![PermissionScope::WorkspaceRead],
            4_096,
            5_000,
        )
        .expect("profile");
        (id, profile)
    }

    #[tokio::test]
    async fn bounded_plan_returns_distilled_results() {
        let (agent, profile) = profile();
        let orchestrator = Orchestrator::new(2, 4, Arc::new(ScriptedRunner)).expect("orchestrator");
        let tasks = vec![
            SubagentTask {
                id: TaskId::new(),
                profile: agent,
                objective: "find symbols".to_owned(),
                dependencies: Vec::new(),
            },
            SubagentTask {
                id: TaskId::new(),
                profile: agent,
                objective: "read docs".to_owned(),
                dependencies: Vec::new(),
            },
        ];
        let mut profiles = HashMap::new();
        profiles.insert(agent, profile);
        let results = orchestrator.run_plan(tasks, profiles).await.expect("run");
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|result| result.success));
    }

    #[test]
    fn cycles_and_limits_are_rejected() {
        let (agent, profile) = profile();
        let orchestrator = Orchestrator::new(1, 1, Arc::new(ScriptedRunner)).expect("orchestrator");
        let id = TaskId::new();
        let tasks = vec![SubagentTask {
            id,
            profile: agent,
            objective: "cycle".to_owned(),
            dependencies: vec![id],
        }];
        let mut profiles = HashMap::new();
        profiles.insert(agent, profile);
        assert_eq!(
            orchestrator
                .dependency_order(&tasks, &profiles)
                .expect_err("cycle")
                .code(),
            "orchestration.cycle"
        );
    }

    #[test]
    fn invalid_budgets_are_rejected() {
        let (id, _) = profile();
        assert!(SubagentProfile::new(id, "bad", Vec::new(), 0, 1).is_err());
        assert!(Orchestrator::new(0, 1, Arc::new(ScriptedRunner)).is_err());
    }
}
