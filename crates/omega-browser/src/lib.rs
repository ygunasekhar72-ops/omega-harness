//! Local browser service backed by the Chrome DevTools Protocol.
//!
//! Page content is untrusted data. No page can reach authorization or tool code
//! through this module. Each session uses an isolated temporary profile.

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_execution::{ExecutionController, ExecutionHandle, ExecutionRequest};
use omega_policy::Policy;
use omega_types::BrowserSessionId;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, time::Duration};
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Request to create an isolated browser session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRequest {
    /// Session identifier.
    pub id: BrowserSessionId,
    /// Exact browser executable path granted by policy.
    pub executable: PathBuf,
    /// Starting URL.
    pub url: String,
    /// Viewport width.
    pub width: u32,
    /// Viewport height.
    pub height: u32,
    /// Maximum bytes retained for DOM/screenshot observations.
    pub max_output: u64,
    /// Origin of the request. Agent requests must respect `allow_agent_requests`.
    pub origin: omega_policy::Origin,
}

impl Default for BrowserRequest {
    fn default() -> Self {
        Self {
            id: BrowserSessionId::new(),
            executable: PathBuf::new(),
            url: "about:blank".to_owned(),
            width: 1280,
            height: 720,
            max_output: 1_048_576,
            origin: omega_policy::Origin::User,
        }
    }
}

/// A captured browser event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserEvent {
    /// Event source such as `console`, `exception` or `log`.
    pub source: String,
    /// Severity label.
    pub level: String,
    /// Bounded message text.
    pub message: String,
}

/// DOM inspection result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomSnapshot {
    /// Bounded HTML text.
    pub html: String,
    /// True when the snapshot was explicitly truncated.
    pub truncated: bool,
}

/// Accessibility snapshot result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibilitySnapshot {
    /// Bounded `role: name` lines.
    pub nodes: Vec<String>,
}

/// Screenshot result with integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// Decoded PNG bytes.
    pub bytes: Vec<u8>,
    /// SHA-256 digest of the bytes.
    pub digest: String,
}

struct BrowserSession {
    handle: ExecutionHandle,
    socket: Socket,
    next_id: u64,
    max_output: u64,
    profile: PathBuf,
    events: Vec<BrowserEvent>,
}

/// Bounded manager of isolated browser sessions.
pub struct BrowserService {
    controller: ExecutionController,
    policy: Policy,
    max_sessions: usize,
    sessions: HashMap<BrowserSessionId, BrowserSession>,
}

impl BrowserService {
    /// Creates a service with an explicit session limit.
    pub fn new(
        controller: ExecutionController,
        policy: Policy,
        max_sessions: usize,
    ) -> Result<Self> {
        if max_sessions == 0 {
            return Err(invalid("max_sessions", "must be greater than zero"));
        }
        Ok(Self {
            controller,
            policy,
            max_sessions,
            sessions: HashMap::new(),
        })
    }

    /// Returns the active session identifiers.
    pub fn list(&self) -> Vec<BrowserSessionId> {
        self.sessions.keys().copied().collect()
    }

    /// Opens a browser session with an isolated profile and CDP connection.
    pub async fn open(&mut self, request: BrowserRequest) -> Result<()> {
        request.validate()?;
        if self.sessions.contains_key(&request.id) {
            return Err(invalid("id", "session already exists"));
        }
        if self.sessions.len() >= self.max_sessions {
            return Err(invalid("max_sessions", "session limit reached"));
        }

        let port = free_port()?;
        let profile = std::env::temp_dir().join(format!("omega-browser-{}", request.id));
        std::fs::create_dir_all(&profile).map_err(|_| {
            OmegaError::new(
                "browser.profile_failed",
                ErrorCategory::Storage,
                Retryability::Never,
                "isolated browser profile could not be created",
            )
        })?;
        let args = vec![
            "--headless=new".to_owned(),
            format!("--remote-debugging-port={port}"),
            format!("--user-data-dir={}", profile.display()),
            "--no-first-run".to_owned(),
            "--no-default-browser-check".to_owned(),
            "--disable-gpu".to_owned(),
            "--remote-allow-origins=http://127.0.0.1,http://localhost".to_owned(),
            format!("--window-size={},{}", request.width, request.height),
            request.url.clone(),
        ];
        let browser_request = ExecutionRequest {
            executable: request.executable,
            args,
            env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
            timeout: Duration::from_secs(300),
            output_budget: 65_536,
            origin: request.origin,
            ..Default::default()
        };
        let permit = self
            .policy
            .issue_execution_permit(&browser_request.authorization_request())?;
        let handle = self.controller.start(browser_request, &permit)?;

        let websocket_url = wait_for_target(port).await?;
        let (socket, _) = connect_async(&websocket_url).await.map_err(|_| {
            OmegaError::new(
                "browser.cdp_connect_failed",
                ErrorCategory::Execution,
                Retryability::Never,
                "browser CDP endpoint could not be reached",
            )
        })?;
        let mut session = BrowserSession {
            handle,
            socket,
            next_id: 1,
            max_output: request.max_output,
            profile,
            events: Vec::new(),
        };
        call(&mut session, "Page.enable", json!({})).await?;
        call(&mut session, "Runtime.enable", json!({})).await?;
        call(&mut session, "Log.enable", json!({})).await?;
        self.sessions.insert(request.id, session);
        Ok(())
    }

    /// Navigates to a URL and waits for the document to complete loading.
    pub async fn navigate(&mut self, id: BrowserSessionId, url: String) -> Result<()> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(invalid("url", "must be an http(s) URL"));
        }
        let session = self.session_mut(id)?;
        call(session, "Page.navigate", json!({"url": url})).await?;
        for _ in 0..100 {
            let value = call(
                session,
                "Runtime.evaluate",
                json!({"expression": "document.readyState", "returnByValue": true}),
            )
            .await?;
            if value["result"]["result"]["value"].as_str() == Some("complete") {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Err(OmegaError::new(
            "browser.navigation_timeout",
            ErrorCategory::Execution,
            Retryability::Never,
            "document did not finish loading",
        ))
    }

    /// Returns a bounded HTML snapshot.
    pub async fn dom_snapshot(&mut self, id: BrowserSessionId) -> Result<DomSnapshot> {
        let session = self.session_mut(id)?;
        let value = call(
            session,
            "Runtime.evaluate",
            json!({
                "expression": "document.documentElement.outerHTML",
                "returnByValue": true
            }),
        )
        .await?;
        let html = value["result"]["result"]["value"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        Ok(bound_text(html, session.max_output))
    }

    /// Returns a bounded accessibility tree projection.
    pub async fn accessibility_snapshot(
        &mut self,
        id: BrowserSessionId,
    ) -> Result<AccessibilitySnapshot> {
        let session = self.session_mut(id)?;
        let value = call(session, "Accessibility.getFullAXTree", json!({})).await?;
        let mut nodes = Vec::new();
        if let Some(array) = value["result"]["nodes"].as_array() {
            for node in array.iter().take(200) {
                let role = node["role"]["value"].as_str().unwrap_or("unknown");
                let name = node["name"]["value"].as_str().unwrap_or("");
                nodes.push(format!("{role}: {name}"));
            }
        }
        Ok(AccessibilitySnapshot { nodes })
    }

    /// Captures a bounded PNG screenshot.
    pub async fn screenshot(&mut self, id: BrowserSessionId) -> Result<Screenshot> {
        let session = self.session_mut(id)?;
        let value = call(
            session,
            "Page.captureScreenshot",
            json!({"format": "png", "captureBeyondViewport": false}),
        )
        .await?;
        let encoded = value["result"]["data"].as_str().unwrap_or("");
        let bytes = STANDARD.decode(encoded).map_err(|_| {
            OmegaError::new(
                "browser.screenshot_decode_failed",
                ErrorCategory::Provider,
                Retryability::Never,
                "screenshot data could not be decoded",
            )
        })?;
        if bytes.len() as u64 > session.max_output {
            return Err(OmegaError::new(
                "browser.screenshot_too_large",
                ErrorCategory::Resource,
                Retryability::Never,
                "screenshot exceeds the output budget",
            ));
        }
        Ok(Screenshot {
            digest: digest(&bytes),
            bytes,
        })
    }

    /// Returns captured console errors and exceptions.
    pub async fn console_errors(&mut self, id: BrowserSessionId) -> Vec<BrowserEvent> {
        let Some(session) = self.sessions.get(&id) else {
            return Vec::new();
        };
        session
            .events
            .iter()
            .filter(|event| event.level == "error")
            .cloned()
            .collect()
    }

    /// Evaluates JavaScript in the page and returns the JSON result.
    pub async fn evaluate(&mut self, id: BrowserSessionId, expression: &str) -> Result<Value> {
        let session = self.session_mut(id)?;
        let response = call(
            session,
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        )
        .await?;
        Ok(response["result"]["result"]["value"].clone())
    }

    /// Clicks an element using a bounded CSS selector expression.
    pub async fn click(&mut self, id: BrowserSessionId, selector: &str) -> Result<bool> {
        let escaped = selector.replace('\\', "\\\\").replace('\'', "\\'");
        let expression = format!(
            "(() => {{ const element = document.querySelector('{escaped}'); if (!element) return false; element.click(); return true; }})()"
        );
        Ok(self.evaluate(id, &expression).await? == Value::Bool(true))
    }

    /// Types text into the first element matching a selector.
    pub async fn type_text(
        &mut self,
        id: BrowserSessionId,
        selector: &str,
        text: &str,
    ) -> Result<bool> {
        let escaped_selector = selector.replace('\\', "\\\\").replace('\'', "\\'");
        let escaped_text = text.replace('\\', "\\\\").replace('\'', "\\'");
        let expression = format!(
            "(() => {{ const element = document.querySelector('{escaped_selector}'); if (!element) return false; element.value = '{escaped_text}'; element.dispatchEvent(new Event('input', {{bubbles:true}})); return true; }})()"
        );
        Ok(self.evaluate(id, &expression).await? == Value::Bool(true))
    }

    /// Collects CDP performance metrics for a session.
    pub async fn metrics(&mut self, id: BrowserSessionId) -> Result<Value> {
        let session = self.session_mut(id)?;
        call(session, "Performance.enable", json!({})).await?;
        let response = call(session, "Performance.getMetrics", json!({})).await?;
        Ok(response["result"]["metrics"].clone())
    }

    /// Closes a session and removes its isolated profile.
    pub async fn close(&mut self, id: BrowserSessionId) -> Result<()> {
        let session = self.sessions.remove(&id).ok_or_else(|| {
            OmegaError::new(
                "browser.session_missing",
                ErrorCategory::NotFound,
                Retryability::Never,
                "browser session does not exist",
            )
        })?;
        session.handle.cancel().await;
        let _ = std::fs::remove_dir_all(&session.profile);
        Ok(())
    }

    fn session_mut(&mut self, id: BrowserSessionId) -> Result<&mut BrowserSession> {
        self.sessions.get_mut(&id).ok_or_else(|| {
            OmegaError::new(
                "browser.session_missing",
                ErrorCategory::NotFound,
                Retryability::Never,
                "browser session does not exist",
            )
        })
    }
}

impl BrowserRequest {
    fn validate(&self) -> Result<()> {
        if self.executable.as_os_str().is_empty() {
            return Err(invalid("executable", "must not be empty"));
        }
        if self.width == 0 || self.height == 0 {
            return Err(invalid("viewport", "must be greater than zero"));
        }
        if self.max_output == 0 {
            return Err(invalid("max_output", "must be greater than zero"));
        }
        Ok(())
    }
}

fn free_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|_| invalid("port", "could not allocate a local port"))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|_| invalid("port", "could not read allocated port"))
}

async fn wait_for_target(port: u16) -> Result<String> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    for _ in 0..200 {
        if let Ok(response) = reqwest::get(&url).await
            && let Ok(targets) = response.json::<Vec<Value>>().await
        {
            for target in targets {
                if target["type"].as_str() == Some("page")
                    && let Some(websocket) = target["webSocketDebuggerUrl"].as_str()
                    && (websocket.starts_with(&format!("ws://127.0.0.1:{port}/"))
                        || websocket.starts_with(&format!("ws://localhost:{port}/")))
                {
                    return Ok(websocket.to_owned());
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(OmegaError::new(
        "browser.target_timeout",
        ErrorCategory::Execution,
        Retryability::Never,
        "no browser page target appeared",
    ))
}

async fn call(session: &mut BrowserSession, method: &str, params: Value) -> Result<Value> {
    let id = session.next_id;
    session.next_id += 1;
    session
        .socket
        .send(Message::Text(
            json!({"id": id, "method": method, "params": params})
                .to_string()
                .into(),
        ))
        .await
        .map_err(|_| invalid("cdp", "command could not be sent"))?;

    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let message = match session.socket.next().await {
                Some(Ok(message)) => message,
                Some(Err(_)) => return Err(invalid("cdp", "socket error")),
                None => {
                    return Err(OmegaError::new(
                        "browser.cdp_closed",
                        ErrorCategory::Execution,
                        Retryability::Never,
                        "CDP connection closed",
                    ));
                }
            };
            let Message::Text(text) = message else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if value["id"].as_u64() == Some(id) {
                if let Some(error) = value.get("error") {
                    return Err(OmegaError::new(
                        "browser.cdp_error",
                        ErrorCategory::Provider,
                        Retryability::Never,
                        "browser command failed",
                    )
                    .with_context("cdp_code", SafeValue::Code(error["code"].to_string())));
                }
                return Ok(value);
            }
            collect_event(session, &value);
        }
    })
    .await
    .map_err(|_| {
        OmegaError::new(
            "browser.cdp_timeout",
            ErrorCategory::Execution,
            Retryability::Never,
            "browser command timed out",
        )
    })?
}

fn collect_event(session: &mut BrowserSession, value: &Value) {
    let Some(method) = value["method"].as_str() else {
        return;
    };
    let (source, level, message) = match method {
        "Runtime.consoleAPICalled" => {
            let level = value["params"]["type"].as_str().unwrap_or("log").to_owned();
            let text = value["params"]["args"]
                .as_array()
                .map(|args| {
                    args.iter()
                        .filter_map(|arg| arg["value"].as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            ("console".to_owned(), level, text)
        }
        "Runtime.exceptionThrown" => (
            "exception".to_owned(),
            "error".to_owned(),
            value["params"]["exceptionDetails"]["text"]
                .as_str()
                .unwrap_or("exception")
                .to_owned(),
        ),
        "Log.entryAdded" => (
            "log".to_owned(),
            value["params"]["entry"]["level"]
                .as_str()
                .unwrap_or("log")
                .to_owned(),
            value["params"]["entry"]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
        ),
        _ => return,
    };
    if session.events.len() < 200 {
        session.events.push(BrowserEvent {
            source,
            level,
            message: message.chars().take(500).collect(),
        });
    }
}

fn bound_text(text: String, limit: u64) -> DomSnapshot {
    let allowed = usize::try_from(limit).unwrap_or(usize::MAX);
    if text.len() <= allowed {
        return DomSnapshot {
            html: text,
            truncated: false,
        };
    }
    let mut html = text;
    html.truncate(allowed);
    html.push_str("\n[OUTPUT TRUNCATED]");
    DomSnapshot {
        html,
        truncated: true,
    }
}

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "browser.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "browser request is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_requests_are_rejected() {
        let mut request = BrowserRequest::default();
        assert!(request.validate().is_err());
        request.executable = PathBuf::from("/bin/false");
        assert!(request.validate().is_ok());
        request.width = 0;
        assert!(request.validate().is_err());
    }

    #[test]
    fn zero_session_limit_is_rejected() {
        let policy = Policy::from_file(&omega_policy::PolicyFile {
            version: 1,
            ..Default::default()
        })
        .expect("policy");
        assert!(BrowserService::new(ExecutionController::new(), policy, 0).is_err());
    }

    #[test]
    fn output_is_explicitly_bounded() {
        let result = bound_text("x".repeat(100), 10);
        assert!(result.truncated);
        assert!(result.html.contains("[OUTPUT TRUNCATED]"));
    }
}
