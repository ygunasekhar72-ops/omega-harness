//! Unified capability registry with deterministic discovery and structured gaps.
//!
//! Discovery is metadata-only and deterministic (exact id, keyword, category,
//! evidence). No embeddings are required. Discovery never grants permission.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::PermissionScope;
use omega_types::{CapabilityId, LifecycleStatus, TrustStatus};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Kind of capability in the unified registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityCategory {
    Tool,
    Skill,
    Plugin,
    Workflow,
    Adapter,
    Resource,
    SubagentProfile,
}

/// Where a capability came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityOrigin {
    BuiltIn,
    Local,
    Installed,
    Candidate,
}

/// Independent validation status. Passing tests never imply approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationStatus {
    Unvalidated,
    Pending,
    Passed,
    Failed,
}

/// Resource requirements declared by a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceRequirements {
    /// Peak memory ceiling in bytes.
    pub max_memory_bytes: u64,
    /// Execution time ceiling in milliseconds.
    pub max_runtime_ms: u64,
}

/// Full descriptor for one capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityDescriptor {
    /// Stable identifier.
    pub id: CapabilityId,
    /// Display name.
    pub name: String,
    /// Description treated as untrusted data.
    pub description: String,
    /// Capability version.
    pub version: String,
    /// Capability kind.
    pub category: CapabilityCategory,
    /// Origin of the capability.
    pub origin: CapabilityOrigin,
    /// Input schema.
    pub input_schema: serde_json::Value,
    /// Output schema.
    pub output_schema: serde_json::Value,
    /// Compatibility constraints.
    pub compatibility: Vec<String>,
    /// Dependencies that must be resolved first.
    pub dependencies: Vec<CapabilityId>,
    /// Permissions this capability requires.
    pub required_permissions: Vec<PermissionScope>,
    /// Declared resource limits.
    pub resources: ResourceRequirements,
    /// Trust classification.
    pub trust: TrustStatus,
    /// Validation classification.
    pub validation: ValidationStatus,
    /// Lifecycle classification.
    pub lifecycle: LifecycleStatus,
    /// Documentation references.
    pub documentation: Vec<String>,
    /// Integrity digest supplied by the installer.
    pub integrity: String,
    /// Keywords for deterministic discovery.
    pub keywords: Vec<String>,
    /// Recorded successful uses, used only as a tie-breaking ranking signal.
    pub success_count: u64,
}

impl CapabilityDescriptor {
    /// Creates a minimal built-in active descriptor.
    pub fn new(
        id: CapabilityId,
        name: impl Into<String>,
        description: impl Into<String>,
        category: CapabilityCategory,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            description: description.into(),
            version: "0.1.0".to_owned(),
            category,
            origin: CapabilityOrigin::BuiltIn,
            input_schema: serde_json::json!({"type": "object"}),
            output_schema: serde_json::json!({"type": "object"}),
            compatibility: Vec::new(),
            dependencies: Vec::new(),
            required_permissions: Vec::new(),
            resources: ResourceRequirements {
                max_memory_bytes: 0,
                max_runtime_ms: 0,
            },
            trust: TrustStatus::BuiltIn,
            validation: ValidationStatus::Unvalidated,
            lifecycle: LifecycleStatus::Active,
            documentation: Vec::new(),
            integrity: String::new(),
            keywords: Vec::new(),
            success_count: 0,
        }
    }
}

/// Metadata returned by discovery, without a full schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityMetadata {
    /// Capability identifier.
    pub id: CapabilityId,
    /// Display name.
    pub name: String,
    /// Untrusted description.
    pub description: String,
    /// Capability kind.
    pub category: CapabilityCategory,
    /// Required permissions.
    pub required_permissions: Vec<PermissionScope>,
    /// Deterministic relevance score.
    pub score: u32,
}

/// Discovery query. All fields are optional except the result limit.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryQuery {
    /// Exact identifier or keyword text.
    pub text: Option<String>,
    /// Category filter.
    pub category: Option<CapabilityCategory>,
    /// Permissions the caller can grant.
    pub available_permissions: Vec<PermissionScope>,
    /// Maximum number of results.
    pub limit: usize,
}

/// Classification of an unresolved requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    MissingCapability,
    ExistingCapabilityNotDiscovered,
    IncorrectCapabilitySelection,
    InvalidToolArguments,
    InsufficientContext,
    PermissionDenial,
    MissingExternalDependency,
    UnsupportedPlatform,
    TemporaryProviderFailure,
    ResourceExhaustion,
    ImplementationDefect,
    IncorrectModelReasoning,
}

/// Structured capability gap with evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityGap {
    /// Requirement that could not be satisfied.
    pub requirement: String,
    /// Classification, never inferred merely from model failure.
    pub reason: GapReason,
    /// Evidence supporting the classification.
    pub evidence: String,
    /// Number of capabilities searched.
    pub searched: u32,
}

/// Registry supporting registration, discovery, ranking and lifecycle control.
#[derive(Debug, Default)]
pub struct CapabilityRegistry {
    descriptors: HashMap<CapabilityId, CapabilityDescriptor>,
    enabled: HashSet<CapabilityId>,
    quarantined: HashSet<CapabilityId>,
}

impl CapabilityRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a capability in the enabled state.
    pub fn register(&mut self, descriptor: CapabilityDescriptor) {
        self.enabled.insert(descriptor.id);
        self.descriptors.insert(descriptor.id, descriptor);
    }

    /// Returns the full descriptor for Stage C loading, if active and trusted.
    pub fn resolve(&self, id: CapabilityId) -> Result<CapabilityDescriptor> {
        let descriptor = self.descriptors.get(&id).ok_or_else(|| {
            OmegaError::new(
                "capability.not_found",
                ErrorCategory::NotFound,
                Retryability::Never,
                "capability is not registered",
            )
        })?;
        if !self.is_available(id) {
            return Err(OmegaError::new(
                "capability.inactive",
                ErrorCategory::Policy,
                Retryability::AfterUserAction,
                "capability is disabled, revoked or quarantined",
            ));
        }
        Ok(descriptor.clone())
    }

    /// Returns true when a capability may be loaded or executed.
    pub fn is_available(&self, id: CapabilityId) -> bool {
        self.enabled.contains(&id)
            && !self.quarantined.contains(&id)
            && self
                .descriptors
                .get(&id)
                .is_some_and(|descriptor| descriptor.lifecycle == LifecycleStatus::Active)
    }

    /// Deactivates a capability without deleting its descriptor.
    pub fn deactivate(&mut self, id: CapabilityId) {
        self.enabled.remove(&id);
    }

    /// Revokes a capability, preventing future activation.
    pub fn revoke(&mut self, id: CapabilityId) {
        self.enabled.remove(&id);
        if let Some(descriptor) = self.descriptors.get_mut(&id) {
            descriptor.lifecycle = LifecycleStatus::Revoked;
        }
    }

    /// Quarantines a capability pending review.
    pub fn quarantine(&mut self, id: CapabilityId) {
        self.quarantined.insert(id);
    }

    /// Marks a capability deprecated while keeping it available.
    pub fn deprecate(&mut self, id: CapabilityId) {
        if let Some(descriptor) = self.descriptors.get_mut(&id) {
            descriptor.lifecycle = LifecycleStatus::Deprecated;
        }
    }

    /// Returns deterministic metadata hits (Stage B), never full schemas.
    pub fn discover(&self, query: &DiscoveryQuery) -> Vec<CapabilityMetadata> {
        let needle = query.text.as_deref().unwrap_or("").to_ascii_lowercase();
        let mut hits: Vec<CapabilityMetadata> = self
            .descriptors
            .values()
            .filter(|descriptor| self.is_available(descriptor.id))
            .filter(|descriptor| {
                query
                    .category
                    .is_none_or(|category| descriptor.category == category)
            })
            .filter(|descriptor| {
                descriptor.required_permissions.iter().all(|permission| {
                    query.available_permissions.contains(permission)
                        || descriptor.required_permissions.is_empty()
                })
            })
            .map(|descriptor| {
                let mut score = 0u32;
                if !needle.is_empty() {
                    if descriptor.id.to_string() == needle {
                        score += 1_000;
                    }
                    let name = descriptor.name.to_ascii_lowercase();
                    if name == needle {
                        score += 200;
                    } else if name.contains(&needle) {
                        score += 100;
                    }
                    score += 50
                        * descriptor
                            .keywords
                            .iter()
                            .filter(|keyword| keyword.to_ascii_lowercase().contains(&needle))
                            .count() as u32;
                }
                if query.category.is_some() {
                    score += 20;
                }
                score += descriptor.success_count.min(10) as u32;
                CapabilityMetadata {
                    id: descriptor.id,
                    name: descriptor.name.clone(),
                    description: descriptor.description.clone(),
                    category: descriptor.category,
                    required_permissions: descriptor.required_permissions.clone(),
                    score,
                }
            })
            .filter(|hit| needle.is_empty() || hit.score > 0)
            .collect();
        hits.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        let limit = query.limit.max(1);
        hits.truncate(limit);
        hits
    }

    /// Returns a gap when discovery finds no suitable capability.
    pub fn discover_or_gap(
        &self,
        query: &DiscoveryQuery,
    ) -> std::result::Result<Vec<CapabilityMetadata>, CapabilityGap> {
        let hits = self.discover(query);
        if hits.is_empty() {
            let reason = if query
                .available_permissions
                .contains(&PermissionScope::WorkspaceWrite)
            {
                GapReason::MissingCapability
            } else {
                GapReason::PermissionDenial
            };
            return Err(CapabilityGap {
                requirement: query
                    .text
                    .clone()
                    .unwrap_or_else(|| "any capability".to_owned()),
                reason,
                evidence: format!("searched {} active capabilities", self.descriptors.len()),
                searched: self.descriptors.len() as u32,
            });
        }
        Ok(hits)
    }

    /// Resolves dependencies in order and rejects cycles.
    pub fn dependency_order(&self, ids: &[CapabilityId]) -> Result<Vec<CapabilityId>> {
        let mut ordered = Vec::new();
        let mut visiting = HashSet::new();
        let mut visited = HashSet::new();
        for id in ids {
            self.visit(*id, &mut visiting, &mut visited, &mut ordered)?;
        }
        Ok(ordered)
    }

    fn visit(
        &self,
        id: CapabilityId,
        visiting: &mut HashSet<CapabilityId>,
        visited: &mut HashSet<CapabilityId>,
        ordered: &mut Vec<CapabilityId>,
    ) -> Result<()> {
        if visited.contains(&id) {
            return Ok(());
        }
        if !visiting.insert(id) {
            return Err(OmegaError::new(
                "capability.dependency_cycle",
                ErrorCategory::Validation,
                Retryability::Never,
                "capability dependency graph contains a cycle",
            )
            .with_context("id", SafeValue::Text(id.to_string())));
        }
        let descriptor = self.descriptors.get(&id).ok_or_else(|| {
            OmegaError::new(
                "capability.not_found",
                ErrorCategory::NotFound,
                Retryability::Never,
                "capability dependency is not registered",
            )
        })?;
        for dependency in &descriptor.dependencies {
            self.visit(*dependency, visiting, visited, ordered)?;
        }
        visiting.remove(&id);
        visited.insert(id);
        ordered.push(id);
        Ok(())
    }

    /// Returns the number of registered descriptors.
    pub fn len(&self) -> usize {
        self.descriptors.len()
    }

    /// Returns true when no capabilities are registered.
    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(id: CapabilityId, name: &str, keywords: &[&str]) -> CapabilityDescriptor {
        let mut item = CapabilityDescriptor::new(id, name, name, CapabilityCategory::Tool);
        item.keywords = keywords.iter().map(|value| (*value).to_owned()).collect();
        item
    }

    #[test]
    fn discovery_is_deterministic_and_metadata_only() {
        let mut registry = CapabilityRegistry::new();
        let first = CapabilityId::new();
        let second = CapabilityId::new();
        registry.register(descriptor(first, "file.read", &["read", "file"]));
        registry.register(descriptor(second, "file.search", &["search", "file"]));
        let query = DiscoveryQuery {
            text: Some("file".to_owned()),
            limit: 10,
            ..Default::default()
        };
        let hits = registry.discover(&query);
        assert_eq!(hits.len(), 2);
        assert!(hits.windows(2).all(|pair| pair[0].score >= pair[1].score));
        assert_eq!(registry.discover(&query), hits);
    }

    #[test]
    fn discovery_respects_lifecycle() {
        let mut registry = CapabilityRegistry::new();
        let id = CapabilityId::new();
        registry.register(descriptor(id, "file.read", &["file"]));
        registry.quarantine(id);
        assert!(registry.discover(&DiscoveryQuery::default()).is_empty());
        assert!(registry.resolve(id).is_err());
    }

    #[test]
    fn dependencies_are_ordered_and_cycles_rejected() {
        let mut registry = CapabilityRegistry::new();
        let a = CapabilityId::new();
        let b = CapabilityId::new();
        let mut first = descriptor(a, "a", &[]);
        first.dependencies = vec![b];
        registry.register(first);
        registry.register(descriptor(b, "b", &[]));
        assert_eq!(registry.dependency_order(&[a]).expect("order"), vec![b, a]);

        let mut cyclic = descriptor(a, "a", &[]);
        cyclic.dependencies = vec![a];
        registry.register(cyclic);
        assert_eq!(
            registry.dependency_order(&[a]).expect_err("cycle").code(),
            "capability.dependency_cycle"
        );
    }

    #[test]
    fn gap_classifies_permission_denial_separately() {
        let registry = CapabilityRegistry::new();
        let gap = registry
            .discover_or_gap(&DiscoveryQuery {
                text: Some("write".to_owned()),
                ..Default::default()
            })
            .expect_err("gap");
        assert_eq!(gap.reason, GapReason::PermissionDenial);
    }
}
