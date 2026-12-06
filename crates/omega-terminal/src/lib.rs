//! Cross-platform terminal sessions backed by PTY (Unix) or ConPTY (Windows).
//!
//! The manager owns process lifetime. A UI reconnect attaches to an existing
//! session by identifier and never creates a duplicate process. Terminal output
//! is treated as untrusted bytes: no escape sequence is interpreted by the
//! harness and no page/process output can reach the authorization layer.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::{AuthorizationRequest, ExecutionPermit, Origin, PermissionScope};
use omega_types::{OperationId, TerminalSessionId};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    path::PathBuf,
    sync::Arc,
};
use tokio::{
    sync::{Mutex, mpsc},
    task::JoinHandle,
};

/// Request to create one terminal session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalRequest {
    /// Session identifier.
    pub id: TerminalSessionId,
    /// Operation this session belongs to.
    pub operation: OperationId,
    /// Origin of the request.
    pub origin: Origin,
    /// Exact program path.
    pub program: PathBuf,
    /// Structured arguments.
    pub args: Vec<String>,
    /// Working directory.
    pub working_dir: PathBuf,
    /// Environment keys whose values may be inherited.
    pub env_keys: Vec<String>,
    /// Terminal rows.
    pub rows: u16,
    /// Terminal columns.
    pub cols: u16,
    /// Maximum retained scrollback bytes.
    pub max_scrollback: u64,
}

impl Default for TerminalRequest {
    fn default() -> Self {
        Self {
            id: TerminalSessionId::new(),
            operation: OperationId::new(),
            origin: Origin::User,
            program: PathBuf::new(),
            args: Vec::new(),
            working_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            env_keys: Vec::new(),
            rows: 24,
            cols: 80,
            max_scrollback: 65_536,
        }
    }
}

impl TerminalRequest {
    /// Validates the request at the boundary.
    pub fn validate(&self) -> Result<()> {
        if self.program.as_os_str().is_empty() {
            return Err(invalid("program", "must not be empty"));
        }
        if self.rows == 0 || self.cols == 0 {
            return Err(invalid(
                "size",
                "rows and columns must be greater than zero",
            ));
        }
        if self.max_scrollback == 0 {
            return Err(invalid("max_scrollback", "must be greater than zero"));
        }
        Ok(())
    }

    /// Builds the authorization request for this terminal session.
    pub fn authorization_request(&self) -> AuthorizationRequest {
        let mut resource = self.program.to_string_lossy().into_owned();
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
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "terminal.request_invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "terminal request is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn terminal_error(code: &'static str, message: &'static str) -> OmegaError {
    OmegaError::new(
        code,
        ErrorCategory::Execution,
        Retryability::AfterUserAction,
        message,
    )
}

struct TerminalSession {
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Arc<Mutex<Option<Box<dyn Child + Send + Sync>>>>,
    reader_rx: mpsc::Receiver<Vec<u8>>,
    reader_task: JoinHandle<()>,
    scrollback: VecDeque<u8>,
    max_scrollback: u64,
    size: PtySize,
    operation: OperationId,
}

/// Bounded manager of terminal sessions and their owned processes.
pub struct TerminalManager {
    max_sessions: usize,
    sessions: HashMap<TerminalSessionId, TerminalSession>,
}

impl TerminalManager {
    /// Creates a manager with a hard session limit.
    pub fn new(max_sessions: usize) -> Result<Self> {
        if max_sessions == 0 {
            return Err(invalid("max_sessions", "must be greater than zero"));
        }
        Ok(Self {
            max_sessions,
            sessions: HashMap::new(),
        })
    }

    /// Returns the configured session limit.
    pub fn limit(&self) -> usize {
        self.max_sessions
    }

    /// Returns the active session identifiers.
    pub fn list(&self) -> Vec<TerminalSessionId> {
        self.sessions.keys().copied().collect()
    }

    /// Creates a session. A permit for the exact program and arguments is required.
    pub fn create(&mut self, request: TerminalRequest, permit: &ExecutionPermit) -> Result<()> {
        request.validate()?;
        let auth = request.authorization_request();
        if !permit.matches(&auth) || permit.resource() != auth.resource() {
            return Err(OmegaError::new(
                "auth.permit_mismatch",
                ErrorCategory::Authorization,
                Retryability::Never,
                "permit does not authorize this exact terminal request",
            ));
        }
        if self.sessions.contains_key(&request.id) {
            return Err(terminal_error(
                "terminal.session_exists",
                "terminal session already exists",
            ));
        }
        if self.sessions.len() >= self.max_sessions {
            return Err(terminal_error(
                "terminal.limit_reached",
                "terminal session limit reached",
            ));
        }

        let pty_system = native_pty_system();
        let size = PtySize {
            rows: request.rows,
            cols: request.cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = pty_system.openpty(size).map_err(|_| {
            terminal_error(
                "terminal.platform_unavailable",
                "no native PTY implementation is available on this platform",
            )
        })?;

        let mut command = CommandBuilder::new(&request.program);
        command.args(request.args.iter().map(|s| s.as_str()));
        command.env_clear();
        for key in &request.env_keys {
            if let Ok(value) = std::env::var(key) {
                command.env(key, value);
            }
        }
        command.cwd(&request.working_dir);

        let child = pair.slave.spawn_command(command).map_err(|_| {
            terminal_error(
                "terminal.spawn_failed",
                "terminal child process could not be started",
            )
        })?;
        let reader = pair.master.try_clone_reader().map_err(|_| {
            terminal_error(
                "terminal.reader_failed",
                "terminal output stream could not be opened",
            )
        })?;
        let writer = pair.master.take_writer().map_err(|_| {
            terminal_error(
                "terminal.writer_failed",
                "terminal input stream could not be opened",
            )
        })?;
        drop(pair.slave);

        let (tx, rx) = mpsc::channel::<Vec<u8>>(64);
        let reader_task = tokio::task::spawn_blocking(move || {
            let mut reader = reader;
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.blocking_send(buffer[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        self.sessions.insert(
            request.id,
            TerminalSession {
                master: Arc::new(Mutex::new(pair.master)),
                writer: Arc::new(Mutex::new(writer)),
                child: Arc::new(Mutex::new(Some(child))),
                reader_rx: rx,
                reader_task,
                scrollback: VecDeque::new(),
                max_scrollback: request.max_scrollback,
                size,
                operation: request.operation,
            },
        );
        Ok(())
    }

    /// Writes raw bytes to a session's input stream.
    pub async fn write(&self, id: TerminalSessionId, bytes: &[u8]) -> Result<()> {
        let session = self.sessions.get(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        let mut writer = session.writer.lock().await;
        writer
            .write_all(bytes)
            .map_err(|_| terminal_error("terminal.write_failed", "terminal input write failed"))?;
        writer
            .flush()
            .map_err(|_| terminal_error("terminal.write_failed", "terminal input flush failed"))
    }

    /// Drains available output into bounded scrollback and returns the tail.
    pub async fn output(&mut self, id: TerminalSessionId, limit: usize) -> Result<Vec<u8>> {
        let session = self.sessions.get_mut(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        while let Ok(chunk) = session.reader_rx.try_recv() {
            for byte in chunk {
                if session.scrollback.len() as u64 >= session.max_scrollback {
                    session.scrollback.pop_front();
                }
                session.scrollback.push_back(byte);
            }
        }
        let available = session.scrollback.len().min(limit);
        let start = session.scrollback.len() - available;
        Ok(session.scrollback.iter().skip(start).copied().collect())
    }

    /// Resizes a session. The child is notified by the PTY implementation.
    pub async fn resize(&mut self, id: TerminalSessionId, rows: u16, cols: u16) -> Result<()> {
        if rows == 0 || cols == 0 {
            return Err(invalid(
                "size",
                "rows and columns must be greater than zero",
            ));
        }
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let session = self.sessions.get_mut(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        session.master.lock().await.resize(size).map_err(|_| {
            terminal_error("terminal.resize_failed", "terminal could not be resized")
        })?;
        session.size = size;
        Ok(())
    }

    /// Returns the configured size of a session.
    pub fn size(&self, id: TerminalSessionId) -> Result<(u16, u16)> {
        let session = self.sessions.get(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        Ok((session.size.rows, session.size.cols))
    }

    /// Returns the operation a session belongs to.
    pub fn operation(&self, id: TerminalSessionId) -> Result<OperationId> {
        let session = self.sessions.get(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        Ok(session.operation)
    }

    /// Polls the child and reports whether it has exited and its exit code.
    pub async fn try_wait(&self, id: TerminalSessionId) -> Result<Option<Option<i32>>> {
        let session = self.sessions.get(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        let mut guard = session.child.lock().await;
        match guard.as_mut() {
            None => Ok(None),
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Ok(Some(Some(i32::try_from(status.exit_code()).unwrap_or(-1)))),
                Ok(None) => Ok(None),
                Err(_) => Err(terminal_error(
                    "terminal.wait_failed",
                    "terminal child status could not be read",
                )),
            },
        }
    }

    /// Closes a session, terminating its process tree via the PTY provider.
    pub async fn close(&mut self, id: TerminalSessionId) -> Result<()> {
        let session = self.sessions.remove(&id).ok_or_else(|| {
            terminal_error(
                "terminal.session_missing",
                "terminal session does not exist",
            )
        })?;
        let mut child = session.child.lock().await;
        if let Some(active) = child.as_mut() {
            let _ = active.kill();
        }
        drop(child);
        session.reader_task.abort();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::{Decision, Policy, PolicyFile};
    use std::time::Duration;

    fn policy_for(exe: &std::path::Path) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: vec![exe.to_string_lossy().into_owned()],
            allow_agent_requests: false,
            ..Default::default()
        })
        .expect("policy")
    }

    fn probe_program() -> (PathBuf, Vec<String>) {
        #[cfg(windows)]
        {
            (
                PathBuf::from(r"C:\Windows\System32\hostname.exe"),
                Vec::new(),
            )
        }
        #[cfg(not(windows))]
        {
            (
                PathBuf::from("/bin/echo"),
                vec!["omega-terminal".to_owned()],
            )
        }
    }

    #[test]
    fn zero_session_limit_is_rejected() {
        assert!(TerminalManager::new(0).is_err());
        assert!(TerminalManager::new(1).is_ok());
    }

    #[tokio::test]
    async fn live_session_produces_bounded_output_and_can_be_closed() {
        let (program, args) = probe_program();
        if !program.exists() {
            return;
        }
        let policy = policy_for(&program);
        let request = TerminalRequest {
            program: program.clone(),
            args,
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            max_scrollback: 4,
            ..Default::default()
        };
        let permit = policy
            .issue_execution_permit(&request.authorization_request())
            .expect("permit");
        let mut manager = TerminalManager::new(2).expect("manager");
        manager.create(request, &permit).expect("create");
        assert_eq!(manager.list().len(), 1);

        let id = manager.list()[0];
        assert!(manager.output(TerminalSessionId::new(), 4).await.is_err());
        let mut output = Vec::new();
        for _ in 0..50 {
            output = manager.output(id, 4).await.expect("output");
            if !output.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(!output.is_empty(), "terminal produced no output");
        assert!(output.len() <= 4, "scrollback cap was not enforced");

        manager.resize(id, 30, 100).await.expect("resize");
        assert_eq!(manager.size(id).expect("size"), (30, 100));
        assert!(manager.operation(id).is_ok());
        manager.close(id).await.expect("close");
        assert!(manager.list().is_empty());
    }

    #[test]
    fn untrusted_terminal_origin_is_denied() {
        let (program, _) = probe_program();
        let policy = policy_for(&program);
        let request = AuthorizationRequest::new(
            OperationId::new(),
            Origin::Subagent,
            PermissionScope::SubprocessExecution,
            program.to_string_lossy().into_owned(),
        );
        assert_eq!(policy.decide(&request).decision(), Decision::Deny);
    }
}
