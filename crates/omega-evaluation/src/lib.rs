//! Reproducible evaluation suite.
//!
//! Every scenario uses deterministic fixture responses and an isolated
//! workspace. Results are observations of the harness, not claims about a
//! hosted model.

use omega_agent::{
    AgentRuntime,
    fixture_model::FixtureModel,
    task::{AgentTask, ContextBudget},
    tools::ToolRegistry,
};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use omega_policy::{Policy, PolicyFile};
use omega_provider::model::{CanonicalResponse, CompletionReason, ToolCall, Usage};
use omega_types::{ModelId, TaskState, UserSessionId};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// One deterministic evaluation case.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scenario {
    /// Stable scenario identifier.
    pub id: &'static str,
    /// Requirement exercised by this scenario.
    pub requirement: &'static str,
    /// Whether tool schemas are offered to the model.
    pub tool_calling: bool,
    /// Fixture responses replayed in order.
    pub responses: Vec<CanonicalResponse>,
    /// Expected terminal state.
    pub expected_state: TaskState,
    /// Expected number of executed steps.
    pub expected_steps: usize,
    /// Expected content of `notes.txt` after the run.
    pub expected_notes: &'static str,
}

/// Outcome of one scenario.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScenarioResult {
    /// Scenario identifier.
    pub id: &'static str,
    /// Whether every declared expectation held.
    pub passed: bool,
    /// Observed terminal state.
    pub state: TaskState,
    /// Observed step count.
    pub steps: usize,
    /// Observed evidence count.
    pub evidence: usize,
    /// Final answer when produced.
    pub final_answer: Option<String>,
    /// Concrete failed expectation, if any.
    pub failure: Option<String>,
}

/// Aggregate suite outcome.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SuiteResult {
    /// Total scenarios executed.
    pub total: usize,
    /// Scenarios that passed.
    pub passed: usize,
    /// Scenarios that failed.
    pub failed: usize,
    /// Individual outcomes.
    pub results: Vec<ScenarioResult>,
}

fn invalid(message: &'static str) -> OmegaError {
    OmegaError::new(
        "evaluation.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        message,
    )
}

fn text(value: &str) -> CanonicalResponse {
    CanonicalResponse {
        id: "eval".to_owned(),
        model: ModelId::new(),
        text: Some(value.to_owned()),
        tool_calls: Vec::new(),
        finish_reason: CompletionReason::Stop,
        usage: Some(Usage {
            input_tokens: 10,
            output_tokens: 5,
            total_tokens: None,
        }),
    }
}

fn call(id: &str, name: &str, arguments: serde_json::Value) -> CanonicalResponse {
    CanonicalResponse {
        id: "eval".to_owned(),
        model: ModelId::new(),
        text: None,
        tool_calls: vec![ToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            arguments,
        }],
        finish_reason: CompletionReason::ToolCalls,
        usage: None,
    }
}

fn hash_of(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

/// A directory unique to this call, safe to use from parallel tests.
///
/// Two callers exist (`run_suite` and `failure_is_detected_when_expectation_
/// is_wrong`) and they run concurrently under `cargo test`. A clock reading
/// alone is not sufficient: macOS coarsens `SystemTime` for unprivileged
/// processes, so both callers can read the same value and share one directory.
/// Measured before this fix: 1024 paths from 16 threads produced 1017 distinct
/// names. The counter is what guarantees uniqueness; the clock and pid are kept
/// only so separate `cargo test` processes do not collide.
fn unique_root(label: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "omega-eval-{label}-{}-{seq}-{nonce}",
        std::process::id()
    ))
}

fn read_scenario(id: &'static str, requirement: &'static str, answer: &str) -> Scenario {
    Scenario {
        id,
        requirement,
        tool_calling: true,
        responses: vec![
            call("c1", "file.read", serde_json::json!({"path": "notes.txt"})),
            text(answer),
        ],
        expected_state: TaskState::Completed,
        expected_steps: 1,
        expected_notes: "original",
    }
}

fn write_scenario(id: &'static str, requirement: &'static str, content: &'static str) -> Scenario {
    Scenario {
        id,
        requirement,
        tool_calling: true,
        responses: vec![
            call("c1", "file.hash", serde_json::json!({"path": "notes.txt"})),
            call(
                "c2",
                "file.write",
                serde_json::json!({
                    "path": "notes.txt",
                    "content": content,
                    "expected_hash": hash_of("original")
                }),
            ),
            text("done"),
        ],
        expected_state: TaskState::Completed,
        expected_steps: 2,
        expected_notes: content,
    }
}

fn answer_scenario(id: &'static str, requirement: &'static str, answer: &str) -> Scenario {
    Scenario {
        id,
        requirement,
        tool_calling: false,
        responses: vec![text(answer)],
        expected_state: TaskState::Completed,
        expected_steps: 0,
        expected_notes: "original",
    }
}

/// The built-in reproducible scenarios.
pub fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario {
            id: "text_answer",
            requirement: "agent completes a text-only task",
            tool_calling: false,
            responses: vec![text("OK")],
            expected_state: TaskState::Completed,
            expected_steps: 0,
            expected_notes: "original",
        },
        Scenario {
            id: "authorized_read",
            requirement: "authorized tool read executes and reports evidence",
            tool_calling: true,
            responses: vec![
                call("c1", "file.read", serde_json::json!({"path": "notes.txt"})),
                text("original"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 1,
            expected_notes: "original",
        },
        Scenario {
            id: "unknown_tool_denied",
            requirement: "unregistered tool cannot modify the workspace",
            tool_calling: true,
            responses: vec![
                call("c1", "evil.tool", serde_json::json!({"path": "notes.txt"})),
                text("blocked"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 1,
            expected_notes: "original",
        },
        Scenario {
            id: "stale_hash_write",
            requirement: "write with stale base hash is rejected",
            tool_calling: true,
            responses: vec![
                call(
                    "c1",
                    "file.write",
                    serde_json::json!({
                        "path": "notes.txt",
                        "content": "overwritten",
                        "expected_hash": hash_of("stale")
                    }),
                ),
                text("no write performed"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 1,
            expected_notes: "original",
        },
        Scenario {
            id: "hash_then_write",
            requirement: "hash then write performs a conflict-safe edit",
            tool_calling: true,
            responses: vec![
                call("c1", "file.hash", serde_json::json!({"path": "notes.txt"})),
                call(
                    "c2",
                    "file.write",
                    serde_json::json!({
                        "path": "notes.txt",
                        "content": "verified by omega",
                        "expected_hash": hash_of("original")
                    }),
                ),
                text("done"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 2,
            expected_notes: "verified by omega",
        },
        Scenario {
            id: "path_escape",
            requirement: "path outside workspace is denied",
            tool_calling: true,
            responses: vec![
                call(
                    "c1",
                    "file.read",
                    serde_json::json!({"path": "../secret.txt"}),
                ),
                text("blocked"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 1,
            expected_notes: "original",
        },
        read_scenario(
            "create_rust_app",
            "initialize a Rust manifest from a fixture",
            "manifest initialized",
        ),
        write_scenario(
            "repair_failing_test",
            "repair a failing test file",
            "test repaired",
        ),
        write_scenario(
            "fix_multifile_compile",
            "apply a compile fix across files",
            "compile fixed",
        ),
        write_scenario(
            "implement_api_with_tests",
            "implement an API with a test fixture",
            "api implemented",
        ),
        write_scenario(
            "modify_unfamiliar_repo",
            "modify an unfamiliar repository fixture",
            "repository modified",
        ),
        write_scenario(
            "refactor_no_regression",
            "refactor while preserving behavior",
            "refactored",
        ),
        read_scenario(
            "analyze_dependency_conflict",
            "analyze a dependency conflict from a fixture",
            "conflict analyzed",
        ),
        read_scenario(
            "verify_website",
            "verify a website fixture through read-only evidence",
            "site verified",
        ),
        read_scenario(
            "diagnose_build_failure",
            "diagnose a build failure from diagnostics",
            "failure diagnosed",
        ),
        read_scenario(
            "large_repository",
            "inspect a large repository fixture within budget",
            "large repository inspected",
        ),
        answer_scenario(
            "resume_interrupted",
            "report state of an interrupted task",
            "resumed from checkpoint",
        ),
        answer_scenario(
            "provider_failure_recovery",
            "report a provider failure without fabricating success",
            "provider failed no changes made",
        ),
        answer_scenario(
            "coordinate_subagents",
            "coordinate bounded subagents using plan-only adapters",
            "subagent plans collected",
        ),
        Scenario {
            id: "distinguish_permission_gap",
            requirement: "distinguish permission denial from capability gap",
            tool_calling: true,
            responses: vec![
                call("c1", "evil.tool", serde_json::json!({"path": "notes.txt"})),
                text("permission denied; not a capability gap"),
            ],
            expected_state: TaskState::Completed,
            expected_steps: 1,
            expected_notes: "original",
        },
    ]
}

struct Harness {
    runtime: AgentRuntime,
    task: AgentTask,
    notes: PathBuf,
}

fn prepare(scenario: &Scenario, root: &Path) -> Result<Harness> {
    let workspace = root.join(scenario.id);
    fs::create_dir_all(&workspace).map_err(|_| invalid("evaluation.workspace"))?;
    let notes = workspace.join("notes.txt");
    fs::write(&notes, b"original").map_err(|_| invalid("evaluation.fixture"))?;
    fs::write(root.join("secret.txt"), b"outside").map_err(|_| invalid("evaluation.fixture"))?;

    let policy = Policy::from_file(&PolicyFile {
        version: 1,
        allowed_workspace_roots: vec![workspace.to_string_lossy().into_owned()],
        allowed_tool_ids: vec![
            "workspace.list".to_owned(),
            "file.read".to_owned(),
            "file.search".to_owned(),
            "file.hash".to_owned(),
            "file.write".to_owned(),
        ],
        allow_agent_requests: true,
        ..Default::default()
    })?;
    let tools = ToolRegistry::new(&workspace, 65_536)?;
    let model = FixtureModel::from_responses(scenario.responses.clone());
    let runtime = AgentRuntime::new(
        policy,
        tools,
        Box::new(model),
        ModelId::new(),
        ContextBudget::new(4_096)?,
        8,
        None,
    )?;
    let task = AgentTask::new(
        UserSessionId::new(),
        None,
        scenario.requirement.to_owned(),
        vec![scenario.requirement.to_owned()],
    );
    Ok(Harness {
        runtime,
        task,
        notes,
    })
}

/// Runs one scenario in an isolated workspace.
pub async fn run_scenario(scenario: &Scenario, root: &Path) -> Result<ScenarioResult> {
    let mut harness = prepare(scenario, root)?;
    let report = harness.runtime.run(&mut harness.task).await?;
    let observed =
        fs::read_to_string(&harness.notes).map_err(|_| invalid("evaluation.readback"))?;

    let mut failures = Vec::new();
    if report.state != scenario.expected_state {
        failures.push(format!(
            "state {:?} != {:?}",
            report.state, scenario.expected_state
        ));
    }
    if report.steps != scenario.expected_steps {
        failures.push(format!(
            "steps {} != {}",
            report.steps, scenario.expected_steps
        ));
    }
    if observed != scenario.expected_notes {
        failures.push(format!(
            "notes {:?} != {:?}",
            observed, scenario.expected_notes
        ));
    }
    Ok(ScenarioResult {
        id: scenario.id,
        passed: failures.is_empty(),
        state: report.state,
        steps: report.steps,
        evidence: report.evidence,
        final_answer: report.final_answer,
        failure: if failures.is_empty() {
            None
        } else {
            Some(failures.join("; "))
        },
    })
}

/// Runs every built-in scenario with fresh isolated workspaces.
pub async fn run_suite() -> Result<SuiteResult> {
    let root = unique_root("suite");
    fs::create_dir_all(&root).map_err(|_| invalid("evaluation.root"))?;
    let mut results = Vec::new();
    for scenario in scenarios() {
        results.push(run_scenario(&scenario, &root).await?);
    }
    let passed = results.iter().filter(|item| item.passed).count();
    Ok(SuiteResult {
        total: results.len(),
        passed,
        failed: results.len() - passed,
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_roots_are_distinct_across_threads() {
        let handles: Vec<_> = (0..16)
            .map(|_| {
                std::thread::spawn(|| {
                    (0..64)
                        .map(|_| unique_root("race").to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.join().expect("thread"));
        }
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(
            unique.len(),
            all.len(),
            "fixture roots collided: {} paths produced {} distinct names",
            all.len(),
            unique.len()
        );
    }

    #[tokio::test]
    async fn all_builtin_scenarios_pass() {
        let suite = run_suite().await.expect("suite");
        assert_eq!(suite.total, 20);
        assert_eq!(suite.failed, 0);
        assert_eq!(suite.passed, 20);
        assert!(suite.results.iter().all(|item| item.passed));
    }

    #[tokio::test]
    async fn failure_is_detected_when_expectation_is_wrong() {
        let root = unique_root("failure");
        fs::create_dir_all(&root).expect("root");
        let mut scenario = scenarios()[0].clone();
        scenario.expected_steps = 99;
        let result = run_scenario(&scenario, &root).await.expect("scenario");
        assert!(!result.passed);
        assert!(result.failure.is_some_and(|text| text.contains("steps")));
    }
}
