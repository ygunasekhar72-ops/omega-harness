//! Independent verification records.
//!
//! A verification claim is not an agent assertion: it binds an exact command,
//! environment label, source revision, timing, exit status, relevant output
//! digest and declared limitations. Claiming success without these fields is
//! not possible through this API.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// Outcome of a verification operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationOutcome {
    Passed,
    Failed,
    Skipped,
}

/// Evidence for one verification operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerificationClaim {
    /// Stable claim identifier.
    pub id: omega_types::ValidationId,
    /// Exact command or operation string, with secrets redacted by caller.
    pub command: String,
    /// Environment label, never raw environment values.
    pub environment: String,
    /// Source revision or immutable worktree digest.
    pub source_revision: String,
    /// Start timestamp in milliseconds.
    pub started_at_ms: u64,
    /// Completion timestamp in milliseconds.
    pub completed_at_ms: u64,
    /// Observed outcome.
    pub outcome: VerificationOutcome,
    /// Exit status when a process was run.
    pub exit_code: Option<i32>,
    /// SHA-256 over the relevant output bytes.
    pub output_digest: String,
    /// Tests passed when reported by the tool.
    pub tests_passed: Option<u64>,
    /// Tests failed when reported by the tool.
    pub tests_failed: Option<u64>,
    /// Checks skipped.
    pub skipped_checks: Vec<String>,
    /// Known limitations, never hidden to make a claim pass.
    pub limitations: Vec<String>,
}

impl VerificationClaim {
    /// Builds a claim after validating that the evidence is complete enough
    /// to be independently reviewed.
    pub fn record(
        command: impl Into<String>,
        environment: impl Into<String>,
        source_revision: impl Into<String>,
        outcome: VerificationOutcome,
        output: &[u8],
    ) -> Result<Self> {
        let command = command.into();
        let environment = environment.into();
        let source_revision = source_revision.into();
        if command.is_empty() || environment.is_empty() || source_revision.is_empty() {
            return Err(OmegaError::new(
                "verification.incomplete",
                ErrorCategory::Validation,
                Retryability::Never,
                "verification claim requires command, environment and revision",
            ));
        }
        let started_at_ms = now_ms();
        Ok(Self {
            id: omega_types::ValidationId::new(),
            command,
            environment,
            source_revision,
            started_at_ms,
            completed_at_ms: now_ms(),
            outcome,
            exit_code: None,
            output_digest: format!("{:x}", Sha256::digest(output)),
            tests_passed: None,
            tests_failed: None,
            skipped_checks: Vec::new(),
            limitations: Vec::new(),
        })
    }

    /// Attaches process exit status.
    pub fn with_exit_code(mut self, code: i32) -> Self {
        self.exit_code = Some(code);
        self
    }

    /// Attaches reported test counts.
    pub fn with_counts(mut self, passed: u64, failed: u64) -> Self {
        self.tests_passed = Some(passed);
        self.tests_failed = Some(failed);
        self
    }

    /// Declares a skipped check; required when an acceptance gate is absent.
    pub fn skipping(mut self, check: impl Into<String>) -> Self {
        self.skipped_checks.push(check.into());
        self
    }

    /// Declares a limitation; required when a guarantee is not proven.
    pub fn limiting(mut self, limitation: impl Into<String>) -> Self {
        self.limitations.push(limitation.into());
        self
    }

    /// True only when the claim is internally consistent.
    pub fn is_coherent(&self) -> bool {
        self.completed_at_ms >= self.started_at_ms
            && (self.outcome != VerificationOutcome::Passed
                || self.exit_code.is_none_or(|code| code == 0))
    }

    /// Safe diagnostic summary.
    pub fn summary(&self) -> String {
        format!(
            "{} outcome={:?} exit={:?} tests={:?}/{:?} skipped={} limitations={}",
            self.command,
            self.outcome,
            self.exit_code,
            self.tests_passed,
            self.tests_failed,
            self.skipped_checks.len(),
            self.limitations.len()
        )
    }
}

impl TryFrom<VerificationClaim> for SafeValue {
    type Error = OmegaError;

    fn try_from(claim: VerificationClaim) -> Result<Self> {
        if !claim.is_coherent() {
            return Err(OmegaError::new(
                "verification.incoherent",
                ErrorCategory::Validation,
                Retryability::Never,
                "verification claim contradicts its own evidence",
            ));
        }
        Ok(SafeValue::Text(claim.summary()))
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_incomplete_and_incoherent_claims() {
        assert!(
            VerificationClaim::record("", "local", "rev", VerificationOutcome::Passed, b"ok")
                .is_err()
        );
        let failed = VerificationClaim::record(
            "cargo test",
            "windows-x86_64",
            "rev-1",
            VerificationOutcome::Passed,
            b"output",
        )
        .expect("record")
        .with_exit_code(1);
        assert!(!failed.is_coherent());
        assert!(SafeValue::try_from(failed).is_err());
    }

    #[test]
    fn records_exact_evidence_and_limitations() {
        let claim = VerificationClaim::record(
            "cargo test --workspace",
            "windows-x86_64",
            "rev-1",
            VerificationOutcome::Passed,
            b"163 passed",
        )
        .expect("record")
        .with_exit_code(0)
        .with_counts(163, 0)
        .skipping("linux")
        .limiting("fixture-based evaluation");
        assert!(claim.is_coherent());
        assert_eq!(claim.tests_passed, Some(163));
        assert_eq!(claim.skipped_checks, vec!["linux"]);
        assert_eq!(claim.limitations, vec!["fixture-based evaluation"]);
        let encoded = serde_json::to_string(&claim).expect("serialize");
        assert!(encoded.contains("output_digest"));
    }
}
