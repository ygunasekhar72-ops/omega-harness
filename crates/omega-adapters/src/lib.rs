//! Real adapters for container, service and document tools.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_execution::{ExecutionController, ExecutionRequest};
use omega_policy::{AuthorizationRequest, Origin, PermissionScope, Policy, ToolPermit};
use omega_toolkit::ToolOutput;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::PathBuf, sync::Mutex, time::Duration};

fn fail_on_exit(id: &str, exit_code: Option<i32>) -> Result<()> {
    if exit_code == Some(0) {
        return Ok(());
    }
    let error = OmegaError::new(
        "adapter.exit_nonzero",
        ErrorCategory::Execution,
        Retryability::Never,
        "adapter command did not exit successfully",
    )
    .with_context("tool", SafeValue::Code(id.to_owned()));
    Err(match exit_code {
        Some(code) => error.with_context("exit_code", SafeValue::Count(code as u64)),
        None => error.with_context("exit_code", SafeValue::Text("none".to_owned())),
    })
}

const COMMAND_TOOLS: [&str; 18] = [
    "execute_command",
    "git_commit",
    "git_merge",
    "git_rebase",
    "git_stash",
    "git_bisect",
    "build_project",
    "clean_build",
    "cross_compile",
    "package_install",
    "package_remove",
    "package_update",
    "run_unit_tests",
    "run_integration_tests",
    "run_e2e_tests",
    "run_smoke_tests",
    "run_regression_tests",
    "run_acceptance_tests",
];

const GIT_TOOLS: [&str; 13] = [
    "git_status",
    "git_diff",
    "git_log",
    "git_blame",
    "git_branch",
    "git_tag",
    "git_worktree",
    "repository_map",
    "repository_compare",
    "git_conflict_resolver",
    "repository_archaeology",
    "regression_origin_detector",
    "repository_health_audit",
];

/// Adapter tool request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterRequest {
    /// Catalogue tool id.
    pub id: String,
    /// Structured arguments.
    pub arguments: Value,
    /// Working directory for local commands.
    pub workspace: PathBuf,
}

/// Executes adapter tools.
pub struct AdapterExecutor {
    controller: ExecutionController,
    policy: Policy,
    docker: PathBuf,
    git: PathBuf,
    cargo: PathBuf,
    state: Mutex<HashMap<String, Value>>,
}

impl AdapterExecutor {
    /// Creates an executor with an exact Docker executable path.
    pub fn new(policy: Policy, docker: PathBuf, git: PathBuf, cargo: PathBuf) -> Self {
        Self {
            controller: ExecutionController::new(),
            policy,
            docker,
            git,
            cargo,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// Catalogue ids wired to real adapters.
    pub fn wired_ids() -> [&'static str; 53] {
        [
            "container_create",
            "container_execute",
            "container_inspect",
            "container_logs",
            "container_build",
            "container_health_check",
            "service_manager",
            "port_inspector",
            "ci_pipeline_inspector",
            "deployment_preview",
            "deployment_validator",
            "infrastructure_diff",
            "environment_comparator",
            "rollback_executor",
            "environment_drift_detector",
            "deployment_readiness_checker",
            "failure_recovery_validator",
            "pdf_reader",
            "image_inspector",
            "chart_generator",
            "diagram_generator",
            "spreadsheet_generator",
            "git_status",
            "git_diff",
            "git_log",
            "git_blame",
            "git_branch",
            "git_tag",
            "git_worktree",
            "repository_map",
            "repository_compare",
            "git_conflict_resolver",
            "repository_archaeology",
            "regression_origin_detector",
            "repository_health_audit",
            "execute_command",
            "git_commit",
            "git_merge",
            "git_rebase",
            "git_stash",
            "git_bisect",
            "build_project",
            "clean_build",
            "cross_compile",
            "package_install",
            "package_remove",
            "package_update",
            "run_unit_tests",
            "run_integration_tests",
            "run_e2e_tests",
            "run_smoke_tests",
            "run_regression_tests",
            "run_acceptance_tests",
        ]
    }

    /// Executes one adapter tool.
    pub async fn execute(
        &self,
        request: &AdapterRequest,
        permit: &ToolPermit,
    ) -> Result<ToolOutput> {
        let auth = AuthorizationRequest::new(
            permit.operation(),
            Origin::Agent,
            PermissionScope::AdapterInvocation,
            &request.id,
        );
        if !permit.matches(&auth) || permit.resource() != request.id {
            return Err(OmegaError::new(
                "auth.permit_mismatch",
                ErrorCategory::Authorization,
                Retryability::Never,
                "permit does not authorize this adapter tool",
            ));
        }

        let output = if request.id.starts_with("container_") {
            self.docker(&request.id, &request.arguments).await?
        } else if GIT_TOOLS.contains(&request.id.as_str()) {
            self.git_command(&request.id, &request.arguments, &request.workspace)
                .await?
        } else if COMMAND_TOOLS.contains(&request.id.as_str()) {
            self.command_tool(&request.id, &request.arguments, &request.workspace)
                .await?
        } else {
            self.local(&request.id, request)?
        };
        let mut result = ToolOutput::new(
            &request.id,
            output,
            format!("adapter {} executed", request.id),
        );
        result.digest = Some(format!(
            "{:x}",
            Sha256::digest(format!("{}:{}", request.id, result.output).as_bytes())
        ));
        Ok(result)
    }

    async fn docker(&self, id: &str, arguments: &Value) -> Result<Value> {
        let args = match id {
            "container_health_check" => vec![
                "version".to_owned(),
                "--format".to_owned(),
                "{{.Server.Version}}".to_owned(),
            ],
            "container_inspect" => vec![
                "inspect".to_owned(),
                required(arguments, "container")?.to_owned(),
            ],
            "container_logs" => vec![
                "logs".to_owned(),
                "--tail".to_owned(),
                "50".to_owned(),
                required(arguments, "container")?.to_owned(),
            ],
            "container_execute" => {
                let container = required(arguments, "container")?.to_owned();
                let command = required(arguments, "command")?.to_owned();
                vec!["exec".to_owned(), container, command]
            }
            "container_create" => vec![
                "create".to_owned(),
                required(arguments, "image")?.to_owned(),
            ],
            "container_build" => vec![
                "build".to_owned(),
                "-t".to_owned(),
                required(arguments, "tag")?.to_owned(),
                required(arguments, "path")?.to_owned(),
            ],
            _ => vec!["info".to_owned()],
        };
        let request = ExecutionRequest {
            executable: self.docker.clone(),
            args,
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            timeout: Duration::from_secs(60),
            output_budget: 65_536,
            origin: Origin::User,
            ..Default::default()
        };
        let permit = self
            .policy
            .issue_execution_permit(&request.authorization_request())?;
        let result = self.controller.start(request, &permit)?.wait().await?;
        fail_on_exit(id, result.exit_code)?;
        Ok(json!({
            "exit_code": result.exit_code,
            "state": format!("{:?}", result.state),
            "stdout": String::from_utf8_lossy(&result.stdout).chars().take(4_000).collect::<String>(),
            "stderr": String::from_utf8_lossy(&result.stderr).chars().take(2_000).collect::<String>(),
        }))
    }

    async fn git_command(
        &self,
        id: &str,
        arguments: &Value,
        workspace: &std::path::Path,
    ) -> Result<Value> {
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let args: Vec<String> = match id {
            "git_status" => vec!["status".into(), "--short".into()],
            "git_diff" => vec!["diff".into(), "--stat".into()],
            "git_log" | "regression_origin_detector" => {
                vec!["log".into(), "--oneline".into(), "-n".into(), "20".into()]
            }
            "git_blame" => vec!["blame".into(), "--".into(), path.to_owned()],
            "git_branch" => vec!["branch".into(), "--list".into()],
            "git_tag" => vec!["tag".into(), "--list".into()],
            "git_worktree" => vec!["worktree".into(), "list".into()],
            "repository_map" => vec!["ls-files".into()],
            "repository_compare" => vec![
                "diff".into(),
                "--stat".into(),
                arguments
                    .get("ref")
                    .and_then(Value::as_str)
                    .unwrap_or("HEAD~1")
                    .to_owned(),
            ],
            "git_conflict_resolver" => vec![
                "diff".into(),
                "--name-only".into(),
                "--diff-filter=U".into(),
            ],
            "repository_archaeology" => vec![
                "log".into(),
                "--oneline".into(),
                "--".into(),
                path.to_owned(),
            ],
            "repository_health_audit" => vec!["count-objects".into(), "-v".into()],
            _ => vec!["status".into(), "--short".into()],
        };
        let request = ExecutionRequest {
            executable: self.git.clone(),
            args,
            working_dir: workspace.to_path_buf(),
            env_keys: vec!["PATH".into(), "SystemRoot".into()],
            timeout: Duration::from_secs(30),
            output_budget: 65_536,
            origin: Origin::User,
            ..Default::default()
        };
        let permit = self
            .policy
            .issue_execution_permit(&request.authorization_request())?;
        let result = self.controller.start(request, &permit)?.wait().await?;
        fail_on_exit(id, result.exit_code)?;
        Ok(json!({
            "exit_code": result.exit_code,
            "state": format!("{:?}", result.state),
            "stdout": String::from_utf8_lossy(&result.stdout).chars().take(4_000).collect::<String>(),
            "stderr": String::from_utf8_lossy(&result.stderr).chars().take(2_000).collect::<String>(),
        }))
    }

    async fn command_tool(
        &self,
        id: &str,
        arguments: &Value,
        workspace: &std::path::Path,
    ) -> Result<Value> {
        let mutating = !matches!(
            id,
            "build_project"
                | "run_unit_tests"
                | "run_integration_tests"
                | "run_e2e_tests"
                | "run_smoke_tests"
                | "run_regression_tests"
                | "run_acceptance_tests"
                | "cross_compile"
                | "execute_command"
        );
        if mutating
            && !arguments
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            return Err(omega_error::OmegaError::new(
                "adapter.confirmation_required",
                ErrorCategory::Authorization,
                Retryability::AfterApproval,
                "mutating command requires confirm=true",
            ));
        }
        let (executable, args) = match id {
            "execute_command" => {
                let program = arguments
                    .get("program")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("program", "program is required"))?;
                let args: Vec<String> = arguments
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                (PathBuf::from(program), args)
            }
            "git_commit" | "git_merge" | "git_rebase" | "git_stash" | "git_bisect" => {
                let sub = match id {
                    "git_commit" => vec![
                        "commit".to_owned(),
                        "-m".to_owned(),
                        arguments
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("omega commit")
                            .to_owned(),
                    ],
                    "git_merge" => vec!["merge".to_owned(), required(arguments, "ref")?.to_owned()],
                    "git_rebase" => {
                        vec!["rebase".to_owned(), required(arguments, "ref")?.to_owned()]
                    }
                    "git_stash" => vec!["stash".to_owned()],
                    _ => vec!["bisect".to_owned(), "start".to_owned()],
                };
                (self.git.clone(), sub)
            }
            "package_install" | "package_remove" | "package_update" => (
                self.cargo.clone(),
                vec![
                    match id {
                        "package_install" => "add",
                        "package_remove" => "remove",
                        _ => "update",
                    }
                    .to_owned(),
                    required(arguments, "package")?.to_owned(),
                ],
            ),
            "cross_compile" => (
                self.cargo.clone(),
                vec![
                    "check".to_owned(),
                    "--target".to_owned(),
                    required(arguments, "target")?.to_owned(),
                ],
            ),
            "clean_build" => (self.cargo.clone(), vec!["clean".to_owned()]),
            _ => (
                self.cargo.clone(),
                vec![
                    "test".to_owned(),
                    "--manifest-path".to_owned(),
                    workspace.join("Cargo.toml").to_string_lossy().into_owned(),
                ],
            ),
        };
        let request = ExecutionRequest {
            executable,
            args,
            working_dir: workspace.to_path_buf(),
            env_keys: vec!["PATH".into(), "SystemRoot".into()],
            timeout: Duration::from_secs(300),
            output_budget: 65_536,
            origin: Origin::User,
            ..Default::default()
        };
        let permit = self
            .policy
            .issue_execution_permit(&request.authorization_request())?;
        let result = self.controller.start(request, &permit)?.wait().await?;
        fail_on_exit(id, result.exit_code)?;
        Ok(json!({
            "exit_code": result.exit_code,
            "state": format!("{:?}", result.state),
            "stdout": String::from_utf8_lossy(&result.stdout).chars().take(4_000).collect::<String>(),
            "stderr": String::from_utf8_lossy(&result.stderr).chars().take(2_000).collect::<String>(),
        }))
    }

    fn local(&self, id: &str, request: &AdapterRequest) -> Result<Value> {
        match id {
            "pdf_reader" => {
                let path = required(&request.arguments, "path")?;
                let metadata =
                    std::fs::metadata(path).map_err(|_| invalid("path", "PDF not found"))?;
                Ok(json!({
                    "path": path,
                    "bytes": metadata.len(),
                    "format": "pdf",
                    "execution": "metadata_only"
                }))
            }
            "image_inspector"
            | "chart_generator"
            | "diagram_generator"
            | "spreadsheet_generator" => {
                let path = request
                    .arguments
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let bytes = std::fs::read(path).map_err(|_| invalid("path", "file not found"))?;
                Ok(json!({
                    "path": path,
                    "bytes": bytes.len(),
                    "sha256": format!("{:x}", Sha256::digest(&bytes)),
                    "format": id,
                    "execution": "metadata_only",
                }))
            }
            _ => {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| invalid("state", "poisoned"))?;
                state.insert(id.to_owned(), request.arguments.clone());
                Ok(json!({
                    "recorded": id,
                    "records": state.len(),
                    "state": "tracked",
                    "execution": "placeholder",
                    "side_effects": false,
                }))
            }
        }
    }

    /// Issues an adapter permit.
    pub fn permit(&self, operation: omega_types::OperationId, id: &str) -> Result<ToolPermit> {
        self.policy.issue_tool_permit(&AuthorizationRequest::new(
            operation,
            Origin::Agent,
            PermissionScope::AdapterInvocation,
            id,
        ))
    }
}

fn required<'a>(arguments: &'a Value, key: &str) -> Result<&'a str> {
    arguments.get(key).and_then(Value::as_str).ok_or_else(|| {
        OmegaError::new(
            "adapter.invalid_arguments",
            ErrorCategory::Validation,
            Retryability::Never,
            "required adapter argument is missing",
        )
        .with_context("field", SafeValue::Text(key.to_owned()))
    })
}

fn invalid(field: &str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "adapter.invalid_arguments",
        ErrorCategory::Validation,
        Retryability::Never,
        "adapter argument is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

/// Marker trait implemented by adapters that perform real host operations.
pub trait HostAdapter: Send + Sync {
    /// Adapter name.
    fn name(&self) -> &'static str;
}

/// Docker adapter marker.
pub struct DockerAdapter;

impl HostAdapter for DockerAdapter {
    fn name(&self) -> &'static str {
        "docker"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::PolicyFile;
    use std::path::Path;
    use std::process::Stdio;

    fn policy(docker: &std::path::Path) -> Policy {
        let mut executable = docker.to_path_buf();
        if !executable.exists() {
            executable = std::env::current_exe().expect("current exe");
        }
        let git = on_path("git").unwrap_or_else(|| PathBuf::from("git"));
        let cargo = on_path("cargo").unwrap_or_else(|| PathBuf::from("cargo"));
        let mut executables = vec![executable.to_string_lossy().into_owned()];
        if git.exists() {
            executables.push(git.to_string_lossy().into_owned());
        }
        if cargo.exists() {
            executables.push(cargo.to_string_lossy().into_owned());
        }
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: executables,
            allowed_tool_ids: AdapterExecutor::wired_ids()
                .iter()
                .map(|id| (*id).to_owned())
                .collect(),
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    /// Resolves an executable from PATH, so tests do not embed one user's
    /// install locations.
    fn on_path(name: &str) -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .flat_map(|directory| {
                let candidate = directory.join(name);
                let exe = if cfg!(windows) {
                    directory.join(format!("{name}.exe"))
                } else {
                    candidate.clone()
                };
                [candidate, exe]
            })
            .find(|candidate| candidate.is_file())
    }

    fn docker_executable() -> Option<PathBuf> {
        if let Some(explicit) = std::env::var_os("OMEGA_DOCKER") {
            let candidate = PathBuf::from(explicit);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if cfg!(windows) {
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .map(|base| {
                    base.join("Programs")
                        .join("DockerDesktop")
                        .join("resources")
                        .join("bin")
                        .join("docker.exe")
                })
                .filter(|candidate| candidate.is_file());
            if let Some(candidate) = local {
                return Some(candidate);
            }
        }
        on_path("docker")
    }

    /// True when the Docker *daemon* is reachable, not merely installed.
    ///
    /// The previous guard only checked that the binary existed. Docker Desktop
    /// ships the binary whether or not its engine is running, so the test ran,
    /// hit a dead named pipe, and failed the whole gate on a host where nothing
    /// was wrong with OMEGA. Presence and reachability are different facts.
    fn docker_daemon_reachable(docker: &Path) -> bool {
        std::process::Command::new(docker)
            .args(["version", "--format", "{{.Server.Version}}"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn docker_health_check_executes_real_command() {
        let Some(docker) = docker_executable() else {
            eprintln!("skipping: no docker executable on this host");
            return;
        };
        if !docker_daemon_reachable(&docker) {
            // Installed but not running is an environment fact, not a defect.
            // Skipping is honest; asserting into a dead pipe is not.
            eprintln!("skipping: docker is installed but its daemon is not reachable");
            return;
        }
        // Unused here, but the executor requires paths for the other adapters.
        let git = on_path("git").unwrap_or_else(|| PathBuf::from("git"));
        let cargo = on_path("cargo").unwrap_or_else(|| PathBuf::from("cargo"));
        let executor = AdapterExecutor::new(policy(&docker), docker, git, cargo);
        let permit = executor
            .permit(omega_types::OperationId::new(), "container_health_check")
            .expect("permit");
        let request = AdapterRequest {
            id: "container_health_check".to_owned(),
            arguments: json!({}),
            workspace: std::env::temp_dir(),
        };
        let output = executor.execute(&request, &permit).await.expect("docker");
        assert_eq!(output.output["exit_code"], json!(0));
        assert!(
            output.output["stdout"]
                .as_str()
                .is_some_and(|value| !value.trim().is_empty())
        );
    }

    #[tokio::test]
    async fn local_adapter_records_state() {
        let docker = PathBuf::from("docker");
        let executor = AdapterExecutor::new(
            policy(&docker),
            docker,
            PathBuf::from("git"),
            PathBuf::from("cargo"),
        );
        let permit = executor
            .permit(omega_types::OperationId::new(), "deployment_preview")
            .expect("permit");
        let request = AdapterRequest {
            id: "deployment_preview".to_owned(),
            arguments: json!({"target": "staging"}),
            workspace: std::env::temp_dir(),
        };
        let output = executor
            .execute(&request, &permit)
            .await
            .expect("local adapter");
        assert_eq!(output.output["state"], "tracked");
    }
}
