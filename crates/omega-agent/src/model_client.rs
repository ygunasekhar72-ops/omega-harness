//! Model client boundary. The runtime depends on this, not on a provider SDK.

use async_trait::async_trait;
use omega_error::Result;
use omega_provider::{
    ProviderGateway,
    model::{CanonicalRequest, CanonicalResponse},
};
use omega_types::{ModelId, ProviderId};
use tokio::sync::watch;

/// Minimal interface the agent runtime requires from a model source.
#[async_trait]
pub trait ModelClient: Send + Sync {
    /// Requests one completion. Implementations must enforce their own budgets.
    async fn complete(&self, request: &CanonicalRequest) -> Result<CanonicalResponse>;

    /// Whether this client may be offered tool schemas.
    ///
    /// Defaults to false: a model without declared tool-calling capability
    /// must not be sent a request containing tools, because gateways reject it.
    fn supports_tools(&self) -> bool {
        false
    }
}

/// Model client backed by the provider gateway.
pub struct ProviderModelClient {
    gateway: ProviderGateway,
    preferred: Option<ProviderId>,
    /// Provider-facing model name. Typed `ModelId`s are for provenance only.
    model_name: Option<String>,
    tool_calling: bool,
}

impl ProviderModelClient {
    /// Creates a client over a configured gateway without a wire model name.
    pub fn new(gateway: ProviderGateway, preferred: Option<ProviderId>) -> Self {
        Self {
            gateway,
            preferred,
            model_name: None,
            tool_calling: false,
        }
    }

    /// Creates a client that sends an explicit provider-facing model name.
    ///
    /// `tool_calling` must reflect an explicit capability declaration; it is
    /// never inferred from the model name.
    pub fn with_model_name(
        gateway: ProviderGateway,
        preferred: Option<ProviderId>,
        model_name: impl Into<String>,
        tool_calling: bool,
    ) -> Self {
        Self {
            gateway,
            preferred,
            model_name: Some(model_name.into()),
            tool_calling,
        }
    }
}

#[async_trait]
impl ModelClient for ProviderModelClient {
    async fn complete(&self, request: &CanonicalRequest) -> Result<CanonicalResponse> {
        let mut request = request.clone();
        if request.model_name.is_none() {
            request.model_name = self.model_name.clone();
        }
        let (_tx, mut cancel) = watch::channel(false);
        self.gateway
            .complete(self.preferred, &request, &mut cancel)
            .await
    }

    fn supports_tools(&self) -> bool {
        self.tool_calling
    }
}

/// Convenience constructor for a model identifier in scripted tests.
pub fn fixed_model() -> ModelId {
    ModelId::new()
}
