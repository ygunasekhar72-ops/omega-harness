//! Bounded retries with exponential backoff and deterministic jitter injection.

/// Retry policy for provider transport failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total attempts including the first.
    pub max_attempts: u32,
    /// Base backoff in milliseconds.
    pub base_ms: u64,
    /// Upper bound for a single backoff.
    pub max_backoff_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_ms: 100,
            max_backoff_ms: 2_000,
        }
    }
}

impl RetryPolicy {
    /// Validates the policy at the boundary.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.max_attempts == 0 {
            return Err("max_attempts must be greater than zero");
        }
        if self.base_ms == 0 {
            return Err("base_ms must be greater than zero");
        }
        if self.max_backoff_ms < self.base_ms {
            return Err("max_backoff_ms must be at least base_ms");
        }
        Ok(())
    }

    /// Computes a backoff for the zero-based retry index.
    ///
    /// `jitter_ms` is supplied by the caller so tests are deterministic; the
    /// runtime supplies bounded randomness. The result is always capped.
    pub fn backoff_ms(&self, retry_index: u32, jitter_ms: u64) -> u64 {
        let shift = retry_index.min(20);
        let exponential = self.base_ms.saturating_mul(1u64 << shift);
        exponential
            .saturating_add(jitter_ms)
            .min(self.max_backoff_ms)
    }

    /// Returns true when another attempt is permitted.
    pub fn should_retry(&self, attempt: u32) -> bool {
        attempt < self.max_attempts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_are_bounded() {
        let policy = RetryPolicy {
            max_attempts: 3,
            ..Default::default()
        };
        assert!(policy.should_retry(1));
        assert!(policy.should_retry(2));
        assert!(!policy.should_retry(3));
        assert!(!policy.should_retry(4));
    }

    #[test]
    fn backoff_is_exponential_and_capped() {
        let policy = RetryPolicy {
            base_ms: 100,
            max_backoff_ms: 500,
            ..Default::default()
        };
        assert_eq!(policy.backoff_ms(0, 25), 125);
        assert_eq!(policy.backoff_ms(1, 25), 225);
        assert_eq!(policy.backoff_ms(9, 25), 500);
    }

    #[test]
    fn invalid_policy_is_rejected() {
        assert!(
            RetryPolicy {
                max_attempts: 0,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
}
