//! Provider-independent gateway for model inference.
//!
//! Core types never reference a provider SDK. Provider-specific behaviour is
//! confined to `adapters`. Routing is explicit: the gateway never silently
//! switches providers, and capabilities are never inferred from model names.

pub mod adapters;
pub mod capabilities;
pub mod credentials;
pub mod model;
pub mod retry;
pub mod sse;
pub mod transport;

use async_trait::async_trait;
use capabilities::{CapabilityProfile, CapabilityRegistry, RequiredCapability, require_capability};
use futures_util::Stream;
use model::{CanonicalRequest, CanonicalResponse, ContentPart, StreamEvent};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::ProviderId;
use std::{collections::HashMap, pin::Pin};
use tokio::sync::watch;

/// Boxed stream of normalized provider events.
pub type EventStream = Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>;

/// Common interface implemented by every provider adapter.
#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    /// Performs a non-streaming completion.
    async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse>;

    /// Performs a streaming completion.
    async fn stream(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream>;
}

#[async_trait]
impl ProviderAdapter for adapters::openai::OpenAiCompatibleAdapter {
    async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        self.complete(request, cancel).await
    }

    async fn stream(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream> {
        self.stream(request, cancel).await
    }
}

#[async_trait]
impl ProviderAdapter for adapters::anthropic::AnthropicAdapter {
    async fn complete(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        self.complete(request, cancel).await
    }

    async fn stream(
        &self,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream> {
        self.stream(request, cancel).await
    }
}

/// An adapter together with the provider id chosen by the user.
pub struct RegisteredAdapter {
    /// User-chosen provider identifier.
    pub provider: ProviderId,
    /// Adapter implementation.
    pub adapter: Box<dyn ProviderAdapter>,
}

/// Routes requests to an explicitly selected provider.
pub struct ProviderGateway {
    adapters: HashMap<ProviderId, Box<dyn ProviderAdapter>>,
    capabilities: CapabilityRegistry,
    default_provider: Option<ProviderId>,
}

impl Default for ProviderGateway {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderGateway {
    /// Creates an empty gateway.
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
            capabilities: CapabilityRegistry::new(),
            default_provider: None,
        }
    }

    /// Registers an adapter under a user-chosen provider id.
    pub fn register(&mut self, registered: RegisteredAdapter) {
        self.adapters
            .insert(registered.provider, registered.adapter);
    }

    /// Registers a declared capability profile.
    pub fn register_capabilities(&mut self, profile: CapabilityProfile) {
        self.capabilities.register(profile);
    }

    /// Sets the provider used when no explicit preference is supplied.
    pub fn set_default(&mut self, provider: ProviderId) {
        self.default_provider = Some(provider);
    }

    /// Resolves a provider without switching silently.
    pub fn route(&self, preferred: Option<ProviderId>) -> Result<ProviderId> {
        let provider = match preferred {
            Some(provider) => provider,
            None => match self.default_provider {
                Some(provider) => provider,
                None if self.adapters.len() == 1 => self
                    .adapters
                    .keys()
                    .copied()
                    .next()
                    .ok_or_else(|| routing_error("no_adapter"))?,
                None => return Err(routing_error("explicit_provider_required")),
            },
        };
        if !self.adapters.contains_key(&provider) {
            return Err(routing_error("provider_not_registered"));
        }
        Ok(provider)
    }

    /// Returns the declared capabilities for a provider/model pair.
    pub fn capabilities(
        &self,
        provider: ProviderId,
        model: omega_types::ModelId,
    ) -> CapabilityProfile {
        self.capabilities.resolve(provider, model)
    }

    /// Performs an authorized completion after capability checks.
    pub async fn complete(
        &self,
        preferred: Option<ProviderId>,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<CanonicalResponse> {
        let provider = self.route(preferred)?;
        self.check_capabilities(provider, request)?;
        self.adapters
            .get(&provider)
            .ok_or_else(|| routing_error("provider_not_registered"))?
            .complete(request, cancel)
            .await
    }

    /// Performs a streaming completion after capability checks.
    pub async fn stream(
        &self,
        preferred: Option<ProviderId>,
        request: &CanonicalRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<EventStream> {
        let provider = self.route(preferred)?;
        self.check_capabilities(provider, request)?;
        self.adapters
            .get(&provider)
            .ok_or_else(|| routing_error("provider_not_registered"))?
            .stream(request, cancel)
            .await
    }

    fn check_capabilities(&self, provider: ProviderId, request: &CanonicalRequest) -> Result<()> {
        let profile = self.capabilities.resolve(provider, request.model);
        if request.stream {
            require_capability(&profile, RequiredCapability::Streaming)?;
        }
        if !request.tools.is_empty() {
            require_capability(&profile, RequiredCapability::ToolCalling)?;
        }
        if request.structured_output.is_some() {
            require_capability(&profile, RequiredCapability::StructuredOutput)?;
        }
        let has_image = request.messages.iter().any(|message| {
            message
                .parts
                .iter()
                .any(|part| matches!(part, ContentPart::Image { .. }))
        });
        if has_image {
            require_capability(&profile, RequiredCapability::Vision)?;
        }
        Ok(())
    }
}

fn routing_error(reason: &'static str) -> OmegaError {
    OmegaError::new(
        "provider.routing_denied",
        ErrorCategory::Policy,
        Retryability::AfterUserAction,
        "provider could not be selected without an explicit choice",
    )
    .with_context("reason", SafeValue::Code(reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_denies_ambiguous_routing() {
        let gateway = ProviderGateway::new();
        assert!(gateway.route(None).is_err());
    }

    #[test]
    fn registered_provider_is_routed_explicitly() {
        let mut gateway = ProviderGateway::new();
        let provider = ProviderId::new();
        gateway.register(RegisteredAdapter {
            provider,
            adapter: Box::new(
                adapters::openai::OpenAiCompatibleAdapter::new(
                    "https://example.invalid/v1",
                    credentials::CredentialRef::new(provider, "KEY"),
                    std::sync::Arc::new(credentials::InMemorySecretStore::default()),
                    std::time::Duration::from_secs(1),
                    retry::RetryPolicy::default(),
                )
                .expect("adapter"),
            ),
        });
        assert_eq!(gateway.route(None).expect("single adapter"), provider);
        assert_eq!(gateway.route(Some(provider)).expect("explicit"), provider);
        assert!(gateway.route(Some(ProviderId::new())).is_err());
    }
}
