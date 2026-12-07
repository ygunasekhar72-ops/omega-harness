//! Versioned local client protocol with explicit access control.
//!
//! The server binds only to a caller-supplied address. No public bind is
//! performed by default, and every request requires a shared token.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// Current protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

fn require_loopback(address: &str) -> Result<()> {
    let allowed = address.starts_with("127.0.0.1:")
        || address.starts_with("[::1]:")
        || address.starts_with("localhost:");
    if allowed {
        Ok(())
    } else {
        Err(OmegaError::new(
            "protocol.bind_not_loopback",
            ErrorCategory::Authorization,
            Retryability::Never,
            "local protocol may bind only to a loopback address",
        ))
    }
}

/// A versioned request envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestEnvelope {
    /// Protocol version.
    pub version: u32,
    /// Client-generated request identifier.
    pub request_id: String,
    /// Method name.
    pub method: String,
    /// Method parameters.
    pub params: Value,
    /// Shared access token.
    pub token: String,
}

/// A versioned response envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseEnvelope {
    /// Protocol version.
    pub version: u32,
    /// Echoed request identifier.
    pub request_id: String,
    /// Whether the request succeeded.
    pub ok: bool,
    /// Structured result.
    pub result: Option<Value>,
    /// Stable error code when unsuccessful.
    pub error: Option<String>,
}

/// Local protocol server with token access control.
pub struct LocalProtocolServer {
    token: String,
    max_message_bytes: usize,
}

impl LocalProtocolServer {
    /// Creates a server. An empty token is rejected.
    pub fn new(token: impl Into<String>, max_message_bytes: usize) -> Result<Self> {
        let token = token.into();
        if token.is_empty() || max_message_bytes == 0 {
            return Err(OmegaError::new(
                "protocol.config_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "token and message limit must be non-empty",
            ));
        }
        Ok(Self {
            token,
            max_message_bytes,
        })
    }

    /// Handles one newline-delimited JSON request.
    pub fn handle(&self, line: &str) -> Result<String> {
        if line.len() > self.max_message_bytes {
            return Err(OmegaError::new(
                "protocol.message_too_large",
                ErrorCategory::Resource,
                Retryability::Never,
                "protocol message exceeds the configured limit",
            ));
        }
        let request: RequestEnvelope = serde_json::from_str(line)?;
        if request.version != PROTOCOL_VERSION {
            return Err(OmegaError::new(
                "protocol.version_mismatch",
                ErrorCategory::Unsupported,
                Retryability::AfterUserAction,
                "unsupported local protocol version",
            )
            .with_context("version", SafeValue::Count(request.version.into())));
        }
        if !constant_time_eq(request.token.as_bytes(), self.token.as_bytes()) {
            return Err(OmegaError::new(
                "protocol.unauthorized",
                ErrorCategory::Authorization,
                Retryability::Never,
                "local client token was rejected",
            ));
        }
        let result = match request.method.as_str() {
            "ping" => Some(Value::String("pong".to_owned())),
            "status" => Some(serde_json::json!({"protocol": PROTOCOL_VERSION, "state": "ready"})),
            _ => {
                return Err(OmegaError::new(
                    "protocol.method_unknown",
                    ErrorCategory::Unsupported,
                    Retryability::Never,
                    "unknown local protocol method",
                ));
            }
        };
        Ok(serde_json::to_string(&ResponseEnvelope {
            version: PROTOCOL_VERSION,
            request_id: request.request_id,
            ok: true,
            result,
            error: None,
        })?)
    }

    /// Serves newline-delimited JSON on a caller-supplied loopback address.
    pub async fn serve_loopback(&self, address: &str) -> Result<()> {
        require_loopback(address)?;
        let listener = TcpListener::bind(address).await.map_err(|_| {
            OmegaError::new(
                "protocol.bind_failed",
                ErrorCategory::Execution,
                Retryability::AfterUserAction,
                "local protocol endpoint could not be bound",
            )
        })?;
        let server = Arc::new(Self {
            token: self.token.clone(),
            max_message_bytes: self.max_message_bytes,
        });
        loop {
            let (socket, _) = listener.accept().await.map_err(|_| {
                OmegaError::new(
                    "protocol.accept_failed",
                    ErrorCategory::Execution,
                    Retryability::Transient,
                    "local connection could not be accepted",
                )
            })?;
            let server = Arc::clone(&server);
            tokio::spawn(async move {
                let mut reader = BufReader::new(socket);
                let mut line = String::new();
                let read = reader.read_line(&mut line).await.unwrap_or(0);
                if read == 0 {
                    return;
                }
                if line.len() > server.max_message_bytes {
                    let rejection = serde_json::to_string(&ResponseEnvelope {
                        version: PROTOCOL_VERSION,
                        request_id: String::new(),
                        ok: false,
                        result: None,
                        error: Some("protocol.message_too_large".to_owned()),
                    })
                    .unwrap_or_else(|_| "{}".to_owned());
                    let _ = reader.write_all(format!("{rejection}\n").as_bytes()).await;
                    return;
                }
                let response = server.handle(line.trim_end()).unwrap_or_else(|err| {
                    serde_json::to_string(&ResponseEnvelope {
                        version: PROTOCOL_VERSION,
                        request_id: String::new(),
                        ok: false,
                        result: None,
                        error: Some(err.code().to_owned()),
                    })
                    .unwrap_or_else(|_| "{}".to_owned())
                });
                let _ = reader.write_all(format!("{response}\n").as_bytes()).await;
                let _ = reader.flush().await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    fn server() -> LocalProtocolServer {
        LocalProtocolServer::new("local-token", 4096).expect("server")
    }

    fn request(method: &str, token: &str, version: u32) -> String {
        serde_json::to_string(&RequestEnvelope {
            version,
            request_id: "req-1".to_owned(),
            method: method.to_owned(),
            params: Value::Null,
            token: token.to_owned(),
        })
        .expect("serialize")
    }

    #[test]
    fn valid_request_returns_versioned_response() {
        let response = server()
            .handle(&request("ping", "local-token", PROTOCOL_VERSION))
            .expect("handle");
        let parsed: ResponseEnvelope = serde_json::from_str(&response).expect("parse");
        assert!(parsed.ok);
        assert_eq!(parsed.request_id, "req-1");
        assert_eq!(parsed.result, Some(Value::String("pong".to_owned())));
    }

    #[test]
    fn unauthorized_and_wrong_version_are_rejected() {
        let unauthorized = server()
            .handle(&request("ping", "wrong-token", PROTOCOL_VERSION))
            .expect_err("token");
        assert_eq!(unauthorized.code(), "protocol.unauthorized");
        let old = server()
            .handle(&request("ping", "local-token", 0))
            .expect_err("version");
        assert_eq!(old.code(), "protocol.version_mismatch");
    }

    #[test]
    fn empty_token_is_rejected() {
        assert!(LocalProtocolServer::new("", 100).is_err());
    }

    #[tokio::test]
    async fn loopback_server_answers_real_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        // The port is released here and rebound inside the spawned task, so
        // nothing guarantees the listener exists when the client connects. The
        // previous version connected once, immediately; on Windows that usually
        // won the race, on Linux it reliably lost and failed with
        // ConnectionRefused. Retrying until a deadline tests connect-after-ready
        // instead of connect-instantly.
        drop(listener);
        let server = Arc::new(server());
        let task = tokio::spawn(async move { server.serve_loopback(&address.to_string()).await });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut stream = loop {
            match tokio::net::TcpStream::connect(address).await {
                Ok(stream) => break stream,
                Err(err) if std::time::Instant::now() >= deadline => {
                    task.abort();
                    panic!("loopback server did not accept a connection within 5s: {err}");
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(25)).await,
            }
        };

        stream
            .write_all(format!("{}\n", request("ping", "local-token", PROTOCOL_VERSION)).as_bytes())
            .await
            .expect("write");
        let mut buffer = vec![0u8; 4096];
        let read = stream.read(&mut buffer).await.expect("read");
        let response: ResponseEnvelope = serde_json::from_slice(&buffer[..read]).expect("parse");
        assert!(response.ok);
        task.abort();
    }
}
