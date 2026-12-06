//! Anthropic Messages adapter (non-streaming).
//!
//! Verified against the documented `POST /v1/messages` contract: top-level
//! `system`, alternating user/assistant messages, `tool_use`/`tool_result`
//! content blocks, `max_tokens`, and `x-api-key` / `anthropic-version` headers.

use crate::{
    EventStream,
    credentials::{CredentialRef, SecretStore},
    model::{
        CanonicalRequest, CanonicalResponse, CompletionReason, ContentPart, Message, Role,
        ToolCall, Usage,
    },
    retry::RetryPolicy,
    transport::HttpTransport,
};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Adapter for Anthropic's Messages API.
pub struct AnthropicAdapter {
    transport: HttpTransport,
    credentials: Arc<dyn SecretStore>,
    base_url: String,
    credential: CredentialRef,
    retry: RetryPolicy,
}

impl AnthropicAdapter {
    /// Creates an adapter for a configurable endpoint.
    pub fn new(
        base_url: impl Into<String>,
        credential: CredentialRef,
        credentials: Arc<dyn SecretStore>,
        timeout: Duration,
        retry: RetryPolicy,
    ) -> Result<Self> {
        Ok(Self {
            transport: HttpTransport::new(timeout)?,
            credentials,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            credential,
            retry,
        })
    }

    fn url(&self) -> String {
        format!("{}/messages", self.base_url)
    }

    fn body(&self, request: &CanonicalRequest) -> Value {
        let system = request
            .messages
            .iter()
            .filter(|message| matches!(message.role, Role::System | Role::Developer))
            .flat_map(|message| message.parts.iter())
            .filter_map(|part| match part {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        let mut messages = Vec::new();
        for message in &request.messages {
            match message.role {
                Role::System | Role::Developer => continue,
                Role::User => messages.push(json!({
                    "role": "user",
                    "content": content_blocks(message),
                })),
                Role::Assistant => messages.push(json!({
                    "role": "assistant",
                    "content": content_blocks(message),
                })),
                Role::Tool => messages.push(json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                        "content": message.text_content(),
                    }]
                })),
            }
        }

        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description.clone().unwrap_or_default(),
                    "input_schema": tool.input_schema,
                })
            })
            .collect();

        let model_name = request
            .model_name
            .clone()
            .unwrap_or_else(|| request.model.to_string());
        let mut body = json!({
            "model": model_name,
            "messages": messages,
            "max_tokens": request.max_output_tokens.unwrap_or(4_096),
        });
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(schema) = &request.structured_output {
            body["output_config"] = json!({"format": {"type": "json_schema", "schema": schema}});
        }
        body
    }

    /// Non-streaming completion.
    pub async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        request.validate().map_err(invalid)?;
        let secret = self.credentials.get(&self.credential)?;
        let headers = vec![
            ("x-api-key".to_owned(), secret),
            ("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned()),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        let response = self
            .transport
            .post(
                &self.url(),
                &headers,
                &self.body(request),
                &self.retry,
                cancel,
            )
            .await?;
        let status = response.status().as_u16();
        let value: Value = response
            .json()
            .await
            .map_err(|_| provider_error("invalid_json"))?;
        if status >= 400 {
            return Err(to_error(status, &value));
        }
        parse_response(&value, request)
    }

    /// Streaming is not implemented for this adapter in Phase 03.
    /// Returning a typed error is preferred over a fake event stream.
    pub async fn stream(
        &self,
        _request: &CanonicalRequest,
        _cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream> {
        Err(OmegaError::new(
            "provider.stream_unsupported",
            ErrorCategory::Unsupported,
            Retryability::AfterUserAction,
            "Anthropic streaming is not implemented in this build",
        ))
    }
}

fn content_blocks(message: &Message) -> Vec<Value> {
    let mut blocks = Vec::new();
    for part in &message.parts {
        match part {
            ContentPart::Text { text } => blocks.push(json!({"type": "text", "text": text})),
            ContentPart::Image { url, .. } => blocks.push(json!({
                "type": "image",
                "source": {"type": "url", "url": url}
            })),
            ContentPart::File { name, data_ref } => blocks.push(json!({
                "type": "document",
                "title": name,
                "source": {"type": "text", "data": data_ref, "media_type": "text/plain"}
            })),
        }
    }
    blocks
}

fn parse_response(value: &Value, request: &CanonicalRequest) -> Result<CanonicalResponse> {
    let content = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| provider_error("missing_content"))?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(fragment) = block.get("text").and_then(Value::as_str) {
                    text.push_str(fragment);
                }
            }
            Some("tool_use") => {
                if let Some(call) = parse_tool_use(block) {
                    tool_calls.push(call);
                }
            }
            _ => {}
        }
    }
    let finish_reason = value
        .get("stop_reason")
        .and_then(Value::as_str)
        .map(parse_reason)
        .unwrap_or(CompletionReason::Unknown);
    Ok(CanonicalResponse {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        model: request.model,
        text: if text.is_empty() { None } else { Some(text) },
        tool_calls,
        finish_reason,
        usage: parse_usage(value.get("usage")),
    })
}

fn parse_tool_use(value: &Value) -> Option<ToolCall> {
    Some(ToolCall {
        id: value.get("id")?.as_str()?.to_owned(),
        name: value.get("name")?.as_str()?.to_owned(),
        arguments: value.get("input").cloned().unwrap_or(Value::Null),
    })
}

fn parse_reason(reason: &str) -> CompletionReason {
    match reason {
        "end_turn" | "stop_sequence" => CompletionReason::Stop,
        "max_tokens" => CompletionReason::Length,
        "tool_use" => CompletionReason::ToolCalls,
        _ => CompletionReason::Unknown,
    }
}

fn parse_usage(value: Option<&Value>) -> Option<Usage> {
    let value = value?;
    Some(Usage {
        input_tokens: value
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: value
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        total_tokens: None,
    })
}

fn to_error(status: u16, value: &Value) -> OmegaError {
    let message = value
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("provider returned an error");
    let retryable = status == 429 || status >= 500;
    OmegaError::new(
        "provider.http_error",
        ErrorCategory::Provider,
        if retryable {
            Retryability::Transient
        } else {
            Retryability::Never
        },
        "provider returned an error response",
    )
    .with_context("status", SafeValue::Count(status.into()))
    .with_context("provider_code", SafeValue::Code(message.to_owned()))
}

fn provider_error(code: &'static str) -> OmegaError {
    OmegaError::new(
        "provider.invalid_response",
        ErrorCategory::Provider,
        Retryability::Never,
        "provider response could not be normalized",
    )
    .with_context("detail", SafeValue::Code(code.to_owned()))
}

fn invalid(field: &'static str) -> OmegaError {
    OmegaError::new(
        "provider.request_invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "canonical request is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_anthropic_messages_body() {
        let adapter = AnthropicAdapter::new(
            "https://example.invalid/",
            CredentialRef::new(omega_types::ProviderId::new(), "KEY"),
            Arc::new(crate::credentials::InMemorySecretStore::default()),
            Duration::from_secs(1),
            RetryPolicy::default(),
        )
        .expect("adapter");
        let mut request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        request
            .messages
            .insert(0, Message::text(Role::System, "be precise"));
        let body = adapter.body(&request);
        assert_eq!(body["system"], "be precise");
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["max_tokens"], 4096);
    }

    #[test]
    fn normalizes_text_and_tool_use_blocks() {
        let request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        let value = json!({
            "id": "msg-1",
            "content": [
                {"type": "text", "text": "hello "},
                {"type": "text", "text": "world"},
                {"type": "tool_use", "id": "toolu_1", "name": "read", "input": {"path": "a.rs"}}
            ],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 8, "output_tokens": 4}
        });
        let response = parse_response(&value, &request).expect("response");
        assert_eq!(response.text.as_deref(), Some("hello world"));
        assert_eq!(response.finish_reason, CompletionReason::ToolCalls);
        assert_eq!(response.tool_calls[0].arguments["path"], "a.rs");
        assert_eq!(response.usage.expect("usage").input_tokens, 8);
    }
}
