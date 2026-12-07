//! Real stdio MCP transport.
//!
//! The child receives only the environment explicitly supplied by the caller:
//! provider credentials are never inherited. Every read is bounded and timed.
//! The child is killed on drop so an abandoned session cannot linger.

use crate::McpTransport;
use async_trait::async_trait;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use std::{collections::HashMap, path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    time::timeout,
};

const MAX_RESPONSE_BYTES: usize = 1_048_576;

/// A newline-delimited JSON-RPC transport over child stdin/stdout.
pub struct StdioMcpTransport {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<tokio::process::ChildStdout>,
    timeout: Duration,
}

impl StdioMcpTransport {
    /// Spawns an MCP server. `environment` is the complete child environment;
    /// nothing is inherited from the parent.
    pub async fn spawn(
        executable: PathBuf,
        args: Vec<String>,
        environment: HashMap<String, String>,
        timeout: Duration,
    ) -> Result<Self> {
        if timeout.is_zero() {
            return Err(invalid("timeout", "MCP timeout must be greater than zero"));
        }
        // env_clear() removes PATH, so resolve a bare executable name before
        // spawning using the parent's PATH. The child still inherits nothing.
        let executable = resolve_executable(&executable)?;
        let mut command = Command::new(&executable);
        command
            .args(&args)
            .env_clear()
            .envs(environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|err| {
            OmegaError::new(
                "mcp.transport_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "MCP server could not be started",
            )
            .with_context("field", SafeValue::Text("executable".to_owned()))
            .with_context("reason", SafeValue::Text(err.to_string()))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| invalid("stdin", "MCP stdin was not available"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| invalid("stdout", "MCP stdout was not available"))?;
        Ok(Self {
            child,
            stdin,
            reader: BufReader::new(stdout),
            timeout,
        })
    }

    /// Attempts a clean shutdown. On failure the child is killed on drop.
    pub async fn shutdown(&mut self) -> Result<()> {
        let _ = self.stdin.shutdown().await;
        let _ = timeout(self.timeout, self.child.wait()).await;
        Ok(())
    }
}

#[async_trait]
impl McpTransport for StdioMcpTransport {
    async fn round_trip(&mut self, request: &str) -> Result<String> {
        let mut framed = request.to_owned();
        framed.push('\n');
        timeout(self.timeout, self.stdin.write_all(framed.as_bytes()))
            .await
            .map_err(|_| transport_error("write_timeout"))?
            .map_err(|_| transport_error("write_failed"))?;
        timeout(self.timeout, self.stdin.flush())
            .await
            .map_err(|_| transport_error("flush_timeout"))?
            .map_err(|_| transport_error("flush_failed"))?;

        let mut line = String::new();
        let read = timeout(self.timeout, self.reader.read_line(&mut line))
            .await
            .map_err(|_| transport_error("read_timeout"))?
            .map_err(|_| transport_error("read_failed"))?;
        if read == 0 || line.len() > MAX_RESPONSE_BYTES {
            return Err(transport_error("invalid_response_size"));
        }
        Ok(line.trim_end().to_owned())
    }
}

fn resolve_executable(executable: &PathBuf) -> Result<PathBuf> {
    if executable.is_absolute() {
        return Ok(executable.clone());
    }
    let path =
        std::env::var_os("PATH").ok_or_else(|| invalid("path", "parent PATH is unavailable"))?;
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.BAT;.CMD;.COM".to_owned());
    for directory in std::env::split_paths(&path) {
        // Prefer executable extensions; a bare file may be a non-Windows stub.
        for extension in extensions.split(';') {
            if extension.is_empty() {
                continue;
            }
            let name = format!("{}{}", executable.to_string_lossy(), extension);
            let candidate = directory.join(name);
            let text = candidate.to_string_lossy().to_ascii_lowercase();
            if candidate.is_file() && !text.contains("windowsapps") {
                return Ok(candidate);
            }
        }
        let plain = directory.join(executable);
        let text = plain.to_string_lossy().to_ascii_lowercase();
        if plain.is_file() && !text.contains("windowsapps") {
            return Ok(plain);
        }
    }
    Err(invalid(
        "executable",
        "executable was not found on parent PATH",
    ))
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "mcp.transport_invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "MCP stdio transport arguments are invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn transport_error(detail: &'static str) -> OmegaError {
    OmegaError::new(
        "mcp.transport_failed",
        ErrorCategory::Execution,
        Retryability::Transient,
        "MCP stdio transport failed",
    )
    .with_context("detail", SafeValue::Code(detail.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mcp_echo.py")
    }

    /// Locates a real Python interpreter without assuming the host's tooling.
    ///
    /// The previous version ran `where python`, which only exists on Windows, so
    /// the test failed on Linux and macOS. It also had to filter `WindowsApps`,
    /// the App Execution Alias stub that exists but is not a working
    /// interpreter. This tries the interpreter names each platform actually
    /// uses, then asks the OS to verify the candidate really starts.
    fn find_python() -> Option<PathBuf> {
        let candidates: &[&str] = if cfg!(windows) {
            &["python.exe", "python3.exe", "py.exe"]
        } else {
            &["python3", "python"]
        };

        // Resolve through PATH rather than hard-coding an install location.
        let path = std::env::var_os("PATH")?;
        for directory in std::env::split_paths(&path) {
            for name in candidates {
                let candidate = directory.join(name);
                if !candidate.is_file() {
                    continue;
                }
                // Skip the Windows Store alias stub: it launches the Store
                // instead of a Python that can run the fixture.
                if candidate
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("windowsapps")
                {
                    continue;
                }
                // Confirm it is a real interpreter before handing it to the
                // transport, which would otherwise fail obscurely.
                let works = std::process::Command::new(&candidate)
                    .arg("--version")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|status| status.success())
                    .unwrap_or(false);
                if works {
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[tokio::test]
    async fn real_stdio_round_trip_and_environment_isolation() {
        let mut env = HashMap::new();
        env.insert("OMEGA_TEST_VALUE".to_owned(), "visible".to_owned());
        let Some(located) = find_python() else {
            // An absent interpreter is an environment fact, not a product
            // defect. Skipping is honest; fabricating a pass would not be.
            eprintln!("skipping: no working python interpreter found on this host");
            return;
        };
        let mut transport = StdioMcpTransport::spawn(
            located,
            vec![fixture().to_string_lossy().into_owned()],
            env,
            Duration::from_secs(5),
        )
        .await
        .expect("spawn");
        let response = transport
            .round_trip(
                r#"{"jsonrpc":"2.0","id":1,"method":"echo","params":{"key":"OMEGA_TEST_VALUE"}}"#,
            )
            .await
            .expect("round trip");
        assert!(response.contains("visible"), "{response}");
        let hidden = transport
            .round_trip(r#"{"jsonrpc":"2.0","id":2,"method":"echo","params":{"key":"PATH"}}"#)
            .await
            .expect("round trip");
        assert!(
            !hidden.contains("cargo"),
            "parent environment leaked: {hidden}"
        );
        transport.shutdown().await.expect("shutdown");
    }
}
