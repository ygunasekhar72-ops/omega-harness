//! OpenAI-compatible Chat Completions adapter.
//!
//! Verified against the documented `/chat/completions` contract. Tool
//! arguments from the model are treated as untrusted: malformed JSON is
//! preserved as a string for the caller to validate, never executed.

use crate::{
    EventStream,
    credentials::{CredentialRef, SecretStore},
    model::{
        CanonicalRequest, CanonicalResponse, CompletionReason, ContentPart, Message,
        ProviderErrorPayload, Role, StreamEvent, ToolCall, Usage,
    },
    retry::RetryPolicy,
    sse::SseDecoder,
    transport::HttpTransport,
};
use futures_util::StreamExt;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

/// Adapter for OpenAI-compatible Chat Completions endpoints.
pub struct OpenAiCompatibleAdapter {
    transport: HttpTransport,
    credentials: Arc<dyn SecretStore>,
    base_url: String,
    credential: CredentialRef,
    retry: RetryPolicy,
}

impl OpenAiCompatibleAdapter {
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
        format!("{}/chat/completions", self.base_url)
    }

    fn body(&self, request: &CanonicalRequest) -> Value {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|message| match message.role {
                Role::System | Role::Developer => json!({
                    "role": if message.role == Role::Developer { "developer" } else { "system" },
                    "content": message.text_content(),
                }),
                Role::User => json!({
                    "role": "user",
                    "content": content_parts(message),
                }),
                Role::Assistant => {
                    let mut value = json!({"role": "assistant", "content": message.text_content()});
                    if let Some(id) = &message.tool_call_id {
                        value["tool_call_id"] = json!(id);
                    }
                    value
                }
                Role::Tool => json!({
                    "role": "tool",
                    "tool_call_id": message.tool_call_id.clone().unwrap_or_default(),
                    "content": message.text_content(),
                }),
            })
            .collect();
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description.clone().unwrap_or_default(),
                        "parameters": tool.input_schema,
                    }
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
            "stream": request.stream,
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        if let Some(max) = request.max_output_tokens {
            body["max_completion_tokens"] = json!(max);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(schema) = &request.structured_output {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {"name": "omega_structured_output", "schema": schema, "strict": true},
            });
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
            ("authorization".to_owned(), format!("Bearer {secret}")),
            ("content-type".to_owned(), "application/json".to_owned()),
        ];
        let mut request_body = self.body(request);
        request_body["stream"] = json!(false);
        let response = self
            .transport
            .post(&self.url(), &headers, &request_body, &self.retry, cancel)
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

    /// Streaming completion. Events are delivered over a bounded channel.
    pub async fn stream(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream> {
        request.validate().map_err(invalid)?;
        let secret = self.credentials.get(&self.credential)?;
        let headers = vec![
            ("authorization".to_owned(), format!("Bearer {secret}")),
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "text/event-stream".to_owned()),
        ];
        let mut request_body = self.body(request);
        request_body["stream"] = json!(true);
        request_body["stream_options"] = json!({"include_usage": true});
        let response = self
            .transport
            .post(&self.url(), &headers, &request_body, &self.retry, cancel)
            .await?;
        let status = response.status().as_u16();
        if status >= 400 {
            let value: Value = response.json().await.unwrap_or_else(|_| json!({}));
            return Err(to_error(status, &value));
        }

        let mut bytes = response.bytes_stream();
        let mut cancellation = cancel.clone();
        let (tx, rx) = mpsc::channel::<Result<StreamEvent>>(64);
        tokio::spawn(async move {
            let mut decoder = SseDecoder::new();
            let mut reason = CompletionReason::Unknown;
            loop {
                let chunk = tokio::select! {
                    _ = cancellation.changed() => {
                        let _ = tx.send(Err(provider_error("cancelled"))).await;
                        return;
                    }
                    next = bytes.next() => next,
                };
                let Some(chunk) = chunk else { break };
                let Ok(chunk) = chunk else {
                    let _ = tx.send(Err(provider_error("stream_failed"))).await;
                    return;
                };
                for data in decoder.push(&chunk) {
                    if data == "[DONE]" {
                        let _ = tx.send(Ok(StreamEvent::Done { reason })).await;
                        return;
                    }
                    match parse_chunk(&data, &mut reason) {
                        Ok(Some(event)) => {
                            if tx.send(Ok(event)).await.is_err() {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            let _ = tx.send(Err(err)).await;
                            return;
                        }
                    }
                }
            }
            for data in decoder.finish() {
                if data == "[DONE]" {
                    continue;
                }
                if let Ok(Some(event)) = parse_chunk(&data, &mut reason)
                    && tx.send(Ok(event)).await.is_err()
                {
                    return;
                }
            }
            let _ = tx.send(Ok(StreamEvent::Done { reason })).await;
        });

        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        Ok(Box::pin(stream))
    }
}

fn content_parts(message: &Message) -> Value {
    let mut parts = Vec::new();
    for part in &message.parts {
        match part {
            ContentPart::Text { text } => parts.push(json!({"type": "text", "text": text})),
            ContentPart::Image { url, detail } => parts.push(json!({
                "type": "image_url",
                "image_url": {"url": url, "detail": detail.clone().unwrap_or_else(|| "auto".to_owned())}
            })),
            ContentPart::File { name, data_ref } => parts.push(json!({
                "type": "file",
                "file": {"filename": name, "file_id": data_ref}
            })),
        }
    }
    if parts.len() == 1 && parts[0]["type"] == "text" {
        parts[0]["text"].clone()
    } else {
        Value::Array(parts)
    }
}

fn parse_response(value: &Value, request: &CanonicalRequest) -> Result<CanonicalResponse> {
    let choice = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| provider_error("missing_choice"))?;
    let message = choice
        .get("message")
        .ok_or_else(|| provider_error("missing_message"))?;
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| calls.iter().filter_map(parse_tool_call).collect())
        .unwrap_or_default();
    let finish_reason = choice
        .get("finish_reason")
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
        text,
        tool_calls,
        finish_reason,
        usage: parse_usage(value.get("usage")),
    })
}

fn parse_tool_call(value: &Value) -> Option<ToolCall> {
    let function = value.get("function")?;
    let name = function.get("name")?.as_str()?.to_owned();
    let id = value.get("id")?.as_str()?.to_owned();
    let raw = function
        .get("arguments")
        .and_then(Value::as_str)
        .unwrap_or("");
    let arguments = serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()));
    Some(ToolCall {
        id,
        name,
        arguments,
    })
}

fn parse_reason(reason: &str) -> CompletionReason {
    match reason {
        "stop" => CompletionReason::Stop,
        "length" => CompletionReason::Length,
        "tool_calls" | "function_call" => CompletionReason::ToolCalls,
        "content_filter" => CompletionReason::ContentFilter,
        _ => CompletionReason::Unknown,
    }
}

fn parse_usage(value: Option<&Value>) -> Option<Usage> {
    let value = value?;
    Some(Usage {
        input_tokens: value
            .get("prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output_tokens: value
            .get("completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        total_tokens: value.get("total_tokens").and_then(Value::as_u64),
    })
}

fn parse_chunk(data: &str, reason: &mut CompletionReason) -> Result<Option<StreamEvent>> {
    let value: Value = serde_json::from_str(data).map_err(|_| provider_error("invalid_chunk"))?;
    if let Some(finish) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("finish_reason"))
        .and_then(Value::as_str)
    {
        *reason = parse_reason(finish);
    }
    if let Some(usage) = parse_usage(value.get("usage")) {
        return Ok(Some(StreamEvent::Usage(usage)));
    }
    let delta = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("delta"));
    let Some(delta) = delta else { return Ok(None) };
    if let Some(text) = delta.get("content").and_then(Value::as_str)
        && !text.is_empty()
    {
        return Ok(Some(StreamEvent::TextDelta(text.to_owned())));
    }
    if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array)
        && let Some(call) = tool_calls.first()
    {
        let index = call.get("index").and_then(Value::as_u64).unwrap_or(0);
        let function = call.get("function").unwrap_or(&Value::Null);
        return Ok(Some(StreamEvent::ToolCallDelta {
            index: u32::try_from(index).unwrap_or(u32::MAX),
            id: call.get("id").and_then(Value::as_str).map(str::to_owned),
            name: function
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned),
            arguments_delta: function
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        }));
    }
    Ok(None)
}

fn to_error(status: u16, value: &Value) -> OmegaError {
    let payload = ProviderErrorPayload {
        status: Some(status),
        code: value
            .get("error")
            .and_then(|error| error.get("type"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        message: value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("provider returned an error")
            .to_owned(),
        retryable: status == 429 || status >= 500,
    };
    OmegaError::new(
        "provider.http_error",
        ErrorCategory::Provider,
        if payload.retryable {
            Retryability::Transient
        } else {
            Retryability::Never
        },
        "provider returned an error response",
    )
    .with_context("status", SafeValue::Count(status.into()))
    .with_context(
        "provider_code",
        SafeValue::Code(payload.code.unwrap_or_default()),
    )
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
    fn builds_chat_completions_body() {
        let adapter = OpenAiCompatibleAdapter::new(
            "https://example.invalid/v1/",
            CredentialRef::new(omega_types::ProviderId::new(), "KEY"),
            Arc::new(crate::credentials::InMemorySecretStore::default()),
            Duration::from_secs(1),
            RetryPolicy::default(),
        )
        .expect("adapter");
        let mut request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        request.tools.push(crate::model::ToolSpec {
            name: "read".to_owned(),
            description: Some("read a file".to_owned()),
            input_schema: json!({"type": "object"}),
        });
        let body = adapter.body(&request);
        assert_eq!(body["model"], request.model.to_string());
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["tools"][0]["function"]["name"], "read");
    }

    #[test]
    fn provider_model_name_overrides_typed_identifier() {
        let adapter = OpenAiCompatibleAdapter::new(
            "https://example.invalid/v1/",
            CredentialRef::new(omega_types::ProviderId::new(), "KEY"),
            Arc::new(crate::credentials::InMemorySecretStore::default()),
            Duration::from_secs(1),
            RetryPolicy::default(),
        )
        .expect("adapter");
        let mut request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        request.model_name = Some("stepfun-ai/step-5-preview".to_owned());
        let body = adapter.body(&request);
        assert_eq!(body["model"], "stepfun-ai/step-5-preview");
    }

    #[test]
    fn normalizes_response_and_tool_calls() {
        let request = CanonicalRequest::new(omega_types::ModelId::new(), "hello");
        let value = json!({
            "id": "resp-1",
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call-1",
                        "type": "function",
                        "function": {"name": "read", "arguments": "{\"path\":\"src/main.rs\"}"}
                    }]
                }
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });
        let response = parse_response(&value, &request).expect("response");
        assert_eq!(response.id, "resp-1");
        assert_eq!(response.finish_reason, CompletionReason::ToolCalls);
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.tool_calls[0].arguments["path"], "src/main.rs");
        assert_eq!(response.usage.expect("usage").total_tokens, Some(15));
    }

    #[test]
    fn malformed_tool_arguments_are_preserved_not_executed() {
        let value = json!({
            "id": "call-2", "type": "function",
            "function": {"name": "write", "arguments": "not-json"}
        });
        let call = parse_tool_call(&value).expect("call");
        assert_eq!(call.arguments, Value::String("not-json".to_owned()));
    }
}
