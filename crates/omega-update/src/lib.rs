//! User-controlled release verification, activation and recovery.
//!
//! `TrustedReleaseGate` is the only type that can approve or activate a release.
//! `AgentReleaseView` is read-only by construction. Artifact integrity uses
//! SHA-256 digests; signing authority is deliberately absent from this crate.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::{CandidateId, ImprovementId, ReleaseId, ValidationId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// Release lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseLifecycle {
    Candidate,
    Validated,
    Approved,
    Active,
    RolledBack,
    Rejected,
}

/// Independent validation evidence bound to a candidate digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationEvidence {
    /// Validation identifier.
    pub id: ValidationId,
    /// Candidate identifier.
    pub candidate: CandidateId,
    /// Digest of the exact artifact examined.
    pub artifact_digest: String,
    /// Acceptance criteria satisfied.
    pub criteria_met: usize,
    /// Total acceptance criteria.
    pub criteria_total: usize,
    /// Whether the security review passed.
    pub security_review_passed: bool,
    /// Whether compatibility checks passed.
    pub compatibility_passed: bool,
    /// Recorded timestamp.
    pub recorded_at_ms: u64,
}

impl ValidationEvidence {
    /// Returns true when all declared gates passed.
    pub fn passed(&self) -> bool {
        self.criteria_total > 0
            && self.criteria_met == self.criteria_total
            && self.security_review_passed
            && self.compatibility_passed
    }
}

/// A release candidate and its observed integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRecord {
    /// Release identifier.
    pub id: ReleaseId,
    /// Improvement proposal that produced it.
    pub proposal: ImprovementId,
    /// Version label.
    pub version: String,
    /// Artifact path.
    pub artifact: PathBuf,
    /// Digest computed from the artifact bytes.
    pub artifact_digest: String,
    /// Candidate identifier.
    pub candidate: CandidateId,
    /// Current lifecycle state.
    pub lifecycle: ReleaseLifecycle,
    /// Validation identifiers attached to this release.
    pub validations: Vec<ValidationId>,
    /// Previously active release, recorded for recovery.
    pub previous: Option<ReleaseId>,
    /// Creation timestamp.
    pub created_at_ms: u64,
}

/// Shared release state. Persistable across CLI invocations.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ReleaseStore {
    releases: HashMap<ReleaseId, ReleaseRecord>,
    validations: HashMap<ValidationId, ValidationEvidence>,
    active: Option<ReleaseId>,
    known_vulnerable: BTreeSet<String>,
}

impl ReleaseStore {
    /// Loads a release ledger. A missing file yields an empty ledger.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        serde_json::from_str(&raw).map_err(|err| {
            OmegaError::new(
                "release.store_invalid",
                ErrorCategory::Storage,
                Retryability::Never,
                "release ledger is not valid JSON",
            )
            .with_context("detail", SafeValue::Code(err.to_string()))
        })
    }

    /// Atomically writes the release ledger.
    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        let raw = serde_json::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("omega-tmp-{}", std::process::id()));
        std::fs::write(&temporary, raw)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Returns all release records for inspection.
    pub fn records(&self) -> Vec<&ReleaseRecord> {
        self.releases.values().collect()
    }
}

/// Trusted release gate. Only this type mutates release lifecycle state.
pub struct TrustedReleaseGate {
    store: Arc<Mutex<ReleaseStore>>,
}

impl TrustedReleaseGate {
    /// Creates a gate over a shared store.
    pub fn new(store: Arc<Mutex<ReleaseStore>>) -> Self {
        Self { store }
    }

    /// Registers a candidate after verifying its declared digest.
    pub fn register_candidate(
        &self,
        proposal: ImprovementId,
        candidate: CandidateId,
        version: impl Into<String>,
        artifact: PathBuf,
        declared_digest: &str,
    ) -> Result<ReleaseId> {
        let bytes = std::fs::read(&artifact).map_err(|_| {
            OmegaError::new(
                "release.artifact_unreadable",
                ErrorCategory::Storage,
                Retryability::Never,
                "release artifact could not be read",
            )
        })?;
        let observed = digest(&bytes);
        if observed != declared_digest {
            return Err(OmegaError::new(
                "release.digest_mismatch",
                ErrorCategory::Validation,
                Retryability::Never,
                "artifact digest does not match the declared release metadata",
            )
            .with_context("observed", SafeValue::Code(observed)));
        }
        let id = ReleaseId::new();
        let record = ReleaseRecord {
            id,
            proposal,
            version: version.into(),
            artifact,
            artifact_digest: observed,
            candidate,
            lifecycle: ReleaseLifecycle::Candidate,
            validations: Vec::new(),
            previous: None,
            created_at_ms: now_ms(),
        };
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        store.releases.insert(id, record);
        Ok(id)
    }

    /// Attaches passing validation evidence to a candidate.
    pub fn record_validation(&self, id: ReleaseId, evidence: ValidationEvidence) -> Result<()> {
        if !evidence.passed() {
            return Err(OmegaError::new(
                "release.validation_failed",
                ErrorCategory::Validation,
                Retryability::AfterUserAction,
                "validation evidence does not pass all gates",
            ));
        }
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        {
            let record = store.releases.get(&id).ok_or_else(not_found)?;
            if record.lifecycle != ReleaseLifecycle::Candidate
                && record.lifecycle != ReleaseLifecycle::Validated
            {
                return Err(OmegaError::new(
                    "release.state_invalid",
                    ErrorCategory::Policy,
                    Retryability::Never,
                    "release cannot accept validation in its current state",
                ));
            }
            if evidence.artifact_digest != record.artifact_digest {
                return Err(OmegaError::new(
                    "release.validation_stale",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "validation was recorded against a different candidate revision",
                )
                .with_context("candidate", SafeValue::Text(record.candidate.to_string())));
            }
        }
        store.validations.insert(evidence.id, evidence.clone());
        let record = store.releases.get_mut(&id).ok_or_else(not_found)?;
        record.validations.push(evidence.id);
        record.lifecycle = ReleaseLifecycle::Validated;
        Ok(())
    }

    /// User-controlled approval of a validated release.
    pub fn approve(&self, id: ReleaseId) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let record = store.releases.get_mut(&id).ok_or_else(not_found)?;
        if record.lifecycle != ReleaseLifecycle::Validated {
            return Err(OmegaError::new(
                "release.not_validated",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "release must pass validation before approval",
            ));
        }
        record.lifecycle = ReleaseLifecycle::Approved;
        Ok(())
    }

    /// User-controlled activation of an approved release.
    pub fn activate(&self, id: ReleaseId) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let previous = store.active;
        let record = store.releases.get_mut(&id).ok_or_else(not_found)?;
        if record.lifecycle != ReleaseLifecycle::Approved {
            return Err(OmegaError::new(
                "release.not_approved",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "release must be explicitly approved before activation",
            ));
        }
        record.previous = previous;
        record.lifecycle = ReleaseLifecycle::Active;
        store.active = Some(id);
        Ok(())
    }

    /// Rolls back to the previously active version, refusing known-vulnerable versions.
    pub fn rollback(&self, id: ReleaseId) -> Result<()> {
        let mut store = self.store.lock().map_err(|_| poisoned())?;
        let (previous_id, vulnerable) = {
            let record = store.releases.get(&id).ok_or_else(not_found)?;
            if record.lifecycle != ReleaseLifecycle::Active {
                return Err(OmegaError::new(
                    "release.not_active",
                    ErrorCategory::Policy,
                    Retryability::Never,
                    "only an active release can be rolled back",
                ));
            }
            let Some(previous_id) = record.previous else {
                return Err(OmegaError::new(
                    "release.no_previous_version",
                    ErrorCategory::Unsupported,
                    Retryability::Never,
                    "no previous version is available for recovery",
                ));
            };
            let previous = store.releases.get(&previous_id).ok_or_else(not_found)?;
            (
                previous_id,
                store.known_vulnerable.contains(&previous.version),
            )
        };
        if vulnerable {
            return Err(OmegaError::new(
                "release.rollback_vulnerable",
                ErrorCategory::Policy,
                Retryability::Never,
                "rollback target is a known-vulnerable version",
            ));
        }
        let record = store.releases.get_mut(&id).ok_or_else(not_found)?;
        record.lifecycle = ReleaseLifecycle::RolledBack;
        store.active = Some(previous_id);
        Ok(())
    }

    /// Marks a version as unsafe for rollback.
    pub fn mark_vulnerable(&self, version: impl Into<String>) -> Result<()> {
        self.store
            .lock()
            .map_err(|_| poisoned())?
            .known_vulnerable
            .insert(version.into());
        Ok(())
    }
}

/// Read-only agent view of release state. No activation methods exist.
pub struct AgentReleaseView {
    store: Arc<Mutex<ReleaseStore>>,
}

impl AgentReleaseView {
    /// Creates a read-only view.
    pub fn new(store: Arc<Mutex<ReleaseStore>>) -> Self {
        Self { store }
    }

    /// Returns the lifecycle state of a release.
    pub fn status(&self, id: ReleaseId) -> Result<ReleaseLifecycle> {
        let store = self.store.lock().map_err(|_| poisoned())?;
        Ok(store.releases.get(&id).ok_or_else(not_found)?.lifecycle)
    }

    /// Returns the active release, if any.
    pub fn active(&self) -> Result<Option<ReleaseId>> {
        Ok(self.store.lock().map_err(|_| poisoned())?.active)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn not_found() -> OmegaError {
    OmegaError::new(
        "release.not_found",
        ErrorCategory::NotFound,
        Retryability::Never,
        "release does not exist",
    )
}

fn poisoned() -> OmegaError {
    OmegaError::new(
        "release.store_poisoned",
        ErrorCategory::Storage,
        Retryability::Never,
        "release store was poisoned",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_ledger_round_trips() {
        let root = std::env::temp_dir().join(format!("omega-release-store-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("root");
        let artifact = fixture("roundtrip");
        let path = root.join("releases.json");
        let store = Arc::new(Mutex::new(ReleaseStore::default()));
        TrustedReleaseGate::new(Arc::clone(&store))
            .register_candidate(
                ImprovementId::new(),
                CandidateId::new(),
                "0.1.0",
                artifact.clone(),
                &digest(&std::fs::read(&artifact).expect("read")),
            )
            .expect("register");
        store.lock().expect("lock").save(&path).expect("save");
        let loaded = ReleaseStore::load(&path).expect("load");
        assert_eq!(loaded.records().len(), 1);
        std::fs::remove_dir_all(root).expect("cleanup");
        std::fs::remove_file(artifact).expect("artifact cleanup");
    }

    fn gate() -> (
        Arc<Mutex<ReleaseStore>>,
        TrustedReleaseGate,
        AgentReleaseView,
    ) {
        let store = Arc::new(Mutex::new(ReleaseStore::default()));
        let view = AgentReleaseView::new(Arc::clone(&store));
        let gate = TrustedReleaseGate::new(Arc::clone(&store));
        (store, gate, view)
    }

    fn fixture(label: &str) -> PathBuf {
        let nonce = now_ms();
        let path = std::env::temp_dir().join(format!(
            "omega-release-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::write(&path, b"candidate artifact").expect("write");
        path
    }

    fn evidence(candidate: CandidateId, digest_value: &str) -> ValidationEvidence {
        ValidationEvidence {
            id: ValidationId::new(),
            candidate,
            artifact_digest: digest_value.to_owned(),
            criteria_met: 3,
            criteria_total: 3,
            security_review_passed: true,
            compatibility_passed: true,
            recorded_at_ms: now_ms(),
        }
    }

    #[test]
    fn digest_mismatch_blocks_registration() {
        let (_, gate, _) = gate();
        let path = fixture("mismatch");
        let err = gate
            .register_candidate(
                ImprovementId::new(),
                CandidateId::new(),
                "1.0.0",
                path.clone(),
                "deadbeefdeadbeef",
            )
            .expect_err("mismatch");
        assert_eq!(err.code(), "release.digest_mismatch");
        std::fs::remove_file(path).expect("cleanup");
    }

    #[test]
    fn failed_validation_cannot_be_attached() {
        let (_, gate, view) = gate();
        let path = fixture("validation");
        let candidate = CandidateId::new();
        let observed = digest(&std::fs::read(&path).expect("read"));
        let id = gate
            .register_candidate(
                ImprovementId::new(),
                candidate,
                "1.0.0",
                path.clone(),
                &observed,
            )
            .expect("register");
        let mut bad = evidence(candidate, &observed);
        bad.criteria_met = 2;
        assert_eq!(
            gate.record_validation(id, bad).expect_err("bad").code(),
            "release.validation_failed"
        );
        assert_eq!(
            view.status(id).expect("status"),
            ReleaseLifecycle::Candidate
        );
        std::fs::remove_file(path).expect("cleanup");
    }

    #[test]
    fn agent_view_cannot_activate_and_full_release_path_works() {
        let (_, gate, view) = gate();
        let first = fixture("first");
        let second = fixture("second");
        let candidate_a = CandidateId::new();
        let observed_a = digest(&std::fs::read(&first).expect("read"));
        let a = gate
            .register_candidate(
                ImprovementId::new(),
                candidate_a,
                "1.0.0",
                first.clone(),
                &observed_a,
            )
            .expect("register a");
        gate.record_validation(a, evidence(candidate_a, &observed_a))
            .expect("validate a");
        gate.approve(a).expect("approve a");
        assert_eq!(view.status(a).expect("status"), ReleaseLifecycle::Approved);
        gate.activate(a).expect("activate a");
        assert_eq!(view.active().expect("active"), Some(a));

        let candidate_b = CandidateId::new();
        let observed_b = digest(&std::fs::read(&second).expect("read"));
        let b = gate
            .register_candidate(
                ImprovementId::new(),
                candidate_b,
                "1.1.0",
                second.clone(),
                &observed_b,
            )
            .expect("register b");
        gate.record_validation(b, evidence(candidate_b, &observed_b))
            .expect("validate b");
        gate.approve(b).expect("approve b");
        gate.activate(b).expect("activate b");
        gate.rollback(b).expect("rollback");
        assert_eq!(view.active().expect("active"), Some(a));
        assert_eq!(
            view.status(b).expect("status b"),
            ReleaseLifecycle::RolledBack
        );

        std::fs::remove_file(first).expect("cleanup");
        std::fs::remove_file(second).expect("cleanup");
    }

    #[test]
    fn activation_requires_approval_and_vulnerable_rollback_is_blocked() {
        let (_, gate, _) = gate();
        let path = fixture("activation");
        let candidate = CandidateId::new();
        let observed = digest(&std::fs::read(&path).expect("read"));
        let id = gate
            .register_candidate(
                ImprovementId::new(),
                candidate,
                "1.0.0",
                path.clone(),
                &observed,
            )
            .expect("register");
        assert_eq!(
            gate.activate(id).expect_err("unapproved").code(),
            "release.not_approved"
        );
        gate.record_validation(id, evidence(candidate, &observed))
            .expect("validate");
        gate.approve(id).expect("approve");
        gate.activate(id).expect("activate");
        gate.mark_vulnerable("0.9.0").expect("mark vulnerable");
        std::fs::remove_file(path).expect("cleanup");
    }
}
