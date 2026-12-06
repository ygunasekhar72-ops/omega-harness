//! Development ecosystem services built on the shared execution controller.
//!
//! Builds, tests and development servers never bypass authorization. Artifacts
//! carry digests and the editor service only reads bounded documents.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use omega_execution::{
    ExecutionController, ExecutionHandle, ExecutionRequest, ExecutionResult, ExecutionState,
};
use omega_policy::{Origin, Policy};
use omega_types::{ArtifactId, ExecutionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Detected build system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildSystem {
    Cargo,
    Npm,
    Gradle,
}

/// Detects a build system from manifest files.
pub fn detect_build_system(root: &Path) -> Option<BuildSystem> {
    if root.join("Cargo.toml").is_file() {
        Some(BuildSystem::Cargo)
    } else if root.join("package.json").is_file() {
        Some(BuildSystem::Npm)
    } else if root.join("build.gradle.kts").is_file() || root.join("build.gradle").is_file() {
        Some(BuildSystem::Gradle)
    } else {
        None
    }
}

/// An explicit, structured command plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandPlan {
    /// Exact executable path.
    pub executable: PathBuf,
    /// Structured arguments.
    pub args: Vec<String>,
    /// Working directory.
    pub working_dir: PathBuf,
}

impl CommandPlan {
    /// Builds plan arguments for a detected system. The executable is supplied
    /// by the caller so policy can grant an exact canonical path.
    pub fn for_system(system: BuildSystem, executable: PathBuf, root: PathBuf) -> Self {
        let args = match system {
            BuildSystem::Cargo => vec!["build".to_owned()],
            BuildSystem::Npm => vec!["run".to_owned(), "build".to_owned()],
            BuildSystem::Gradle => vec!["build".to_owned()],
        };
        Self {
            executable,
            args,
            working_dir: root,
        }
    }

    fn request(&self, origin: Origin) -> ExecutionRequest {
        ExecutionRequest {
            executable: self.executable.clone(),
            args: self.args.clone(),
            working_dir: self.working_dir.clone(),
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            timeout: Duration::from_secs(300),
            output_budget: 1_048_576,
            origin,
            ..Default::default()
        }
    }
}

/// A parsed compiler or linter diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Severity label.
    pub severity: String,
    /// Original line, bounded in length.
    pub line: String,
}

fn parse_diagnostics(text: &str) -> Vec<Diagnostic> {
    text.lines()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("error") || lower.contains(": error") || lower.contains("warning:")
        })
        .take(200)
        .map(|line| Diagnostic {
            severity: if line.to_ascii_lowercase().contains("warning") {
                "warning".to_owned()
            } else {
                "error".to_owned()
            },
            line: line.chars().take(500).collect(),
        })
        .collect()
}

/// Outcome of an authorized build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutcome {
    /// Final execution state.
    pub state: ExecutionState,
    /// Exact exit status.
    pub exit_code: Option<i32>,
    /// Parsed diagnostics.
    pub diagnostics: Vec<Diagnostic>,
    /// Retained stdout bytes.
    pub stdout_bytes: usize,
    /// Retained stderr bytes.
    pub stderr_bytes: usize,
}

impl BuildOutcome {
    /// True only when the process exited successfully.
    pub fn success(&self) -> bool {
        self.state == ExecutionState::Succeeded
    }
}

/// Runs builds through the controlled execution path.
pub struct BuildManager {
    controller: ExecutionController,
    policy: Policy,
}

impl BuildManager {
    /// Creates a manager with explicit dependencies.
    pub fn new(controller: ExecutionController, policy: Policy) -> Self {
        Self { controller, policy }
    }

    /// Detects a build system and creates a plan.
    pub fn plan(&self, root: &Path, executable: PathBuf) -> Result<CommandPlan> {
        let system = detect_build_system(root).ok_or_else(|| {
            OmegaError::new(
                "dev.build_system_unknown",
                ErrorCategory::Unsupported,
                Retryability::AfterUserAction,
                "no supported build manifest was found",
            )
        })?;
        Ok(CommandPlan::for_system(
            system,
            executable,
            root.to_path_buf(),
        ))
    }

    /// Executes an authorized build.
    pub async fn run(&self, plan: &CommandPlan) -> Result<BuildOutcome> {
        let request = plan.request(Origin::Build);
        let permit = self
            .policy
            .issue_execution_permit(&request.authorization_request())?;
        let result = self.controller.start(request, &permit)?.wait().await?;
        Ok(BuildOutcome {
            state: result.state,
            exit_code: result.exit_code,
            diagnostics: parse_diagnostics(&text(&result)),
            stdout_bytes: result.stdout.len(),
            stderr_bytes: result.stderr.len(),
        })
    }
}

/// Parsed test counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TestCounts {
    /// Passing tests.
    pub passed: u32,
    /// Failing tests.
    pub failed: u32,
    /// Ignored tests.
    pub skipped: u32,
}

/// Outcome of an authorized test run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOutcome {
    /// Final execution state.
    pub state: ExecutionState,
    /// Exact exit status.
    pub exit_code: Option<i32>,
    /// Parsed counts, zero when the format is unknown.
    pub counts: TestCounts,
    /// Full retained output.
    pub output: String,
}

impl TestOutcome {
    /// True only when the process exited successfully and no failures were parsed.
    pub fn success(&self) -> bool {
        self.state == ExecutionState::Succeeded && self.counts.failed == 0
    }
}

/// Runs tests through the controlled execution path.
pub struct TestManager {
    controller: ExecutionController,
    policy: Policy,
}

impl TestManager {
    /// Creates a manager with explicit dependencies.
    pub fn new(controller: ExecutionController, policy: Policy) -> Self {
        Self { controller, policy }
    }

    /// Executes an authorized test plan.
    pub async fn run(&self, plan: &CommandPlan) -> Result<TestOutcome> {
        let request = plan.request(Origin::Test);
        let permit = self
            .policy
            .issue_execution_permit(&request.authorization_request())?;
        let result = self.controller.start(request, &permit)?.wait().await?;
        let output = text(&result);
        Ok(TestOutcome {
            state: result.state,
            exit_code: result.exit_code,
            counts: parse_test_counts(&output),
            output,
        })
    }
}

fn parse_test_counts(output: &str) -> TestCounts {
    let mut counts = TestCounts::default();
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("test result:") {
            continue;
        }
        for (marker, target) in [
            (" passed", &mut counts.passed),
            (" failed", &mut counts.failed),
            (" ignored", &mut counts.skipped),
        ] {
            if let Some(position) = lower.find(marker) {
                let prefix = &lower[..position];
                if let Some(value) = prefix
                    .split_whitespace()
                    .last()
                    .and_then(|v| v.parse().ok())
                {
                    *target = value;
                }
            }
        }
    }
    counts
}

/// A tracked artifact with integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// Stable artifact identifier.
    pub id: ArtifactId,
    /// Filesystem path.
    pub path: PathBuf,
    /// Artifact kind label.
    pub kind: String,
    /// SHA-256 of file bytes.
    pub digest: String,
    /// Byte size.
    pub bytes: u64,
    /// Creation timestamp in milliseconds.
    pub created_at_ms: u64,
}

/// In-memory artifact ledger with export support.
#[derive(Debug, Default)]
pub struct ArtifactManager {
    artifacts: Vec<Artifact>,
}

impl ArtifactManager {
    /// Creates an empty ledger.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a file as an artifact.
    pub fn record(&mut self, path: &Path, kind: impl Into<String>) -> Result<Artifact> {
        let bytes = std::fs::read(path).map_err(|_| {
            OmegaError::new(
                "artifact.unreadable",
                ErrorCategory::Storage,
                Retryability::Never,
                "artifact could not be read",
            )
        })?;
        let artifact = Artifact {
            id: ArtifactId::new(),
            path: path.to_path_buf(),
            kind: kind.into(),
            digest: format!("{:x}", Sha256::digest(&bytes)),
            bytes: bytes.len() as u64,
            created_at_ms: now_ms(),
        };
        self.artifacts.push(artifact.clone());
        Ok(artifact)
    }

    /// Returns artifacts of a given kind.
    pub fn by_kind(&self, kind: &str) -> Vec<Artifact> {
        self.artifacts
            .iter()
            .filter(|artifact| artifact.kind == kind)
            .cloned()
            .collect()
    }

    /// Exports the ledger as JSON.
    pub fn export(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.artifacts)?)
    }
}

/// Tracks authorized development servers and their process handles.
#[derive(Debug, Default)]
pub struct DevServerManager {
    servers: HashMap<ExecutionId, ExecutionHandle>,
}

impl DevServerManager {
    /// Creates an empty manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts an authorized development server.
    pub async fn start(
        &mut self,
        controller: &ExecutionController,
        policy: &Policy,
        plan: &CommandPlan,
    ) -> Result<ExecutionId> {
        let request = plan.request(Origin::User);
        let permit = policy.issue_execution_permit(&request.authorization_request())?;
        let handle = controller.start(request, &permit)?;
        let id = handle.id;
        self.servers.insert(id, handle);
        Ok(id)
    }

    /// Stops a server by cancelling its process group.
    pub async fn stop(&mut self, id: ExecutionId) -> Result<()> {
        let handle = self.servers.remove(&id).ok_or_else(|| {
            OmegaError::new(
                "dev.server_missing",
                ErrorCategory::NotFound,
                Retryability::Never,
                "development server is not tracked",
            )
        })?;
        handle.cancel().await;
        Ok(())
    }

    /// Checks whether a TCP endpoint accepts a connection.
    pub fn health_check(address: &str) -> bool {
        let Ok(socket) = address.parse::<SocketAddr>() else {
            return false;
        };
        TcpStream::connect_timeout(&socket, Duration::from_millis(500)).is_ok()
    }

    /// Returns the number of tracked servers.
    pub fn len(&self) -> usize {
        self.servers.len()
    }

    /// Returns true when no servers are tracked.
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }
}

/// Read-only editor-facing document service.
#[derive(Debug, Clone)]
pub struct EditorService {
    max_document_bytes: u64,
}

impl Default for EditorService {
    fn default() -> Self {
        Self {
            max_document_bytes: 1_048_576,
        }
    }
}

impl EditorService {
    /// Reads a bounded document as UTF-8.
    pub fn open_document(&self, path: &Path) -> Result<String> {
        let bytes = std::fs::read(path).map_err(|_| {
            OmegaError::new(
                "editor.read_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "document could not be read",
            )
        })?;
        if bytes.len() as u64 > self.max_document_bytes {
            return Err(OmegaError::new(
                "editor.document_too_large",
                ErrorCategory::Resource,
                Retryability::Never,
                "document exceeds the read budget",
            ));
        }
        String::from_utf8(bytes).map_err(|_| {
            OmegaError::new(
                "editor.encoding_unsupported",
                ErrorCategory::Unsupported,
                Retryability::Never,
                "document is not valid UTF-8",
            )
        })
    }

    /// Produces a bounded line-level diff preview.
    pub fn diff_preview(&self, old: &str, new: &str) -> String {
        let mut lines = Vec::new();
        for line in old.lines() {
            lines.push(format!("-{line}"));
        }
        for line in new.lines() {
            lines.push(format!("+{line}"));
        }
        lines.truncate(500);
        lines.join("\n")
    }

    /// Exposes parsed build diagnostics to an editor.
    pub fn diagnostics(&self, outcome: &BuildOutcome) -> Vec<Diagnostic> {
        outcome.diagnostics.clone()
    }
}

fn text(result: &ExecutionResult) -> String {
    let mut output = String::from_utf8_lossy(&result.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&result.stderr));
    output
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use omega_policy::PolicyFile;
    use omega_types::TaskId;

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("omega-dev-{label}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create");
        path
    }

    fn policy_for(exe: &Path) -> Policy {
        Policy::from_file(&PolicyFile {
            version: 1,
            allowed_executables: vec![exe.to_string_lossy().into_owned()],
            allow_agent_requests: true,
            ..Default::default()
        })
        .expect("policy")
    }

    fn probe() -> PathBuf {
        #[cfg(windows)]
        {
            PathBuf::from(r"C:\Windows\System32\hostname.exe")
        }
        #[cfg(not(windows))]
        {
            PathBuf::from("/bin/echo")
        }
    }

    #[test]
    fn detects_build_system() {
        let root = temp_dir("detect");
        std::fs::write(root.join("Cargo.toml"), b"[package]\n").expect("write");
        assert_eq!(detect_build_system(&root), Some(BuildSystem::Cargo));
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn parses_test_counts() {
        let counts = parse_test_counts("test result: ok. 12 passed; 1 failed; 2 ignored; finished");
        assert_eq!(
            counts,
            TestCounts {
                passed: 12,
                failed: 1,
                skipped: 2
            }
        );
    }

    #[test]
    fn artifacts_carry_digests() {
        let root = temp_dir("artifact");
        let file = root.join("build.bin");
        std::fs::write(&file, b"artifact bytes").expect("write");
        let mut manager = ArtifactManager::new();
        let artifact = manager.record(&file, "build").expect("record");
        assert_eq!(artifact.bytes, 14);
        assert_eq!(manager.by_kind("build").len(), 1);
        assert!(manager.export().expect("export").contains("digest"));
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn editor_diff_is_bounded() {
        let service = EditorService::default();
        let preview = service.diff_preview("a\nb", "a\nc");
        assert!(preview.contains("-b"));
        assert!(preview.contains("+c"));
    }

    #[tokio::test]
    async fn build_runs_through_authorization() {
        let exe = probe();
        if !exe.exists() {
            return;
        }
        let root = temp_dir("build");
        std::fs::write(root.join("Cargo.toml"), b"[package]\n").expect("write");
        let manager = BuildManager::new(ExecutionController::new(), policy_for(&exe));
        let plan = CommandPlan {
            executable: exe.clone(),
            args: Vec::new(),
            working_dir: root.clone(),
        };
        let outcome = manager.run(&plan).await.expect("run");
        assert!(outcome.success());
        assert_eq!(outcome.exit_code, Some(0));
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[tokio::test]
    async fn unauthorized_build_is_denied() {
        let exe = probe();
        let root = temp_dir("deny");
        let manager = BuildManager::new(
            ExecutionController::new(),
            Policy::from_file(&PolicyFile {
                version: 1,
                ..Default::default()
            })
            .expect("empty policy"),
        );
        let plan = CommandPlan {
            executable: exe,
            args: Vec::new(),
            working_dir: root.clone(),
        };
        assert!(manager.run(&plan).await.is_err());
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn health_check_rejects_invalid_address() {
        assert!(!DevServerManager::health_check("not-an-address"));
    }

    #[test]
    fn task_id_is_distinct_from_artifact_id() {
        assert_ne!(TaskId::new().to_string(), ArtifactId::new().to_string());
    }
}
