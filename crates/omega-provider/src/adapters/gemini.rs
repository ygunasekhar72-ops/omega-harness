//! Google Gemini-compatible adapter using `generateContent`.
//! Capabilities are explicit; no inference is made from model names.

use crate::{
    credentials::{CredentialRef, SecretStore},
    model::{
        CanonicalRequest, CanonicalResponse, CompletionReason, ContentPart, Message, Role,
        ToolCall, Usage,
    },
    retry::RetryPolicy,
    transport::HttpTransport,
};
use async_trait::async_trait;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

/// Adapter for Gemini `generateContent` endpoints.
pub struct GeminiAdapter {
    transport: HttpTransport,
    credentials: Arc<dyn SecretStore>,
    base_url: String,
    credential: CredentialRef,
    retry: RetryPolicy,
}

impl GeminiAdapter {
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

    fn contents(&self, messages: &[Message]) -> Vec<Value> {
        messages
            .iter()
            .map(|message| {
                let parts: Vec<Value> = message
                    .parts
                    .iter()
                    .map(|part| match part {
                        ContentPart::Text { text } => json!({"text": text}),
                        ContentPart::Image { url, detail } => json!({
                            "file_data": {"file_uri": url, "mime_type": detail}
                        }),
                        ContentPart::File { name, data_ref } => json!({
                            "file_data": {"file_uri": data_ref, "mime_type": name}
                        }),
                    })
                    .collect();
                json!({
                    "role": if message.role == Role::Assistant { "model" } else { "user" },
                    "parts": parts,
                })
            })
            .collect()
    }

    fn url(&self, request: &CanonicalRequest) -> String {
        let model_name = request
            .model_name
            .clone()
            .unwrap_or_else(|| request.model.to_string());
        format!(
            "{}/v1beta/models/{}:generateContent",
            self.base_url, model_name
        )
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
            ("x-goog-api-key".to_owned(), secret),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        let mut body = json!({"contents": self.contents(&request.messages)});
        if let Some(max) = request.max_output_tokens {
            body["generationConfig"] = json!({"maxOutputTokens": max});
        }
        if !request.tools.is_empty() {
            body["tools"] = json!([{
                "functionDeclarations": request.tools.iter().map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description.clone().unwrap_or_default(),
                    "parameters": tool.input_schema,
                })).collect::<Vec<_>>()
            }]);
        }
        let response = self
            .transport
            .post(&self.url(request), &headers, &body, &self.retry, cancel)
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
impl crate::ProviderAdapter for GeminiAdapter {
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
            "Gemini streaming is not implemented; do not declare the streaming capability",
        ))
    }
}

fn normalize(value: &Value, request: &CanonicalRequest) -> Result<CanonicalResponse> {
    let candidate = value
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| provider_error("missing_candidate"))?;
    let parts = candidate
        .get("content")
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
        .ok_or_else(|| provider_error("missing_parts"))?;
    let mut text = Vec::new();
    let mut tool_calls = Vec::new();
    for part in parts {
        if let Some(value) = part.get("text").and_then(Value::as_str) {
            text.push(value.to_owned());
        }
        if let Some(call) = part.get("functionCall") {
            let name = call
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| provider_error("missing_function_name"))?;
            tool_calls.push(ToolCall {
                id: format!("gemini-{}", tool_calls.len()),
                name: name.to_owned(),
                arguments: call.get("args").cloned().unwrap_or_else(|| json!({})),
            });
        }
    }
    let usage = value.get("usageMetadata").map(|metadata| Usage {
        input_tokens: metadata
            .get("promptTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: metadata
            .get("candidatesTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        total_tokens: metadata.get("totalTokenCount").and_then(Value::as_u64),
    });
    let finish_reason = match candidate.get("finishReason").and_then(Value::as_str) {
        Some("MAX_TOKENS") => CompletionReason::Length,
        Some("SAFETY") => CompletionReason::ContentFilter,
        _ if !tool_calls.is_empty() => CompletionReason::ToolCalls,
        _ => CompletionReason::Stop,
    };
    Ok(CanonicalResponse {
        id: value
            .get("responseId")
            .and_then(Value::as_str)
            .unwrap_or("gemini")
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
    fn normalizes_gemini_candidate() {
        let request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        let value = json!({
            "responseId": "g-1",
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "answer"},
                    {"functionCall": {"name": "file.read", "args": {"path": "a.txt"}}}
                ]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 8, "candidatesTokenCount": 3}
        });
        let response = normalize(&value, &request).expect("normalize");
        assert_eq!(response.text.as_deref(), Some("answer"));
        assert_eq!(response.tool_calls[0].name, "file.read");
        assert_eq!(response.finish_reason, CompletionReason::ToolCalls);
        assert_eq!(response.usage.expect("usage").input_tokens, 8);
    }
}
