//! Deterministic model fixture for development and evaluation only.
//!
//! This is gated behind the `dev-fixtures` feature. It is not a production
//! model source and must never be described as a live provider integration.

use crate::model_client::ModelClient;
use async_trait::async_trait;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use omega_provider::model::{CanonicalRequest, CanonicalResponse};
use std::{collections::VecDeque, sync::Mutex};

/// Replays a JSON array of canonical responses in order.
pub struct FixtureModel {
    responses: Mutex<VecDeque<CanonicalResponse>>,
}

impl FixtureModel {
    /// Creates a model from in-memory responses.
    pub fn from_responses(responses: Vec<CanonicalResponse>) -> Self {
        Self {
            responses: Mutex::new(VecDeque::from(responses)),
        }
    }

    /// Loads responses from a JSON file.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let responses: Vec<CanonicalResponse> = serde_json::from_str(&raw)?;
        if responses.is_empty() {
            return Err(OmegaError::new(
                "fixture.empty",
                ErrorCategory::Validation,
                Retryability::Never,
                "model fixture contains no responses",
            ));
        }
        Ok(Self::from_responses(responses))
    }

    /// Returns the number of unconsumed responses.
    pub fn remaining(&self) -> usize {
        self.responses
            .lock()
            .map(|responses| responses.len())
            .unwrap_or(0)
    }
}

#[async_trait]
impl ModelClient for FixtureModel {
    async fn complete(&self, _request: &CanonicalRequest) -> Result<CanonicalResponse> {
        self.responses
            .lock()
            .map_err(|_| {
                OmegaError::new(
                    "fixture.poisoned",
                    ErrorCategory::Internal,
                    Retryability::Never,
                    "fixture state was poisoned",
                )
            })?
            .pop_front()
            .ok_or_else(|| {
                OmegaError::new(
                    "fixture.exhausted",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "model fixture has no remaining responses",
                )
            })
    }

    fn supports_tools(&self) -> bool {
        true
    }
}
