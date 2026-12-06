//! Stable, typed error model for OMEGA.
//!
//! Every error carries a machine-readable code, a category, retryability, a
//! human-readable message, optional operation/correlation identifiers, and a
//! *safe* diagnostic context. Raw secrets and arbitrary provider payloads must
//! never be placed in `context`.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, sync::Arc};

/// Broad classification of an error, used for routing and reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    Validation,
    Authorization,
    NotFound,
    Conflict,
    Provider,
    Execution,
    Storage,
    Policy,
    Resource,
    Internal,
    Unsupported,
}

/// Whether, and under what condition, an operation may be retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retryability {
    Never,
    Transient,
    AfterApproval,
    AfterUserAction,
}

/// A diagnostic value that is safe to persist or display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SafeValue {
    Text(String),
    Count(u64),
    Code(String),
    DurationMs(u64),
    PathRef(String),
}

/// The canonical OMEGA error type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OmegaError {
    code: String,
    category: ErrorCategory,
    retryable: Retryability,
    // Thin pointer keeps the error small enough for efficient Result returns.
    message: Arc<str>,
    operation: Option<String>,
    correlation: Option<String>,
    context: BTreeMap<String, SafeValue>,
}

impl OmegaError {
    /// Creates an error with no operation, correlation, or context.
    pub fn new(
        code: impl Into<String>,
        category: ErrorCategory,
        retryable: Retryability,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            category,
            retryable,
            message: Arc::from(message.into()),
            operation: None,
            correlation: None,
            context: BTreeMap::new(),
        }
    }

    /// Returns the stable machine-readable error code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Returns the category.
    pub fn category(&self) -> ErrorCategory {
        self.category
    }

    /// Returns retryability.
    pub fn retryable(&self) -> Retryability {
        self.retryable
    }

    /// Returns the human-readable message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the operation identifier, if set.
    pub fn operation(&self) -> Option<&str> {
        self.operation.as_deref()
    }

    /// Returns the correlation identifier, if set.
    pub fn correlation(&self) -> Option<&str> {
        self.correlation.as_deref()
    }

    /// Returns the safe diagnostic context.
    pub fn context(&self) -> &BTreeMap<String, SafeValue> {
        &self.context
    }

    /// Attaches an operation identifier.
    pub fn with_operation(mut self, operation: impl Into<String>) -> Self {
        self.operation = Some(operation.into());
        self
    }

    /// Attaches a correlation identifier.
    pub fn with_correlation(mut self, correlation: impl Into<String>) -> Self {
        self.correlation = Some(correlation.into());
        self
    }

    /// Attaches a safe context value.
    pub fn with_context(mut self, key: impl Into<String>, value: SafeValue) -> Self {
        self.context.insert(key.into(), value);
        self
    }
}

impl fmt::Display for OmegaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for OmegaError {}

impl From<std::io::Error> for OmegaError {
    fn from(err: std::io::Error) -> Self {
        Self::new(
            "io.failed",
            ErrorCategory::Internal,
            Retryability::Transient,
            "I/O operation failed",
        )
        .with_context("io_kind", SafeValue::Code(format!("{:?}", err.kind())))
    }
}

impl From<serde_json::Error> for OmegaError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(
            "serialization.invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "serialized data could not be parsed",
        )
        .with_context("line", SafeValue::Count(err.line() as u64))
        .with_context("column", SafeValue::Count(err.column() as u64))
    }
}

/// Result alias using [`OmegaError`].
pub type Result<T> = std::result::Result<T, OmegaError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_code_and_category_survive_display() {
        let err = OmegaError::new(
            "auth.denied",
            ErrorCategory::Authorization,
            Retryability::AfterApproval,
            "operation denied",
        );
        assert_eq!(err.code(), "auth.denied");
        assert_eq!(err.category(), ErrorCategory::Authorization);
        assert_eq!(err.retryable(), Retryability::AfterApproval);
        assert_eq!(err.to_string(), "[auth.denied] operation denied");
    }

    #[test]
    fn io_error_does_not_leak_raw_message() {
        let err = OmegaError::from(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "secret-token-abc",
        ));
        assert!(!err.to_string().contains("secret-token-abc"));
        let encoded = serde_json::to_string(&err).expect("serialization must succeed");
        assert!(!encoded.contains("secret-token-abc"));
        assert_eq!(
            err.context().get("io_kind"),
            Some(&SafeValue::Code("NotFound".to_owned()))
        );
    }

    #[test]
    fn context_is_ordered_and_round_trips() {
        let err = OmegaError::new(
            "test.error",
            ErrorCategory::Validation,
            Retryability::Never,
            "bad input",
        )
        .with_operation("op-1")
        .with_correlation("corr-1")
        .with_context("zeta", SafeValue::Count(2))
        .with_context("alpha", SafeValue::Text("x".to_owned()));
        let keys: Vec<_> = err.context().keys().cloned().collect();
        assert_eq!(keys, vec!["alpha", "zeta"]);
        let json = serde_json::to_string(&err).expect("serialize");
        let back: OmegaError = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(err, back);
    }
}
