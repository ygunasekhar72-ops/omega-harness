//! Typed planning with explicit dependencies, milestones and replan history.
//!
//! A plan never grants permissions. It only describes intended work.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{PlanId, StepId, TaskId};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

/// Step lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Pending,
    Ready,
    Running,
    Completed,
    Blocked,
    Failed,
}

/// Risk classification used for approval and verification depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

/// One typed plan step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanStep {
    /// Stable identifier.
    pub id: StepId,
    /// Human-readable label.
    pub label: String,
    /// Steps that must complete first.
    pub dependencies: Vec<StepId>,
    /// Acceptance criteria for this step.
    pub acceptance: Vec<String>,
    /// Risk classification.
    pub risk: Risk,
    /// Current state.
    pub state: StepState,
}

impl PlanStep {
    /// Creates a pending step.
    pub fn new(label: impl Into<String>, dependencies: Vec<StepId>) -> Self {
        Self {
            id: StepId::new(),
            label: label.into(),
            dependencies,
            acceptance: Vec::new(),
            risk: Risk::Low,
            state: StepState::Pending,
        }
    }

    /// Adds an acceptance criterion.
    pub fn accepting(mut self, criterion: impl Into<String>) -> Self {
        self.acceptance.push(criterion.into());
        self
    }

    /// Sets the risk classification.
    pub fn with_risk(mut self, risk: Risk) -> Self {
        self.risk = risk;
        self
    }
}

/// A recorded reason for changing a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReplanRecord {
    /// Revision the change was applied to.
    pub from_revision: u32,
    /// Why the plan changed.
    pub reason: String,
    /// Number of new or replaced steps.
    pub changed_steps: usize,
    /// Creation timestamp.
    pub recorded_at_ms: u64,
}

/// A named milestone grouping steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Milestone {
    /// Milestone label.
    pub label: String,
    /// Steps included in this milestone.
    pub steps: Vec<StepId>,
}

/// A bounded, versioned plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    /// Plan identifier.
    pub id: PlanId,
    /// Originating task.
    pub task: TaskId,
    /// Monotonically increasing revision.
    pub revision: u32,
    /// Ordered steps; failed attempts remain in history via `replans`.
    pub steps: Vec<PlanStep>,
    /// Milestones.
    pub milestones: Vec<Milestone>,
    /// Replan records; never erased.
    pub replans: Vec<ReplanRecord>,
}

impl Plan {
    /// Creates an empty plan for a task.
    pub fn new(task: TaskId) -> Self {
        Self {
            id: PlanId::new(),
            task,
            revision: 1,
            steps: Vec::new(),
            milestones: Vec::new(),
            replans: Vec::new(),
        }
    }

    /// Adds a step, rejecting duplicate ids and dependency cycles.
    pub fn add_step(&mut self, step: PlanStep) -> Result<StepId> {
        if self.steps.iter().any(|existing| existing.id == step.id) {
            return Err(conflict("plan.duplicate_step", "step already exists"));
        }
        let known: BTreeSet<StepId> = self.steps.iter().map(|entry| entry.id).collect();
        if step.dependencies.iter().any(|id| !known.contains(id)) {
            return Err(conflict(
                "plan.unknown_dependency",
                "dependency is not part of this plan",
            ));
        }
        self.steps.push(step);
        if self.detect_cycle().is_some() {
            self.steps.pop();
            return Err(conflict("plan.cycle", "dependency graph contains a cycle"));
        }
        self.refresh_ready();
        Ok(self.steps.last().expect("pushed").id)
    }

    /// Returns a cycle path when the graph is cyclic.
    pub fn detect_cycle(&self) -> Option<Vec<StepId>> {
        let index: HashMap<StepId, usize> = self
            .steps
            .iter()
            .enumerate()
            .map(|(position, step)| (step.id, position))
            .collect();
        let mut visiting = vec![0u8; self.steps.len()];
        let mut path = Vec::new();
        for start in 0..self.steps.len() {
            if let Some(cycle) = walk(start, &self.steps, &index, &mut visiting, &mut path) {
                return Some(cycle);
            }
        }
        None
    }

    /// Recomputes which pending steps have all dependencies completed.
    pub fn refresh_ready(&mut self) -> &[PlanStep] {
        let completed: BTreeSet<StepId> = self
            .steps
            .iter()
            .filter(|step| step.state == StepState::Completed)
            .map(|step| step.id)
            .collect();
        for step in &mut self.steps {
            if step.state == StepState::Pending
                && step.dependencies.iter().all(|id| completed.contains(id))
            {
                step.state = StepState::Ready;
            }
        }
        &self.steps
    }

    /// Steps currently runnable.
    pub fn ready_steps(&self) -> Vec<&PlanStep> {
        self.steps
            .iter()
            .filter(|step| step.state == StepState::Ready)
            .collect()
    }

    /// Marks a ready step complete and refreshes dependents.
    pub fn complete_step(&mut self, id: StepId) -> Result<()> {
        let step = self
            .steps
            .iter_mut()
            .find(|candidate| candidate.id == id)
            .ok_or_else(|| conflict("plan.not_found", "step is not part of this plan"))?;
        if step.state != StepState::Ready && step.state != StepState::Running {
            return Err(conflict("plan.step_not_runnable", "step is not runnable"));
        }
        step.state = StepState::Completed;
        self.refresh_ready();
        Ok(())
    }

    /// Adds a milestone.
    pub fn add_milestone(&mut self, label: impl Into<String>, steps: Vec<StepId>) -> Result<()> {
        let known: BTreeSet<StepId> = self.steps.iter().map(|entry| entry.id).collect();
        if steps.iter().any(|id| !known.contains(id)) {
            return Err(conflict(
                "plan.milestone_step_unknown",
                "milestone step is unknown",
            ));
        }
        self.milestones.push(Milestone {
            label: label.into(),
            steps,
        });
        Ok(())
    }

    /// Records a replan while preserving prior attempts.
    pub fn replan(&mut self, reason: impl Into<String>, steps: Vec<PlanStep>) -> Result<()> {
        if steps.is_empty() {
            return Err(conflict(
                "plan.empty_replan",
                "replan must add at least one step",
            ));
        }
        for step in &steps {
            if !step.dependencies.is_empty() {
                return Err(conflict(
                    "plan.replan_dependency",
                    "replan steps must be roots; wire dependencies after insertion",
                ));
            }
        }
        self.replans.push(ReplanRecord {
            from_revision: self.revision,
            reason: reason.into(),
            changed_steps: steps.len(),
            recorded_at_ms: now_ms(),
        });
        for mut step in steps {
            step.state = StepState::Ready;
            self.steps.push(step);
        }
        self.revision += 1;
        Ok(())
    }

    /// Longest dependency chain length.
    pub fn critical_path_len(&self) -> usize {
        let index: HashMap<StepId, usize> = self
            .steps
            .iter()
            .enumerate()
            .map(|(position, step)| (step.id, position))
            .collect();
        let mut memo = vec![None; self.steps.len()];
        self.steps
            .iter()
            .enumerate()
            .map(|(position, _)| depth(position, &self.steps, &index, &mut memo))
            .max()
            .unwrap_or(0)
    }
}

fn depth(
    position: usize,
    steps: &[PlanStep],
    index: &HashMap<StepId, usize>,
    memo: &mut [Option<usize>],
) -> usize {
    if let Some(value) = memo[position] {
        return value;
    }
    let value = steps[position]
        .dependencies
        .iter()
        .filter_map(|id| index.get(id).copied())
        .map(|dependency| 1 + depth(dependency, steps, index, memo))
        .max()
        .unwrap_or(1);
    memo[position] = Some(value);
    value
}

fn walk(
    start: usize,
    steps: &[PlanStep],
    index: &HashMap<StepId, usize>,
    visiting: &mut [u8],
    path: &mut Vec<StepId>,
) -> Option<Vec<StepId>> {
    if visiting[start] == 2 {
        return None;
    }
    if visiting[start] == 1 {
        let position = path
            .iter()
            .position(|id| *id == steps[start].id)
            .unwrap_or(0);
        return Some(path[position..].to_vec());
    }
    visiting[start] = 1;
    path.push(steps[start].id);
    for dependency in &steps[start].dependencies {
        if let Some(&next) = index.get(dependency)
            && let Some(cycle) = walk(next, steps, index, visiting, path)
        {
            return Some(cycle);
        }
    }
    path.pop();
    visiting[start] = 2;
    None
}

fn conflict(code: &'static str, message: &'static str) -> OmegaError {
    OmegaError::new(code, ErrorCategory::Conflict, Retryability::Never, message)
        .with_context("detail", SafeValue::Text(code.to_owned()))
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

    #[test]
    fn dependencies_gate_readiness_and_critical_path() {
        let task = TaskId::new();
        let mut plan = Plan::new(task);
        let first = plan
            .add_step(PlanStep::new("inspect", Vec::new()).accepting("inventory produced"))
            .expect("first");
        let second = plan
            .add_step(PlanStep::new("implement", vec![first]))
            .expect("second");
        let third = plan
            .add_step(PlanStep::new("verify", vec![second]))
            .expect("third");
        assert_eq!(plan.ready_steps().len(), 1);
        assert_eq!(plan.critical_path_len(), 3);
        plan.complete_step(first).expect("complete first");
        assert_eq!(plan.ready_steps().len(), 1);
        plan.complete_step(second).expect("complete second");
        assert_eq!(plan.ready_steps()[0].id, third);
    }

    #[test]
    fn cycles_and_replan_history_are_preserved() {
        let mut plan = Plan::new(TaskId::new());
        let a = plan.add_step(PlanStep::new("a", Vec::new())).expect("a");
        let b = plan.add_step(PlanStep::new("b", vec![a])).expect("b");
        assert!(plan.add_step(PlanStep::new("c", vec![b])).is_ok());
        assert!(plan.detect_cycle().is_none());
        plan.replan("provider failed", vec![PlanStep::new("retry", Vec::new())])
            .expect("replan");
        assert_eq!(plan.revision, 2);
        assert_eq!(plan.replans.len(), 1);
        assert_eq!(plan.steps.len(), 4);
        assert_eq!(plan.replans[0].reason, "provider failed");
    }
}
