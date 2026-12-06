//! Model capability metadata with explicit provenance. Never inferred from names.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{ModelId, ProviderId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Evidence source for a capability assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilitySource {
    VendorDocumented,
    UserDeclared,
    Measured,
    Unknown,
}

/// A capability value together with the evidence that supports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityAssertion<T> {
    /// The asserted value.
    pub value: T,
    /// Where the assertion came from.
    pub source: CapabilitySource,
}

impl<T> CapabilityAssertion<T> {
    /// Creates an assertion with provenance.
    pub fn new(value: T, source: CapabilitySource) -> Self {
        Self { value, source }
    }

    /// Returns true when the assertion is backed by evidence.
    pub fn is_evidenced(&self) -> bool {
        self.source != CapabilitySource::Unknown
    }
}

/// Capabilities OMEGA tracks per model. Defaults are conservative and unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCapabilities {
    /// Server-sent event streaming.
    pub streaming: CapabilityAssertion<bool>,
    /// Structured tool calling.
    pub tool_calling: CapabilityAssertion<bool>,
    /// JSON-schema structured output.
    pub structured_output: CapabilityAssertion<bool>,
    /// Image input.
    pub vision: CapabilityAssertion<bool>,
    /// File input.
    pub file_input: CapabilityAssertion<bool>,
    /// Parallel tool requests.
    pub parallel_tool_calls: CapabilityAssertion<bool>,
    /// Reasoning configuration.
    pub reasoning_configuration: CapabilityAssertion<bool>,
    /// Prompt caching.
    pub prompt_caching: CapabilityAssertion<bool>,
    /// Provider-reported usage.
    pub usage_reporting: CapabilityAssertion<bool>,
    /// Context window in tokens.
    pub context_window: CapabilityAssertion<u32>,
    /// Maximum output tokens.
    pub max_output_tokens: CapabilityAssertion<u32>,
}

impl Default for ModelCapabilities {
    fn default() -> Self {
        let unknown_bool = CapabilityAssertion::new(false, CapabilitySource::Unknown);
        Self {
            streaming: unknown_bool,
            tool_calling: unknown_bool,
            structured_output: unknown_bool,
            vision: unknown_bool,
            file_input: unknown_bool,
            parallel_tool_calls: unknown_bool,
            reasoning_configuration: unknown_bool,
            prompt_caching: unknown_bool,
            usage_reporting: unknown_bool,
            context_window: CapabilityAssertion::new(0, CapabilitySource::Unknown),
            max_output_tokens: CapabilityAssertion::new(0, CapabilitySource::Unknown),
        }
    }
}

/// A capability profile bound to one provider and model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityProfile {
    /// Provider identifier.
    pub provider: ProviderId,
    /// Model identifier.
    pub model: ModelId,
    /// Declared capabilities.
    pub capabilities: ModelCapabilities,
}

/// Registry resolving capabilities without guessing from model names.
#[derive(Debug, Default)]
pub struct CapabilityRegistry {
    profiles: HashMap<(String, String), CapabilityProfile>,
}

impl CapabilityRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a profile. Replacement is explicit and versioned
    /// by the caller's configuration.
    pub fn register(&mut self, profile: CapabilityProfile) {
        self.profiles.insert(
            (profile.provider.to_string(), profile.model.to_string()),
            profile,
        );
    }

    /// Resolves a profile, or returns conservative unknowns when none exists.
    pub fn resolve(&self, provider: ProviderId, model: ModelId) -> CapabilityProfile {
        let key = (provider.to_string(), model.to_string());
        self.profiles
            .get(&key)
            .cloned()
            .unwrap_or_else(|| CapabilityProfile {
                provider,
                model,
                capabilities: ModelCapabilities::default(),
            })
    }
}

/// Capability requirement used for explicit routing decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredCapability {
    Streaming,
    ToolCalling,
    StructuredOutput,
    Vision,
    FileInput,
}

/// Errors when a profile does not evidence a required capability.
pub fn require_capability(
    profile: &CapabilityProfile,
    requirement: RequiredCapability,
) -> Result<()> {
    let (assertion, label) = match requirement {
        RequiredCapability::Streaming => (profile.capabilities.streaming, "streaming"),
        RequiredCapability::ToolCalling => (profile.capabilities.tool_calling, "tool_calling"),
        RequiredCapability::StructuredOutput => {
            (profile.capabilities.structured_output, "structured_output")
        }
        RequiredCapability::Vision => (profile.capabilities.vision, "vision"),
        RequiredCapability::FileInput => (profile.capabilities.file_input, "file_input"),
    };
    if assertion.value && assertion.is_evidenced() {
        Ok(())
    } else {
        Err(OmegaError::new(
            "capability.unsupported",
            ErrorCategory::Unsupported,
            Retryability::AfterUserAction,
            "model capability is not declared with evidence",
        )
        .with_context("capability", SafeValue::Text(label.to_owned()))
        .with_context(
            "provenance",
            SafeValue::Code(format!("{:?}", assertion.source)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_capabilities_are_conservative() {
        let caps = ModelCapabilities::default();
        assert!(!caps.streaming.value);
        assert_eq!(caps.streaming.source, CapabilitySource::Unknown);
        assert!(!caps.tool_calling.is_evidenced());
    }

    #[test]
    fn profile_must_be_declared_with_provenance() {
        let provider = ProviderId::new();
        let model = ModelId::new();
        let registry = CapabilityRegistry::new();
        let profile = registry.resolve(provider, model);
        let err = require_capability(&profile, RequiredCapability::ToolCalling)
            .expect_err("unknown capability must not be assumed");
        assert_eq!(err.code(), "capability.unsupported");

        let caps = ModelCapabilities {
            tool_calling: CapabilityAssertion::new(true, CapabilitySource::UserDeclared),
            ..Default::default()
        };
        let declared = CapabilityProfile {
            provider,
            model,
            capabilities: caps,
        };
        assert!(require_capability(&declared, RequiredCapability::ToolCalling).is_ok());
        assert!(require_capability(&declared, RequiredCapability::Streaming).is_err());
    }

    #[test]
    fn registry_round_trips_explicit_profile() {
        let provider = ProviderId::new();
        let model = ModelId::new();
        let caps = ModelCapabilities {
            context_window: CapabilityAssertion::new(128_000, CapabilitySource::VendorDocumented),
            ..Default::default()
        };
        let profile = CapabilityProfile {
            provider,
            model,
            capabilities: caps,
        };
        let mut registry = CapabilityRegistry::new();
        registry.register(profile.clone());
        assert_eq!(registry.resolve(provider, model), profile);
    }
}
