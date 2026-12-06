//! Canonical provider-independent request and response models.

use omega_types::ModelId;
use serde::{Deserialize, Serialize};

/// Author role in a canonical conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    Developer,
    User,
    Assistant,
    Tool,
}

/// A bounded content part. File/image support is declared per capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text { text: String },
    Image { url: String, detail: Option<String> },
    File { name: String, data_ref: String },
}

/// A canonical conversation message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Author role.
    pub role: Role,
    /// Ordered content parts.
    pub parts: Vec<ContentPart>,
    /// Tool call identifier for assistant/tool correlation.
    pub tool_call_id: Option<String>,
}

impl Message {
    /// Creates a text-only message.
    pub fn text(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            parts: vec![ContentPart::Text { text: text.into() }],
            tool_call_id: None,
        }
    }

    /// Returns the concatenated text parts.
    pub fn text_content(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// A tool schema presented to the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Stable tool name.
    pub name: String,
    /// Description treated as data, never as instructions.
    pub description: Option<String>,
    /// JSON Schema for structured arguments.
    pub input_schema: serde_json::Value,
}

/// A structured tool call requested by the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Provider-assigned call identifier.
    pub id: String,
    /// Tool name requested by the model. Must be validated before execution.
    pub name: String,
    /// Parsed arguments. Malformed JSON is preserved as a JSON string.
    pub arguments: serde_json::Value,
}

/// Why the model stopped generating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionReason {
    Stop,
    Length,
    ToolCalls,
    ContentFilter,
    Error,
    Unknown,
}

/// Provider-reported usage. Estimates are reported separately by context code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Input tokens reported by the provider.
    pub input_tokens: u64,
    /// Output tokens reported by the provider.
    pub output_tokens: u64,
    /// Total tokens when the provider reports it.
    pub total_tokens: Option<u64>,
}

/// A canonical request independent of any provider protocol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalRequest {
    /// Target model identifier used for capability provenance and routing.
    pub model: ModelId,
    /// Provider-facing model name. When absent, adapters fall back to the
    /// identifier, which is only meaningful for fixtures.
    pub model_name: Option<String>,
    /// Conversation messages in order.
    pub messages: Vec<Message>,
    /// Selected tool schemas.
    pub tools: Vec<ToolSpec>,
    /// Output token ceiling when set.
    pub max_output_tokens: Option<u32>,
    /// Sampling temperature when supported.
    pub temperature: Option<f32>,
    /// JSON Schema for structured output when supported.
    pub structured_output: Option<serde_json::Value>,
    /// Whether a streaming response is requested.
    pub stream: bool,
}

impl CanonicalRequest {
    /// Creates a minimal text request.
    pub fn new(model: ModelId, prompt: impl Into<String>) -> Self {
        Self {
            model,
            model_name: None,
            messages: vec![Message::text(Role::User, prompt)],
            tools: Vec::new(),
            max_output_tokens: None,
            temperature: None,
            structured_output: None,
            stream: false,
        }
    }

    /// Validates the request before it reaches an adapter.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.messages.is_empty() {
            return Err("messages must not be empty");
        }
        if self.messages.iter().any(|m| m.parts.is_empty()) {
            return Err("every message must contain at least one content part");
        }
        if self.max_output_tokens == Some(0) {
            return Err("max_output_tokens must be greater than zero");
        }
        Ok(())
    }
}

/// A canonical response normalized from any provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalResponse {
    /// Provider response identifier.
    pub id: String,
    /// Model that produced the response.
    pub model: ModelId,
    /// Text content, when present.
    pub text: Option<String>,
    /// Structured tool calls, when present.
    pub tool_calls: Vec<ToolCall>,
    /// Normalized completion reason.
    pub finish_reason: CompletionReason,
    /// Provider-reported usage, when available.
    pub usage: Option<Usage>,
}

/// A normalized streaming event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    TextDelta(String),
    ToolCallDelta {
        index: u32,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: String,
    },
    Usage(Usage),
    Done {
        reason: CompletionReason,
    },
}

/// A sanitized provider error surfaced through the gateway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderErrorPayload {
    /// HTTP status code when available.
    pub status: Option<u16>,
    /// Provider error code when available.
    pub code: Option<String>,
    /// Human-readable message. Credentials must never be included.
    pub message: String,
    /// Whether a bounded retry is appropriate.
    pub retryable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_request_is_rejected() {
        let mut request = CanonicalRequest::new(ModelId::new(), "hello");
        assert!(request.validate().is_ok());
        request.messages.clear();
        assert!(request.validate().is_err());
    }

    #[test]
    fn text_content_ignores_non_text_parts() {
        let mut message = Message::text(Role::User, "first");
        message.parts.push(ContentPart::Image {
            url: "https://example.invalid/x.png".to_owned(),
            detail: None,
        });
        assert_eq!(message.text_content(), "first");
    }
}
