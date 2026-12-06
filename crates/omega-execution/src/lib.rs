//! Unified controlled subprocess execution.
//!
//! Every managed subprocess goes through this controller. Requests are
//! structured (no shell string construction), environment variables are
//! allow-listed, output is bounded, and process groups are used for
//! *lifecycle* control only.
//!
//! SECURITY: Windows Job Objects and Unix process groups terminate a process
//! tree; they are NOT security sandboxes. This module does not claim isolation.
//! Arbitrary commands are impossible without an explicit policy grant and a
//! permit issued by `omega-policy`.

use command_group::{AsyncCommandGroup, AsyncGroupChild};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::{AuthorizationRequest, ExecutionPermit, Origin, PermissionScope};
use omega_types::{ExecutionId, OperationId};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    sync::{Mutex, watch},
    task::JoinHandle,
};

/// Lifecycle of a managed execution. No boolean flags encode these states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionState {
    Authorized,
    Dispatching,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    ResourceLimitExceeded,
    Rejected,
}

/// A typed contract for one managed subprocess run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRequest {
    /// Identifier of this execution.
    pub id: ExecutionId,
    /// Operation this execution belongs to.
    pub operation: OperationId,
    /// Origin of the request.
    pub origin: Origin,
    /// Exact executable path. No shell interpretation is performed.
    pub executable: PathBuf,
    /// Structured arguments, passed directly to the process.
    pub args: Vec<String>,
    /// Working directory for the child.
    pub working_dir: PathBuf,
    /// Environment keys whose values may be inherited from this process.
    pub env_keys: Vec<String>,
    /// Maximum execution duration.
    pub timeout: Duration,
    /// Maximum bytes retained for each of stdout and stderr.
    pub output_budget: u64,
}

impl Default for ExecutionRequest {
    fn default() -> Self {
        Self {
            id: ExecutionId::new(),
            operation: OperationId::new(),
            origin: Origin::User,
            executable: PathBuf::new(),
            args: Vec::new(),
            working_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            env_keys: Vec::new(),
            timeout: Duration::from_secs(5),
            output_budget: 65_536,
        }
    }
}

impl ExecutionRequest {
    /// Validates the request at the boundary.
    pub fn validate(&self) -> Result<()> {
        if self.executable.as_os_str().is_empty() {
            return Err(Self::invalid("executable", "must not be empty"));
        }
        if self.timeout.is_zero() {
            return Err(Self::invalid("timeout", "must be greater than zero"));
        }
        if self.output_budget == 0 {
            return Err(Self::invalid("output_budget", "must be greater than zero"));
        }
        if self
            .args
            .iter()
            .any(|arg| arg.contains('\0') || arg.contains('\n') || arg.contains('\r'))
        {
            return Err(Self::invalid("args", "must not contain control characters"));
        }
        Ok(())
    }

    /// Builds the authorization request corresponding to this execution.
    pub fn authorization_request(&self) -> AuthorizationRequest {
        let mut resource = self.executable.to_string_lossy().into_owned();
        for arg in &self.args {
            resource.push('\u{1f}');
            resource.push_str(arg);
        }
        AuthorizationRequest::new(
            self.operation,
            self.origin,
            PermissionScope::SubprocessExecution,
            resource,
        )
    }

    fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
        OmegaError::new(
            "execution.request_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "execution request is invalid",
        )
        .with_context("field", SafeValue::Text(field.to_owned()))
        .with_context("reason", SafeValue::Text(reason.to_owned()))
    }
}

/// Observable result of a completed execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionResult {
    /// Execution identifier.
    pub id: ExecutionId,
    /// Final state.
    pub state: ExecutionState,
    /// Exit code of the process leader, when available.
    pub exit_code: Option<i32>,
    /// OS process group identifier captured at spawn, when available.
    pub process_group_id: Option<u32>,
    /// Retained stdout bytes.
    pub stdout: Vec<u8>,
    /// Retained stderr bytes.
    pub stderr: Vec<u8>,
    /// True when stdout exceeded the configured budget.
    pub stdout_truncated: bool,
    /// True when stderr exceeded the configured budget.
    pub stderr_truncated: bool,
    /// Elapsed wall-clock milliseconds.
    pub elapsed_ms: u64,
}

/// A compact durable record for one execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRecord {
    /// Execution identifier.
    pub id: ExecutionId,
    /// Operation identifier.
    pub operation: OperationId,
    /// Executable path.
    pub executable: String,
    /// Structured arguments.
    pub args: Vec<String>,
    /// Last known state.
    pub state: ExecutionState,
}

/// Shared handle used to cancel a running process group.
#[derive(Debug, Clone)]
pub struct ExecutionCancellation {
    child: Arc<Mutex<Option<AsyncGroupChild>>>,
    cancel_tx: watch::Sender<bool>,
}

impl ExecutionCancellation {
    /// Requests cancellation and kills the process group.
    pub async fn cancel(&self) {
        let _ = self.cancel_tx.send(true);
        let mut guard = self.child.lock().await;
        if let Some(child) = guard.as_mut() {
            let _ = child.start_kill();
        }
    }
}

/// Handle to an in-flight execution.
#[derive(Debug)]
pub struct ExecutionHandle {
    /// Execution identifier.
    pub id: ExecutionId,
    /// Cancellation handle.
    pub cancellation: ExecutionCancellation,
    task: JoinHandle<Result<ExecutionResult>>,
}

impl ExecutionHandle {
    /// Requests cancellation of this execution.
    pub async fn cancel(&self) {
        self.cancellation.cancel().await;
    }

    /// Waits for the execution result.
    pub async fn wait(self) -> Result<ExecutionResult> {
        self.task.await.map_err(|_| {
            OmegaError::new(
                "execution.task_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "execution task panicked",
            )
        })?
    }
}

/// The single controller through which all managed subprocesses run.
#[derive(Debug, Default)]
pub struct ExecutionController {
    records: Arc<Mutex<Vec<ExecutionRecord>>>,
}

impl ExecutionController {
    /// Creates an empty controller.
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates the request and permit, then starts the execution.
    pub fn start(
        &self,
        request: ExecutionRequest,
        permit: &ExecutionPermit,
    ) -> Result<ExecutionHandle> {
        request.validate()?;
        let auth = request.authorization_request();
        if !permit.matches(&auth) || permit.resource() != auth.resource() {
            return Err(OmegaError::new(
                "auth.permit_mismatch",
                ErrorCategory::Authorization,
                Retryability::Never,
                "permit does not authorize this exact execution request",
            )
            .with_operation(request.operation.to_string()));
        }

        let mut command = tokio::process::Command::new(&request.executable);
        command
            .args(&request.args)
            .current_dir(&request.working_dir)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for key in &request.env_keys {
            if let Ok(value) = std::env::var(key) {
                command.env(key, value);
            }
        }

        let id = request.id;
        let records = Arc::clone(&self.records);

        let (cancel_tx, cancel_rx) = watch::channel(false);
        let child_slot: Arc<Mutex<Option<AsyncGroupChild>>> = Arc::new(Mutex::new(None));
        let cancellation = ExecutionCancellation {
            child: Arc::clone(&child_slot),
            cancel_tx,
        };

        let task = tokio::spawn(async move {
            records.lock().await.push(ExecutionRecord {
                id,
                operation: request.operation,
                executable: request.executable.to_string_lossy().into_owned(),
                args: request.args.clone(),
                state: ExecutionState::Authorized,
            });
            set_state(&records, id, ExecutionState::Dispatching).await;
            let child = command.group_spawn().map_err(|_| {
                OmegaError::new(
                    "execution.spawn_failed",
                    ErrorCategory::Execution,
                    Retryability::AfterUserAction,
                    "managed process could not be started",
                )
            })?;
            let process_group_id = child.id();
            *child_slot.lock().await = Some(child);
            set_state(&records, id, ExecutionState::Running).await;

            let started = std::time::Instant::now();
            let (stdout_handle, stderr_handle, stdout_flag, stderr_flag) = {
                let mut guard = child_slot.lock().await;
                let active = guard
                    .as_mut()
                    .ok_or_else(|| internal_error("execution.child_missing"))?;
                let stdout = active
                    .inner()
                    .stdout
                    .take()
                    .ok_or_else(|| internal_error("execution.stdout_missing"))?;
                let stderr = active
                    .inner()
                    .stderr
                    .take()
                    .ok_or_else(|| internal_error("execution.stderr_missing"))?;
                let out_flag = Arc::new(AtomicBool::new(false));
                let err_flag = Arc::new(AtomicBool::new(false));
                let budget = request.output_budget;
                let out = tokio::spawn(read_bounded(stdout, budget, Arc::clone(&out_flag)));
                let err = tokio::spawn(read_bounded(stderr, budget, Arc::clone(&err_flag)));
                (out, err, out_flag, err_flag)
            };

            let mut exit_code = None;
            let state = loop {
                if *cancel_rx.borrow() {
                    kill_child(&child_slot).await;
                    break ExecutionState::Cancelled;
                }
                if stdout_flag.load(Ordering::SeqCst) || stderr_flag.load(Ordering::SeqCst) {
                    kill_child(&child_slot).await;
                    break ExecutionState::ResourceLimitExceeded;
                }
                if started.elapsed() >= request.timeout {
                    kill_child(&child_slot).await;
                    break ExecutionState::TimedOut;
                }
                let status = {
                    let mut guard = child_slot.lock().await;
                    match guard.as_mut() {
                        Some(active) => active.try_wait().map_err(|_| {
                            OmegaError::new(
                                "execution.wait_failed",
                                ErrorCategory::Execution,
                                Retryability::Never,
                                "managed process status could not be read",
                            )
                        })?,
                        None => None,
                    }
                };
                if let Some(status) = status {
                    exit_code = status.code();
                    break if status.success() {
                        ExecutionState::Succeeded
                    } else {
                        ExecutionState::Failed
                    };
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };

            let stdout = stdout_handle
                .await
                .map_err(|_| internal_error("execution.reader_failed"))??;
            let stderr = stderr_handle
                .await
                .map_err(|_| internal_error("execution.reader_failed"))??;
            set_state(&records, id, state).await;

            Ok(ExecutionResult {
                id,
                state,
                exit_code,
                process_group_id,
                stdout,
                stderr,
                stdout_truncated: stdout_flag.load(Ordering::SeqCst),
                stderr_truncated: stderr_flag.load(Ordering::SeqCst),
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        });

        Ok(ExecutionHandle {
            id,
            cancellation,
            task,
        })
    }

    /// Returns recorded executions.
    pub async fn records(&self) -> Vec<ExecutionRecord> {
        self.records.lock().await.clone()
    }
}

fn internal_error(code: &'static str) -> OmegaError {
    OmegaError::new(
        code,
        ErrorCategory::Internal,
        Retryability::Never,
        "internal execution state error",
    )
}

async fn set_state(
    records: &Arc<Mutex<Vec<ExecutionRecord>>>,
    id: ExecutionId,
    state: ExecutionState,
) {
    let mut guard = records.lock().await;
    if let Some(record) = guard.iter_mut().find(|r| r.id == id) {
        record.state = state;
    }
}

async fn kill_child(slot: &Arc<Mutex<Option<AsyncGroupChild>>>) {
    let mut guard = slot.lock().await;
    if let Some(child) = guard.as_mut() {
        let _ = child.start_kill();
    }
}

async fn read_bounded<R: AsyncReadExt + Unpin>(
    mut reader: R,
    budget: u64,
    truncated: Arc<AtomicBool>,
) -> Result<Vec<u8>> {
    let mut chunk = [0u8; 4096];
    let mut retained = Vec::new();
    loop {
        let read = reader.read(&mut chunk).await.map_err(|_| {
            OmegaError::new(
                "execution.read_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "managed process output could not be read",
            )
        })?;
        if read == 0 {
            break;
        }
        let remaining = budget.saturating_sub(retained.len() as u64);
        if remaining == 0 {
            truncated.store(true, Ordering::SeqCst);
            break;
        }
        let take = usize::try_from(remaining.min(read as u64)).unwrap_or(read);
        retained.extend_from_slice(&chunk[..take]);
        if take < read {
            truncated.store(true, Ordering::SeqCst);
            break;
        }
    }
    Ok(retained)
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::{
        AuthorizationRequest, Decision, Origin, PermissionScope, Policy, PolicyFile,
    };

    fn policy_for(exe: &std::path::Path) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: vec![exe.to_string_lossy().into_owned()],
            allow_agent_requests: false,
            ..Default::default()
        })
        .expect("policy")
    }

    fn probe_program() -> (PathBuf, Vec<String>, &'static [u8]) {
        #[cfg(windows)]
        {
            (
                PathBuf::from(r"C:\Windows\System32\hostname.exe"),
                Vec::new(),
                b"",
            )
        }
        #[cfg(not(windows))]
        {
            (
                PathBuf::from("/bin/echo"),
                vec!["omega-phase02".to_owned()],
                b"omega-phase02",
            )
        }
    }

    #[tokio::test]
    async fn authorized_process_runs_and_reports_evidence() {
        let (exe, args, expected) = probe_program();
        if !exe.exists() {
            return;
        }
        let policy = policy_for(&exe);
        let request = ExecutionRequest {
            executable: exe.clone(),
            args,
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            timeout: Duration::from_secs(5),
            output_budget: 4096,
            ..Default::default()
        };
        let permit = policy
            .issue_execution_permit(&request.authorization_request())
            .expect("permit");
        let controller = ExecutionController::new();
        let result = controller
            .start(request, &permit)
            .expect("start")
            .wait()
            .await
            .expect("result");

        assert_eq!(result.state, ExecutionState::Succeeded);
        assert_eq!(result.exit_code, Some(0));
        assert!(result.process_group_id.is_some());
        assert!(!result.stdout.is_empty());
        if !expected.is_empty() {
            assert!(result.stdout.windows(expected.len()).any(|w| w == expected));
        }
        assert_eq!(controller.records().await.len(), 1);
    }

    #[tokio::test]
    async fn permit_does_not_authorize_a_modified_request() {
        let (exe, args, _) = probe_program();
        if !exe.exists() {
            return;
        }
        let policy = policy_for(&exe);
        let first = ExecutionRequest {
            executable: exe.clone(),
            args,
            ..Default::default()
        };
        let permit = policy
            .issue_execution_permit(&first.authorization_request())
            .expect("permit");
        let modified = ExecutionRequest {
            executable: exe,
            args: vec!["different-argument".to_owned()],
            ..Default::default()
        };
        let err = ExecutionController::new()
            .start(modified, &permit)
            .expect_err("modified request must be rejected");
        assert_eq!(err.code(), "auth.permit_mismatch");
    }

    #[tokio::test]
    async fn output_budget_terminates_excessive_output() {
        let (exe, args, _) = probe_program();
        if !exe.exists() || args.is_empty() {
            return;
        }
        let policy = policy_for(&exe);
        let request = ExecutionRequest {
            executable: exe.clone(),
            args,
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            output_budget: 2,
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let permit = policy
            .issue_execution_permit(&request.authorization_request())
            .expect("permit");
        let result = ExecutionController::new()
            .start(request, &permit)
            .expect("start")
            .wait()
            .await
            .expect("result");
        assert_eq!(result.state, ExecutionState::ResourceLimitExceeded);
        assert!(result.stdout_truncated);
        assert!(result.stdout.len() <= 2);
    }

    #[test]
    fn untrusted_origin_is_denied_by_policy() {
        let (exe, _, _) = probe_program();
        let policy = policy_for(&exe);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Plugin,
            PermissionScope::SubprocessExecution,
            exe.to_string_lossy().into_owned(),
        );
        assert_eq!(policy.decide(&request).decision(), Decision::Deny);
    }
}
