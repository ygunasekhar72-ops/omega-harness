//! Validated local configuration. Configuration contains no credentials.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// Maximum supported self-improvement level (directive section 39).
pub const MAX_IMPROVEMENT_LEVEL: u8 = 3;

/// A configured provider endpoint. Credentials are never stored here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    /// Stable, user-chosen provider identifier.
    pub id: String,
    /// Base URL of the provider API.
    pub base_url: String,
    /// Model identifier to request.
    pub model: String,
}

/// Validated OMEGA configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmegaConfig {
    /// Directory for local state and artifacts.
    pub data_dir: std::path::PathBuf,
    /// Maximum tokens allocated to assembled context.
    pub max_context_tokens: u32,
    /// Maximum number of concurrently supervised tasks.
    pub max_concurrent_tasks: u32,
    /// Maximum bytes of raw tool output retained per artifact.
    pub max_output_bytes: u64,
    /// Retention period for audit records, in days.
    pub audit_retention_days: u32,
    /// Self-improvement permission level (0-3).
    pub self_improvement_level: u8,
    /// Configured providers. No credentials are present.
    pub providers: Vec<ProviderConfig>,
}

impl Default for OmegaConfig {
    fn default() -> Self {
        Self {
            data_dir: std::path::PathBuf::from(".omega"),
            max_context_tokens: 32_000,
            max_concurrent_tasks: 4,
            max_output_bytes: 1_048_576,
            audit_retention_days: 90,
            self_improvement_level: 0,
            providers: Vec::new(),
        }
    }
}

impl OmegaConfig {
    /// Loads and validates a JSON configuration file.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)?;
        let config: Self = serde_json::from_str(&raw)?;
        config.validate()?;
        Ok(config)
    }

    /// Serializes this configuration to JSON.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Validates structural and policy constraints.
    pub fn validate(&self) -> Result<()> {
        if self.max_context_tokens == 0 {
            return Err(Self::invalid(
                "max_context_tokens",
                "must be greater than zero",
            ));
        }
        if self.max_concurrent_tasks == 0 {
            return Err(Self::invalid(
                "max_concurrent_tasks",
                "must be greater than zero",
            ));
        }
        if self.max_output_bytes == 0 {
            return Err(Self::invalid(
                "max_output_bytes",
                "must be greater than zero",
            ));
        }
        if self.self_improvement_level > MAX_IMPROVEMENT_LEVEL {
            return Err(Self::invalid(
                "self_improvement_level",
                "must be between 0 and 3",
            ));
        }

        let mut seen = std::collections::BTreeSet::new();
        for provider in &self.providers {
            if provider.id.trim().is_empty() {
                return Err(Self::invalid("providers.id", "must not be empty"));
            }
            if !seen.insert(provider.id.as_str()) {
                return Err(Self::invalid("providers.id", "must be unique"));
            }
            if provider.model.trim().is_empty() {
                return Err(Self::invalid("providers.model", "must not be empty"));
            }
            if !provider.base_url.starts_with("https://")
                && !provider.base_url.starts_with("http://")
            {
                return Err(Self::invalid(
                    "providers.base_url",
                    "must be an http(s) URL",
                ));
            }
            // A userinfo component in a URL can carry embedded credentials.
            if provider.base_url.contains('@') {
                return Err(Self::invalid(
                    "providers.base_url",
                    "must not contain embedded credentials",
                ));
            }
        }
        Ok(())
    }

    fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
        OmegaError::new(
            "config.invalid",
            ErrorCategory::Validation,
            Retryability::AfterUserAction,
            "configuration is invalid",
        )
        .with_context("field", SafeValue::Text(field.to_owned()))
        .with_context("reason", SafeValue::Text(reason.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_round_trips() {
        let config = OmegaConfig::default();
        config.validate().expect("defaults must be valid");
        let json = config.to_json().expect("serialize");
        let back: OmegaConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(config, back);
    }

    #[test]
    fn rejects_invalid_improvement_level() {
        let config = OmegaConfig {
            self_improvement_level: 4,
            ..Default::default()
        };
        let err = config.validate().expect_err("level 4 must be rejected");
        assert_eq!(err.code(), "config.invalid");
    }

    #[test]
    fn rejects_duplicate_provider_ids() {
        let provider = ProviderConfig {
            id: "p1".to_owned(),
            base_url: "https://example.invalid/v1".to_owned(),
            model: "m1".to_owned(),
        };
        let config = OmegaConfig {
            providers: vec![provider.clone(), provider],
            ..Default::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_credentials_embedded_in_url() {
        let config = OmegaConfig {
            providers: vec![ProviderConfig {
                id: "p1".to_owned(),
                base_url: "https://user:secret@example.invalid/v1".to_owned(),
                model: "m1".to_owned(),
            }],
            ..Default::default()
        };
        let err = config
            .validate()
            .expect_err("embedded credential must be rejected");
        let encoded = serde_json::to_string(&err).expect("serialize error");
        assert!(!encoded.contains("secret"));
    }
}
