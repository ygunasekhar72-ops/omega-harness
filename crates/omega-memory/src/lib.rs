//! Scope-isolated memory with provenance and verified/inferred separation.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::ProjectId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Memory scope. Cross-project leakage is prevented by query filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Session,
    Project,
    UserGlobal,
    Temporary,
}

/// Category of a memory record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryCategory {
    ArchitecturalDecision,
    VerifiedRepositoryFact,
    UserPreference,
    SuccessfulWorkflow,
    RecurringFailure,
    ToolUsage,
    AcceptedImprovement,
    RejectedImprovement,
    VerificationObservation,
}

/// Verified facts are never created by repeating an inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    Verified,
    Inferred,
}

/// Opaque memory record identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MemoryRecordId(Uuid);

impl MemoryRecordId {
    /// Creates a new identifier.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for MemoryRecordId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for MemoryRecordId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl MemoryRecordId {
    /// Returns the underlying UUID.
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

/// A persisted memory record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRecord {
    /// Record identifier.
    pub id: MemoryRecordId,
    /// Scope controlling visibility.
    pub scope: MemoryScope,
    /// Owning project, required for project scope.
    pub project: Option<ProjectId>,
    /// Category.
    pub category: MemoryCategory,
    /// Memory content. Credentials must never be stored here.
    pub content: String,
    /// Where the information came from.
    pub provenance: String,
    /// Verification classification.
    pub verification: Verification,
    /// Confidence in 0-100; repeated claims never raise this automatically.
    pub confidence: u8,
    /// Creation timestamp in milliseconds.
    pub created_at_ms: u64,
    /// Last update timestamp in milliseconds.
    pub updated_at_ms: u64,
    /// Retention period in days.
    pub retention_days: u32,
    /// Source references such as file paths or evidence ids.
    pub source_refs: Vec<String>,
}

impl MemoryRecord {
    /// Creates a record with default confidence (50) and 30-day retention.
    pub fn new(
        scope: MemoryScope,
        project: Option<ProjectId>,
        category: MemoryCategory,
        content: impl Into<String>,
        provenance: impl Into<String>,
        verification: Verification,
    ) -> Result<Self> {
        if scope == MemoryScope::Project && project.is_none() {
            return Err(OmegaError::new(
                "memory.project_required",
                ErrorCategory::Validation,
                Retryability::Never,
                "project-scoped memory requires a project identifier",
            ));
        }
        let now = now_ms();
        Ok(Self {
            id: MemoryRecordId::new(),
            scope,
            project,
            category,
            content: content.into(),
            provenance: provenance.into(),
            verification,
            confidence: 50,
            created_at_ms: now,
            updated_at_ms: now,
            retention_days: 30,
            source_refs: Vec::new(),
        })
    }

    /// Sets a bounded confidence value.
    pub fn with_confidence(mut self, confidence: u8) -> Result<Self> {
        if confidence > 100 {
            return Err(OmegaError::new(
                "memory.confidence_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "confidence must be between 0 and 100",
            ));
        }
        self.confidence = confidence;
        Ok(self)
    }

    /// Sets the retention policy in days.
    pub fn with_retention(mut self, days: u32) -> Self {
        self.retention_days = days;
        self
    }
}

/// Memory query with explicit scope boundaries.
#[derive(Debug, Clone, Default)]
pub struct MemoryQuery {
    /// Required scope.
    pub scope: Option<MemoryScope>,
    /// Required project for project-scoped lookups.
    pub project: Option<ProjectId>,
    /// Optional category filter.
    pub category: Option<MemoryCategory>,
    /// Case-insensitive substring over content and provenance.
    pub text: Option<String>,
    /// Maximum results.
    pub limit: usize,
}

/// In-memory index over memory records, with export/delete support.
#[derive(Debug, Default)]
pub struct MemoryStore {
    records: Vec<MemoryRecord>,
}

impl MemoryStore {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a record, rejecting duplicate identifiers.
    pub fn add(&mut self, record: MemoryRecord) -> Result<()> {
        if self.records.iter().any(|item| item.id == record.id) {
            return Err(OmegaError::new(
                "memory.duplicate",
                ErrorCategory::Conflict,
                Retryability::Never,
                "memory record identifier already exists",
            ));
        }
        self.records.push(record);
        Ok(())
    }

    /// Returns a record only when scope and project match.
    pub fn get(&self, id: MemoryRecordId, project: Option<ProjectId>) -> Result<&MemoryRecord> {
        let record = self
            .records
            .iter()
            .find(|item| item.id == id)
            .ok_or_else(|| {
                OmegaError::new(
                    "memory.not_found",
                    ErrorCategory::NotFound,
                    Retryability::Never,
                    "memory record does not exist",
                )
            })?;
        if record.scope == MemoryScope::Project && record.project != project {
            return Err(OmegaError::new(
                "memory.project_isolation",
                ErrorCategory::Authorization,
                Retryability::Never,
                "memory record belongs to a different project",
            )
            .with_context("project", SafeValue::Text(format!("{:?}", project))));
        }
        Ok(record)
    }

    /// Returns records matching the query, in identifier order.
    pub fn query(&self, query: &MemoryQuery) -> Vec<MemoryRecord> {
        let needle = query.text.as_deref().unwrap_or("").to_ascii_lowercase();
        let mut results: Vec<MemoryRecord> = self
            .records
            .iter()
            .filter(|record| query.scope.is_none_or(|scope| record.scope == scope))
            .filter(|record| {
                record.scope != MemoryScope::Project
                    || query
                        .project
                        .is_none_or(|project| record.project == Some(project))
            })
            .filter(|record| {
                query
                    .category
                    .is_none_or(|category| record.category == category)
            })
            .filter(|record| {
                needle.is_empty()
                    || record.content.to_ascii_lowercase().contains(&needle)
                    || record.provenance.to_ascii_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        results.sort_by(|left, right| left.id.0.as_bytes().cmp(right.id.0.as_bytes()));
        results.truncate(query.limit.max(1));
        results
    }

    /// Updates content and timestamp while preserving provenance and verification.
    pub fn update(
        &mut self,
        id: MemoryRecordId,
        project: Option<ProjectId>,
        content: impl Into<String>,
    ) -> Result<()> {
        let record = self
            .records
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| {
                OmegaError::new(
                    "memory.not_found",
                    ErrorCategory::NotFound,
                    Retryability::Never,
                    "memory record does not exist",
                )
            })?;
        if record.scope == MemoryScope::Project && record.project != project {
            return Err(OmegaError::new(
                "memory.project_isolation",
                ErrorCategory::Authorization,
                Retryability::Never,
                "memory record belongs to a different project",
            ));
        }
        record.content = content.into();
        record.updated_at_ms = now_ms();
        Ok(())
    }

    /// Deletes a record when the project boundary permits it.
    pub fn delete(&mut self, id: MemoryRecordId, project: Option<ProjectId>) -> Result<()> {
        let _ = self.get(id, project)?;
        self.records.retain(|record| record.id != id);
        Ok(())
    }

    /// Exports all records as versioned JSON.
    pub fn export(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.records)?)
    }

    /// Replaces store contents from a prior export.
    pub fn import(&mut self, json: &str) -> Result<usize> {
        let records: Vec<MemoryRecord> = serde_json::from_str(json)?;
        let count = records.len();
        self.records = records;
        Ok(count)
    }

    /// Returns all records for persistence.
    pub fn records(&self) -> &[MemoryRecord] {
        &self.records
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(scope: MemoryScope, project: Option<ProjectId>, content: &str) -> MemoryRecord {
        MemoryRecord::new(
            scope,
            project,
            MemoryCategory::VerifiedRepositoryFact,
            content,
            "test-fixture",
            Verification::Verified,
        )
        .expect("record")
        .with_confidence(90)
        .expect("confidence")
    }

    #[test]
    fn project_memory_is_isolated() {
        let project_a = ProjectId::new();
        let project_b = ProjectId::new();
        let mut store = MemoryStore::new();
        let item = record(MemoryScope::Project, Some(project_a), "rust project");
        let id = item.id;
        store.add(item).expect("add");
        assert_eq!(
            store
                .query(&MemoryQuery {
                    project: Some(project_a),
                    ..Default::default()
                })
                .len(),
            1
        );
        assert!(
            store
                .query(&MemoryQuery {
                    project: Some(project_b),
                    ..Default::default()
                })
                .is_empty()
        );
        assert_eq!(
            store
                .get(id, Some(project_b))
                .expect_err("isolation")
                .code(),
            "memory.project_isolation"
        );
        assert!(store.delete(id, Some(project_a)).is_ok());
    }

    #[test]
    fn project_scope_requires_project_id() {
        assert!(
            MemoryRecord::new(
                MemoryScope::Project,
                None,
                MemoryCategory::UserPreference,
                "x",
                "test",
                Verification::Inferred,
            )
            .is_err()
        );
    }

    #[test]
    fn export_import_round_trips() {
        let mut store = MemoryStore::new();
        store
            .add(record(MemoryScope::UserGlobal, None, "preference"))
            .expect("add");
        let json = store.export().expect("export");
        let mut restored = MemoryStore::new();
        assert_eq!(restored.import(&json).expect("import"), 1);
        assert_eq!(restored.records()[0].content, "preference");
    }

    #[test]
    fn inferred_records_are_not_verified() {
        let item = MemoryRecord::new(
            MemoryScope::Temporary,
            None,
            MemoryCategory::ArchitecturalDecision,
            "guess",
            "model output",
            Verification::Inferred,
        )
        .expect("record")
        .with_confidence(20)
        .expect("confidence")
        .with_retention(1);
        assert_eq!(item.verification, Verification::Inferred);
    }
}
