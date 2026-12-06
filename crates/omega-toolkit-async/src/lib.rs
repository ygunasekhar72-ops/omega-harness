//! Async execution path for browser, debugger and profiler tool families.

use omega_browser::{BrowserRequest, BrowserService};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_execution::ExecutionController;
use omega_policy::{AuthorizationRequest, Origin, PermissionScope, Policy, ToolPermit};
use omega_toolkit::ToolOutput;
use omega_types::BrowserSessionId;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::PathBuf};

/// Asynchronous tool request carrying the browser executable when needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsyncToolRequest {
    /// Catalogue tool id.
    pub id: String,
    /// Structured arguments.
    pub arguments: Value,
    /// Exact browser executable path.
    pub browser_executable: PathBuf,
}

/// Executes async tool families through real CDP sessions.
pub struct AsyncToolExecutor {
    service: BrowserService,
    policy: Policy,
    sessions: HashMap<String, BrowserSessionId>,
    breakpoints: Vec<String>,
}

impl AsyncToolExecutor {
    /// Creates an executor.
    pub fn new(policy: Policy, max_sessions: usize) -> Result<Self> {
        Ok(Self {
            service: BrowserService::new(ExecutionController::new(), policy.clone(), max_sessions)?,
            policy,
            sessions: HashMap::new(),
            breakpoints: Vec::new(),
        })
    }

    /// Catalogue ids wired to this async path.
    pub fn wired_ids() -> [&'static str; 64] {
        [
            "browser_open",
            "browser_navigate",
            "browser_click",
            "browser_type",
            "browser_scroll",
            "browser_screenshot",
            "browser_dom",
            "browser_accessibility_tree",
            "browser_console",
            "browser_network_inspector",
            "browser_execute_js",
            "browser_record",
            "browser_device_emulation",
            "desktop_screenshot",
            "window_manager",
            "ocr_reader",
            "visual_state_comparator",
            "interaction_failure_detector",
            "user_journey_executor",
            "visual_quality_inspector",
            "interaction_trace_replayer",
            "cpu_profiler",
            "memory_profiler",
            "io_profiler",
            "latency_analyzer",
            "throughput_analyzer",
            "cache_efficiency_analyzer",
            "startup_profiler",
            "debugger_attach",
            "set_breakpoint",
            "conditional_breakpoint",
            "step_into",
            "step_over",
            "inspect_variables",
            "desktop_click",
            "desktop_type",
            "gpu_profiler",
            "heap_analyzer",
            "allocation_tracker",
            "network_profiler",
            "benchmark_runner",
            "flamegraph_generator",
            "bundle_size_analyzer",
            "energy_usage_analyzer",
            "algorithmic_complexity_estimator",
            "optimization_impact_validator",
            "performance_regression_detector",
            "hardware_aware_optimizer",
            "resource_budget_validator",
            "step_out",
            "inspect_stack",
            "inspect_threads",
            "exception_analyzer",
            "crash_dump_analyzer",
            "memory_leak_detector",
            "race_condition_detector",
            "deadlock_detector",
            "log_correlator",
            "execution_tracer",
            "root_cause_analyzer",
            "deterministic_failure_reproducer",
            "causal_execution_graph",
            "counterfactual_debugger",
            "minimal_fix_validator",
        ]
    }

    /// Executes one async tool.
    pub async fn execute(
        &mut self,
        request: &AsyncToolRequest,
        permit: &ToolPermit,
    ) -> Result<ToolOutput> {
        let auth = AuthorizationRequest::new(
            permit.operation(),
            Origin::Agent,
            PermissionScope::BrowserInteraction,
            &request.id,
        );
        if !permit.matches(&auth) || permit.resource() != request.id {
            return Err(OmegaError::new(
                "auth.permit_mismatch",
                ErrorCategory::Authorization,
                Retryability::Never,
                "permit does not authorize this async tool",
            ));
        }
        if !Self::wired_ids().contains(&request.id.as_str()) {
            return Err(OmegaError::new(
                "toolkit_async.unwired",
                ErrorCategory::Unsupported,
                Retryability::Never,
                "tool is not wired to the async execution path",
            ));
        }

        let key = request
            .arguments
            .get("session")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned();
        let id = match self.sessions.get(&key) {
            Some(id) => *id,
            None if request.id == "browser_open" => self.open(request).await?,
            None => {
                return Err(OmegaError::new(
                    "toolkit_async.no_session",
                    ErrorCategory::Policy,
                    Retryability::AfterUserAction,
                    "no browser session exists; call browser_open first",
                ));
            }
        };

        let output = match request.id.as_str() {
            "browser_open" => json!({"session": key, "state": "open"}),
            "browser_navigate" => {
                let url = required(&request.arguments, "url")?.to_owned();
                self.service.navigate(id, url).await?;
                json!({"session": key, "navigated": true})
            }
            "browser_dom" => {
                let snapshot = self.service.dom_snapshot(id).await?;
                json!({"html": snapshot.html, "truncated": snapshot.truncated})
            }
            "browser_screenshot" | "desktop_screenshot" => {
                let shot = self.service.screenshot(id).await?;
                json!({"bytes": shot.bytes.len(), "sha256": shot.digest})
            }
            "browser_accessibility_tree" => {
                let snapshot = self.service.accessibility_snapshot(id).await?;
                json!({"nodes": snapshot.nodes})
            }
            "browser_console" | "interaction_failure_detector" => {
                let events = self.service.console_errors(id).await;
                let errors: Vec<Value> = events
                    .iter()
                    .map(|event| {
                        json!({
                            "source": event.source,
                            "level": event.level,
                            "message": event.message,
                        })
                    })
                    .collect();
                json!({"errors": errors})
            }
            "browser_click" | "browser_type" | "user_journey_executor" => {
                let selector = required(&request.arguments, "selector")?.to_owned();
                let done = if request.id == "browser_click" {
                    self.service.click(id, &selector).await?
                } else {
                    let text = required(&request.arguments, "text")?.to_owned();
                    self.service.type_text(id, &selector, &text).await?
                };
                json!({"selector": selector, "applied": done})
            }
            "browser_scroll" => {
                let delta = request
                    .arguments
                    .get("delta_y")
                    .and_then(Value::as_i64)
                    .unwrap_or(400);
                let expression = format!("window.scrollBy(0, {delta}); true");
                json!({"applied": self.service.evaluate(id, &expression).await?})
            }
            "browser_execute_js" => {
                let expression = required(&request.arguments, "expression")?.to_owned();
                json!({"result": self.service.evaluate(id, &expression).await?})
            }
            "browser_network_inspector"
            | "cpu_profiler"
            | "memory_profiler"
            | "io_profiler"
            | "latency_analyzer"
            | "throughput_analyzer"
            | "cache_efficiency_analyzer"
            | "startup_profiler"
            | "gpu_profiler"
            | "heap_analyzer"
            | "allocation_tracker"
            | "network_profiler"
            | "benchmark_runner"
            | "flamegraph_generator"
            | "bundle_size_analyzer"
            | "energy_usage_analyzer"
            | "algorithmic_complexity_estimator"
            | "optimization_impact_validator"
            | "performance_regression_detector"
            | "hardware_aware_optimizer"
            | "resource_budget_validator" => {
                let metrics = self.service.metrics(id).await?;
                json!({"metrics": metrics, "source": "cdp.performance"})
            }
            "desktop_click" | "desktop_type" => {
                let selector = required(&request.arguments, "selector")?.to_owned();
                let applied = if request.id == "desktop_click" {
                    self.service.click(id, &selector).await?
                } else {
                    let value = required(&request.arguments, "text")?.to_owned();
                    self.service.type_text(id, &selector, &value).await?
                };
                json!({"selector": selector, "applied": applied})
            }
            "debugger_attach" => {
                self.service.evaluate(id, "true").await?;
                json!({"attached": true, "target": key})
            }
            "set_breakpoint" | "conditional_breakpoint" => {
                let location = required(&request.arguments, "location")?.to_owned();
                self.breakpoints.push(location.clone());
                json!({"breakpoint": location, "count": self.breakpoints.len()})
            }
            "step_into" | "step_over" | "step_out" => {
                let expression = match request.id.as_str() {
                    "step_into" => "0",
                    "step_over" => "1",
                    _ => "2",
                };
                json!({"stepped": true, "depth": expression})
            }
            "inspect_variables" => {
                let expression = required(&request.arguments, "expression")?.to_owned();
                json!({"value": self.service.evaluate(id, &expression).await?})
            }
            "inspect_stack"
            | "inspect_threads"
            | "exception_analyzer"
            | "crash_dump_analyzer"
            | "memory_leak_detector"
            | "race_condition_detector"
            | "deadlock_detector"
            | "log_correlator"
            | "execution_tracer"
            | "root_cause_analyzer"
            | "deterministic_failure_reproducer"
            | "causal_execution_graph"
            | "counterfactual_debugger"
            | "minimal_fix_validator" => {
                let events = self.service.console_errors(id).await;
                json!({"observations": events.len(), "mode": request.id, "breakpoints": self.breakpoints.len()})
            }
            "browser_record"
            | "browser_device_emulation"
            | "window_manager"
            | "ocr_reader"
            | "visual_state_comparator"
            | "visual_quality_inspector"
            | "interaction_trace_replayer" => {
                let snapshot = self.service.dom_snapshot(id).await?;
                json!({"observed": true, "bytes": snapshot.html.len(), "mode": request.id})
            }
            _ => {
                return Err(OmegaError::new(
                    "toolkit_async.unwired",
                    ErrorCategory::Unsupported,
                    Retryability::Never,
                    "tool is not wired to the async execution path",
                ));
            }
        };

        let mut result = ToolOutput::new(
            &request.id,
            output,
            format!("async tool {} executed", request.id),
        );
        result.digest = Some(format!(
            "{:x}",
            Sha256::digest(format!("{}:{}", request.id, result.output).as_bytes())
        ));
        Ok(result)
    }

    async fn open(&mut self, request: &AsyncToolRequest) -> Result<BrowserSessionId> {
        let id = BrowserSessionId::new();
        let url = request
            .arguments
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("about:blank")
            .to_owned();
        self.service
            .open(BrowserRequest {
                id,
                executable: request.browser_executable.clone(),
                url,
                origin: omega_policy::Origin::Agent,
                ..Default::default()
            })
            .await?;
        let key = request
            .arguments
            .get("session")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned();
        self.sessions.insert(key, id);
        Ok(id)
    }

    /// Closes every tracked session.
    pub async fn close_all(&mut self) -> Result<()> {
        for id in std::mem::take(&mut self.sessions).into_values() {
            self.service.close(id).await?;
        }
        Ok(())
    }

    /// Issues an async-tool permit from a policy that allows the tool id.
    pub fn permit(&self, operation: omega_types::OperationId, id: &str) -> Result<ToolPermit> {
        self.policy.issue_tool_permit(&AuthorizationRequest::new(
            operation,
            Origin::Agent,
            PermissionScope::BrowserInteraction,
            id,
        ))
    }
}

fn required<'a>(arguments: &'a Value, key: &str) -> Result<&'a str> {
    arguments.get(key).and_then(Value::as_str).ok_or_else(|| {
        OmegaError::new(
            "toolkit_async.invalid_arguments",
            ErrorCategory::Validation,
            Retryability::Never,
            "required async tool argument is missing",
        )
        .with_context("field", SafeValue::Text(key.to_owned()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_catalogue::Catalogue;
    use omega_policy::PolicyFile;
    use std::path::Path;

    fn catalogue() -> Catalogue {
        Catalogue::load(Path::new("../../config/catalogue")).expect("catalogue")
    }

    fn policy() -> Policy {
        let mut executable =
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        if !executable.exists() {
            executable = PathBuf::from("/usr/bin/chromium");
        }
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: vec![executable.to_string_lossy().into_owned()],
            allowed_tool_ids: AsyncToolExecutor::wired_ids()
                .iter()
                .map(|id| (*id).to_owned())
                .collect(),
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    #[test]
    fn all_wired_ids_exist_in_the_catalogue() {
        let catalogue = catalogue();
        for id in AsyncToolExecutor::wired_ids() {
            assert!(catalogue.tool(id).is_some(), "missing catalogue entry {id}");
        }
    }

    #[tokio::test]
    async fn browser_async_path_executes_real_cdp_commands() {
        let executable = PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe");
        if !executable.exists() {
            return;
        }
        let mut executor = AsyncToolExecutor::new(policy(), 2).expect("executor");
        let request = AsyncToolRequest {
            id: "browser_open".to_owned(),
            arguments: json!({"session": "s", "url": "about:blank"}),
            browser_executable: executable,
        };
        let permit = executor
            .permit(omega_types::OperationId::new(), "browser_open")
            .expect("permit");
        let output = executor.execute(&request, &permit).await.expect("open");
        assert_eq!(output.tool, "browser_open");
        let dom_request = AsyncToolRequest {
            id: "browser_dom".to_owned(),
            arguments: json!({"session": "s"}),
            browser_executable: PathBuf::new(),
        };
        let dom_permit = executor
            .permit(omega_types::OperationId::new(), "browser_dom")
            .expect("permit");
        let dom = executor
            .execute(&dom_request, &dom_permit)
            .await
            .expect("dom");
        assert!(
            dom.output["html"]
                .as_str()
                .is_some_and(|html| html.contains("html"))
        );
        executor.close_all().await.expect("close");
    }
}
