//! OpenAI Responses API adapter. Normalizes the `output` array into canonical
//! text and tool calls. Streaming is not implemented and fails closed.

use crate::{
    credentials::{CredentialRef, SecretStore},
    model::{CanonicalRequest, CanonicalResponse, CompletionReason, ToolCall, Usage},
    retry::RetryPolicy,
    transport::HttpTransport,
};
use async_trait::async_trait;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

/// Adapter for OpenAI-compatible Responses endpoints (`/responses`).
pub struct ResponsesAdapter {
    transport: HttpTransport,
    credentials: Arc<dyn SecretStore>,
    base_url: String,
    credential: CredentialRef,
    retry: RetryPolicy,
}

impl ResponsesAdapter {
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

    fn body(&self, request: &CanonicalRequest) -> Value {
        let model_name = request
            .model_name
            .clone()
            .unwrap_or_else(|| request.model.to_string());
        let input: Vec<Value> = request
            .messages
            .iter()
            .map(|message| {
                json!({
                    "role": match message.role {
                        crate::model::Role::System | crate::model::Role::Developer => "developer",
                        crate::model::Role::User => "user",
                        crate::model::Role::Assistant => "assistant",
                        crate::model::Role::Tool => "user",
                    },
                    "content": message.text_content(),
                })
            })
            .collect();
        let mut body = json!({"model": model_name, "input": input});
        if !request.tools.is_empty() {
            body["tools"] = json!(
                request
                    .tools
                    .iter()
                    .map(|tool| json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description.clone().unwrap_or_default(),
                        "parameters": tool.input_schema,
                    }))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(max) = request.max_output_tokens {
            body["max_output_tokens"] = json!(max);
        }
        body
    }

    /// Non-streaming completion.
    pub async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        request.validate().map_err(|_| invalid_request())?;
        let secret = self.credentials.get(&self.credential)?;
        let headers = vec![
            ("authorization".to_owned(), format!("Bearer {secret}")),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        let mut body = self.body(request);
        body["stream"] = json!(false);
        let url = format!("{}/responses", self.base_url);
        let response = self
            .transport
            .post(&url, &headers, &body, &self.retry, cancel)
            .await?;
        if response.status().as_u16() >= 400 {
            return Err(provider_error("http_error"));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| provider_error("invalid_json"))?;
        normalize(&value, request)
    }
}

#[async_trait]
impl crate::ProviderAdapter for ResponsesAdapter {
    async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        self.complete(request, cancel).await
    }

    async fn stream(
        &self,
        _request: &CanonicalRequest,
        _cancel: &mut watch::Receiver<bool>,
    ) -> Result<crate::EventStream> {
        Err(OmegaError::new(
            "provider.stream_unsupported",
            ErrorCategory::Unsupported,
            Retryability::Never,
            "Responses streaming is not implemented; do not declare the streaming capability",
        ))
    }
}

fn normalize(value: &Value, request: &CanonicalRequest) -> Result<CanonicalResponse> {
    let output = value
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| provider_error("missing_output"))?;
    let mut text = Vec::new();
    let mut tool_calls = Vec::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                if let Some(parts) = item.get("content").and_then(Value::as_array) {
                    for part in parts {
                        if let Some(value) = part.get("text").and_then(Value::as_str) {
                            text.push(value.to_owned());
                        }
                    }
                }
            }
            Some("function_call") => {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| provider_error("missing_function_name"))?;
                let id = item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .unwrap_or("responses-call")
                    .to_owned();
                let arguments: Value = item
                    .get("arguments")
                    .and_then(Value::as_str)
                    .and_then(|raw| serde_json::from_str(raw).ok())
                    .unwrap_or_else(|| json!({}));
                tool_calls.push(ToolCall {
                    id,
                    name: name.to_owned(),
                    arguments,
                });
            }
            _ => {}
        }
    }
    let usage = value.get("usage").map(|usage| Usage {
        input_tokens: usage
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: usage
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        total_tokens: usage.get("total_tokens").and_then(Value::as_u64),
    });
    let finish_reason = if tool_calls.is_empty() {
        CompletionReason::Stop
    } else {
        CompletionReason::ToolCalls
    };
    Ok(CanonicalResponse {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("responses")
            .to_owned(),
        model: request.model,
        text: if text.is_empty() {
            None
        } else {
            Some(text.join(""))
        },
        tool_calls,
        finish_reason,
        usage,
    })
}

fn invalid_request() -> OmegaError {
    OmegaError::new(
        "provider.invalid_request",
        ErrorCategory::Validation,
        Retryability::Never,
        "canonical request is invalid",
    )
}

fn provider_error(detail: &'static str) -> OmegaError {
    OmegaError::new(
        "provider.invalid_response",
        ErrorCategory::Provider,
        Retryability::Never,
        "provider response could not be normalized",
    )
    .with_context("detail", SafeValue::Code(detail.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_responses_output() {
        let request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        let value = json!({
            "id": "resp_1",
            "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "answer"}]},
                {"type": "function_call", "call_id": "c1", "name": "file.read", "arguments": "{\"path\":\"a.txt\"}"}
            ],
            "usage": {"input_tokens": 5, "output_tokens": 2}
        });
        let response = normalize(&value, &request).expect("normalize");
        assert_eq!(response.text.as_deref(), Some("answer"));
        assert_eq!(response.tool_calls[0].name, "file.read");
        assert_eq!(response.finish_reason, CompletionReason::ToolCalls);
        assert_eq!(response.usage.expect("usage").input_tokens, 5);
    }
}
