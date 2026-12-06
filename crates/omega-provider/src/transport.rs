//! Shared HTTP transport: cancellation, bounded retries, timeouts, no secret logging.

use crate::retry::RetryPolicy;
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::watch;

/// HTTP transport shared by provider adapters.
pub struct HttpTransport {
    client: reqwest::Client,
    timeout: Duration,
}

impl HttpTransport {
    /// Creates a transport with a request timeout.
    pub fn new(timeout: Duration) -> Result<Self> {
        if timeout.is_zero() {
            return Err(OmegaError::new(
                "provider.timeout_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "provider timeout must be greater than zero",
            ));
        }
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|_| {
                OmegaError::new(
                    "provider.client_failed",
                    ErrorCategory::Provider,
                    Retryability::Never,
                    "HTTP client could not be constructed",
                )
            })?;
        Ok(Self { client, timeout })
    }

    /// Returns the configured request timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Posts JSON with explicit headers. Header values may contain a secret;
    /// they are never logged or included in errors.
    pub async fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
        retry: &RetryPolicy,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<reqwest::Response> {
        retry.validate().map_err(|field| {
            OmegaError::new(
                "provider.retry_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "retry policy is invalid",
            )
            .with_context("field", omega_error::SafeValue::Text(field.to_owned()))
        })?;

        let mut attempt = 0u32;
        loop {
            if *cancel.borrow() {
                return Err(cancelled());
            }
            // `.json()` already sets Content-Type. Adding it again produces a
            // duplicate header that some endpoints reject before parsing JSON.
            let mut request = self.client.post(url).json(body);
            for (name, value) in headers {
                if name.eq_ignore_ascii_case("content-type") {
                    continue;
                }
                request = request.header(name.as_str(), value.as_str());
            }

            let outcome = tokio::select! {
                _ = cancel.changed() => Err(cancelled()),
                result = request.send() => result.map_err(|_| transient()),
            };

            match outcome {
                Ok(response) => return Ok(response),
                Err(err) => {
                    attempt += 1;
                    if !retry.should_retry(attempt) || err.retryable() != Retryability::Transient {
                        return Err(err);
                    }
                    // Deterministic jitter keeps tests reproducible; runtime
                    // callers can vary the base delay without hiding bounds.
                    let jitter = u64::from(attempt) * 37 % 50;
                    let delay = retry.backoff_ms(attempt - 1, jitter);
                    tokio::select! {
                        _ = cancel.changed() => return Err(cancelled()),
                        _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                    }
                }
            }
        }
    }
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpTransport")
            .field("timeout_ms", &self.timeout.as_millis())
            .finish_non_exhaustive()
    }
}

fn cancelled() -> OmegaError {
    OmegaError::new(
        "provider.cancelled",
        ErrorCategory::Provider,
        Retryability::Never,
        "provider request was cancelled",
    )
}

fn transient() -> OmegaError {
    OmegaError::new(
        "provider.transport_failed",
        ErrorCategory::Provider,
        Retryability::Transient,
        "provider request failed at the transport layer",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn zero_timeout_is_rejected() {
        assert!(HttpTransport::new(Duration::ZERO).is_err());
        assert!(HttpTransport::new(Duration::from_secs(1)).is_ok());
    }

    #[tokio::test]
    async fn cancellation_prevents_request() {
        let transport = HttpTransport::new(Duration::from_millis(500)).expect("transport");
        let (tx, mut rx) = watch::channel(false);
        tx.send(true).expect("cancel");
        let err = transport
            .post(
                "http://127.0.0.1:1/v1",
                &[],
                &serde_json::json!({}),
                &RetryPolicy::default(),
                &mut rx,
            )
            .await
            .expect_err("cancelled request must fail");
        assert_eq!(err.code(), "provider.cancelled");
    }
}
