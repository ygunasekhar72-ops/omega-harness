//! Candidate isolation and digest-bound validation.
//!
//! Agent-facing APIs can stage and inspect candidates. Only the trusted API
//! can approve or promote a candidate, and approval requires passing validation
//! against the exact staged digest.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{CandidateId, ImprovementId, ValidationId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Candidate lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateState {
    Staged,
    ValidationPending,
    ValidationPassed,
    ValidationFailed,
    Approved,
    Rejected,
    Promoted,
}

/// A staged candidate with integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CandidateRecord {
    /// Candidate identifier.
    pub id: CandidateId,
    /// Originating improvement proposal.
    pub proposal: ImprovementId,
    /// Isolated workspace path.
    pub path: PathBuf,
    /// SHA-256 over all staged files.
    pub digest: String,
    /// File count.
    pub files: usize,
    /// Total bytes.
    pub bytes: u64,
    /// Current state.
    pub state: CandidateState,
    /// Attached validation identifiers.
    pub validations: Vec<ValidationId>,
}

/// Validation evidence bound to one candidate digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateValidation {
    /// Validation identifier.
    pub id: ValidationId,
    /// Candidate identifier.
    pub candidate: CandidateId,
    /// Exact candidate digest examined.
    pub candidate_digest: String,
    /// Satisfied acceptance criteria.
    pub criteria_met: usize,
    /// Total acceptance criteria.
    pub criteria_total: usize,
    /// Security review result.
    pub security_passed: bool,
    /// Compatibility result.
    pub compatibility_passed: bool,
}

impl CandidateValidation {
    /// True when every gate passed.
    pub fn passed(&self) -> bool {
        self.criteria_total > 0
            && self.criteria_met == self.criteria_total
            && self.security_passed
            && self.compatibility_passed
    }
}

/// Candidate ledger and staging service.
pub struct CandidateManager {
    root: PathBuf,
    candidates: Mutex<HashMap<CandidateId, CandidateRecord>>,
}

impl CandidateManager {
    /// Creates a manager rooted at an isolated parent directory.
    pub fn new(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)
            .map_err(|_| invalid("root", "candidate root unavailable"))?;
        Ok(Self {
            root,
            candidates: Mutex::new(HashMap::new()),
        })
    }

    /// Stages a copy of a source tree into an isolated workspace.
    pub fn stage(&self, proposal: ImprovementId, source: &Path) -> Result<CandidateId> {
        if !source.is_dir() {
            return Err(invalid("source", "source must be a directory"));
        }
        let id = CandidateId::new();
        let target = self.root.join(id.to_string());
        std::fs::create_dir_all(&target)
            .map_err(|_| invalid("target", "candidate dir unavailable"))?;
        let mut files = 0usize;
        let mut bytes = 0u64;
        let mut digest = Sha256::new();
        for entry in std::fs::read_dir(source)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name();
            let content =
                std::fs::read(&path).map_err(|_| invalid("file", "source file unreadable"))?;
            digest.update(name.to_string_lossy().as_bytes());
            digest.update(&content);
            std::fs::write(target.join(name), &content)
                .map_err(|_| invalid("target", "candidate file write failed"))?;
            files += 1;
            bytes += content.len() as u64;
        }
        let record = CandidateRecord {
            id,
            proposal,
            path: target,
            digest: format!("{:x}", digest.finalize()),
            files,
            bytes,
            state: CandidateState::Staged,
            validations: Vec::new(),
        };
        self.candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?
            .insert(id, record);
        Ok(id)
    }

    /// Returns a candidate record.
    pub fn get(&self, id: CandidateId) -> Result<CandidateRecord> {
        self.candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?
            .get(&id)
            .cloned()
            .ok_or_else(not_found)
    }

    /// Attaches validation evidence, binding it to the staged digest.
    pub fn record_validation(&self, evidence: CandidateValidation) -> Result<()> {
        let mut candidates = self
            .candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?;
        let record = candidates
            .get_mut(&evidence.candidate)
            .ok_or_else(not_found)?;
        if evidence.candidate_digest != record.digest {
            return Err(OmegaError::new(
                "candidate.validation_stale",
                ErrorCategory::Validation,
                Retryability::Never,
                "validation was recorded against a different candidate revision",
            )
            .with_context("candidate", SafeValue::Text(evidence.candidate.to_string())));
        }
        record.state = if evidence.passed() {
            CandidateState::ValidationPassed
        } else {
            CandidateState::ValidationFailed
        };
        record.validations.push(evidence.id);
        Ok(())
    }

    /// Rejects a candidate; available to both trusted and agent-facing flows.
    pub fn reject(&self, id: CandidateId) -> Result<()> {
        let mut candidates = self
            .candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?;
        let record = candidates.get_mut(&id).ok_or_else(not_found)?;
        record.state = CandidateState::Rejected;
        Ok(())
    }

    /// Trusted approval of a validated candidate.
    pub fn approve(&self, id: CandidateId) -> Result<()> {
        let mut candidates = self
            .candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?;
        let record = candidates.get_mut(&id).ok_or_else(not_found)?;
        if record.state != CandidateState::ValidationPassed {
            return Err(OmegaError::new(
                "candidate.not_validated",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "candidate has not passed validation",
            ));
        }
        record.state = CandidateState::Approved;
        Ok(())
    }

    /// Trusted promotion of an approved candidate. The caller still owns the
    /// installation/release step; this only marks the candidate promoted.
    pub fn promote(&self, id: CandidateId) -> Result<()> {
        let mut candidates = self
            .candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?;
        let record = candidates.get_mut(&id).ok_or_else(not_found)?;
        if record.state != CandidateState::Approved {
            return Err(OmegaError::new(
                "candidate.not_approved",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "candidate must be approved before promotion",
            ));
        }
        record.state = CandidateState::Promoted;
        Ok(())
    }

    /// Removes a staged candidate workspace.
    pub fn cleanup(&self, id: CandidateId) -> Result<()> {
        let record = self.get(id)?;
        let _ = std::fs::remove_dir_all(&record.path);
        self.candidates
            .lock()
            .map_err(|_| invalid("state", "poisoned"))?
            .remove(&id);
        Ok(())
    }
}

/// Read-only agent view. It deliberately has no approve/promote methods.
pub struct AgentCandidateView {
    manager: std::sync::Arc<CandidateManager>,
}

impl AgentCandidateView {
    /// Creates a view over a manager.
    pub fn new(manager: std::sync::Arc<CandidateManager>) -> Self {
        Self { manager }
    }

    /// Returns candidate status.
    pub fn status(&self, id: CandidateId) -> Result<CandidateState> {
        Ok(self.manager.get(id)?.state)
    }

    /// Returns the candidate digest for evidence binding.
    pub fn digest(&self, id: CandidateId) -> Result<String> {
        Ok(self.manager.get(id)?.digest)
    }
}

fn not_found() -> OmegaError {
    OmegaError::new(
        "candidate.not_found",
        ErrorCategory::NotFound,
        Retryability::Never,
        "candidate does not exist",
    )
}

fn invalid(field: &str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "candidate.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "candidate operation is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_root(label: &str) -> PathBuf {
        // A counter, not the clock, guarantees uniqueness. macOS coarsens
        // SystemTime for unprivileged processes to microseconds, so parallel
        // tests can read the same value and share a directory.
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "omega-candidate-{label}-{}-{seq}-{nonce}",
            std::process::id()
        ))
    }

    fn source(label: &str) -> PathBuf {
        let root = unique_root(&format!("src-{label}"));
        std::fs::create_dir_all(&root).expect("create");
        std::fs::write(root.join("main.rs"), b"fn main() {}").expect("write");
        root
    }

    fn validation(id: CandidateId, digest: &str) -> CandidateValidation {
        CandidateValidation {
            id: ValidationId::new(),
            candidate: id,
            candidate_digest: digest.to_owned(),
            criteria_met: 3,
            criteria_total: 3,
            security_passed: true,
            compatibility_passed: true,
        }
    }

    #[test]
    fn staging_is_isolated_and_digest_bound() {
        let manager = CandidateManager::new(unique_root("root")).expect("manager");
        let source = source("staging");
        let id = manager.stage(ImprovementId::new(), &source).expect("stage");
        let record = manager.get(id).expect("get");
        assert_eq!(record.files, 1);
        assert!(!record.digest.is_empty());
        manager.cleanup(id).expect("cleanup");
        std::fs::remove_dir_all(source).expect("source cleanup");
    }

    #[test]
    fn approval_requires_matching_validation() {
        let manager = CandidateManager::new(unique_root("approval")).expect("manager");
        let source = source("approval");
        let id = manager.stage(ImprovementId::new(), &source).expect("stage");
        let digest = manager.get(id).expect("get").digest.clone();
        let stale = CandidateValidation {
            candidate_digest: "wrong".to_owned(),
            ..validation(id, &digest)
        };
        assert_eq!(
            manager.record_validation(stale).expect_err("stale").code(),
            "candidate.validation_stale"
        );
        assert_eq!(
            manager.approve(id).expect_err("unvalidated").code(),
            "candidate.not_validated"
        );
        manager
            .record_validation(validation(id, &digest))
            .expect("validation");
        manager.approve(id).expect("approve");
        manager.promote(id).expect("promote");
        assert_eq!(
            manager.get(id).expect("get").state,
            CandidateState::Promoted
        );
        manager.cleanup(id).expect("cleanup");
        std::fs::remove_dir_all(source).expect("source cleanup");
    }
}
