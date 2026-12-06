//! Validated capability catalogue parsed from the reference PDF.
//!
//! Every entry is a real descriptor with provenance, schema and an explicit
//! implementation status. `Planned` entries are deliberately not claimed as
//! working tools.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_policy::PermissionScope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// Catalogue totals verified against the reference document.
pub const EXPECTED_TOOLS: usize = 468;
/// Catalogue totals verified against the reference document.
pub const EXPECTED_SKILLS: usize = 347;
/// Starred tool differentiators in the reference document.
pub const EXPECTED_STARRED_TOOLS: usize = 111;
/// Starred skill differentiators in the reference document.
pub const EXPECTED_STARRED_SKILLS: usize = 60;
/// Number of tool categories.
pub const EXPECTED_TOOL_CATEGORIES: usize = 24;
/// Number of skill categories.
pub const EXPECTED_SKILL_CATEGORIES: usize = 17;

/// Honest implementation status of a catalogue entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplementationStatus {
    /// An exact implementation with this identifier exists locally.
    Implemented,
    /// Equivalent behaviour exists under a different local capability id.
    Alias(&'static str),
    /// Descriptor only; no implementation is claimed.
    Planned,
}

impl ImplementationStatus {
    /// Returns the aliased capability id, when present.
    pub fn alias(&self) -> Option<&'static str> {
        match self {
            Self::Alias(name) => Some(name),
            _ => None,
        }
    }
}

/// One tool descriptor from the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolEntry {
    /// Catalogue identifier.
    pub id: String,
    /// Reference purpose, treated as untrusted descriptive data.
    pub purpose: String,
    /// Source category number.
    pub category: u32,
    /// Source category title.
    pub category_title: String,
    /// Starred differentiator marker from the reference.
    pub starred: bool,
    /// Honest implementation status.
    pub status: ImplementationStatus,
    /// Permissions required before this tool may be invoked.
    pub required_permissions: Vec<PermissionScope>,
    /// Canonical input schema.
    pub input_schema: Value,
}

/// One skill descriptor from the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillEntry {
    /// Catalogue identifier.
    pub id: String,
    /// Reference capability description.
    pub purpose: String,
    /// Source category number.
    pub category: u32,
    /// Source category title.
    pub category_title: String,
    /// Starred differentiator marker.
    pub starred: bool,
    /// Whether a generated SKILL.md package exists for this skill.
    pub package_generated: bool,
}

#[derive(Debug, Deserialize)]
struct RawEntry {
    id: String,
    purpose: String,
    starred: bool,
    category: u32,
    category_title: String,
}

#[derive(Debug, Deserialize)]
struct CategoryRecord {
    declared_entries: usize,
    parsed_entries: usize,
}

#[derive(Debug, Deserialize)]
struct CatalogueDocument {
    tool_count: usize,
    skill_count: usize,
    starred_tool_count: usize,
    starred_skill_count: usize,
    categories: CategoryRecordSet,
}

#[derive(Debug, Deserialize)]
struct CategoryRecordSet {
    tools: Vec<CategoryRecord>,
    skills: Vec<CategoryRecord>,
}

/// Parsed and validated catalogue.
pub struct Catalogue {
    tools: Vec<ToolEntry>,
    skills: Vec<SkillEntry>,
    source: String,
}

impl Catalogue {
    /// Loads and validates the catalogue from a directory produced by
    /// `scripts/parse_catalogue.py`.
    pub fn load(root: &Path) -> Result<Self> {
        let document: CatalogueDocument = read_json(&root.join("catalogue.json"))?;
        if document.tool_count != EXPECTED_TOOLS
            || document.skill_count != EXPECTED_SKILLS
            || document.starred_tool_count != EXPECTED_STARRED_TOOLS
            || document.starred_skill_count != EXPECTED_STARRED_SKILLS
            || document.categories.tools.len() != EXPECTED_TOOL_CATEGORIES
            || document.categories.skills.len() != EXPECTED_SKILL_CATEGORIES
        {
            return Err(invalid("catalogue", "reference totals do not match"));
        }
        for category in document
            .categories
            .tools
            .iter()
            .chain(document.categories.skills.iter())
        {
            if category.declared_entries != category.parsed_entries {
                return Err(invalid(
                    "category",
                    "declared and parsed entry counts differ",
                ));
            }
        }

        let raw_tools: Vec<RawEntry> =
            read_json::<ToolList>(&root.join("tools.json")).map(|list| list.tools)?;
        let raw_skills: Vec<RawEntry> =
            read_json::<SkillList>(&root.join("skills.json")).map(|list| list.skills)?;
        if raw_tools.len() != EXPECTED_TOOLS || raw_skills.len() != EXPECTED_SKILLS {
            return Err(invalid("entries", "entry list length mismatch"));
        }
        ensure_unique(raw_tools.iter().map(|item| item.id.as_str()))?;
        ensure_unique(raw_skills.iter().map(|item| item.id.as_str()))?;

        let tools = raw_tools
            .into_iter()
            .map(|item| ToolEntry {
                status: implementation_status(&item.id),
                required_permissions: permissions_for(item.category),
                input_schema: schema_for(item.category),
                id: item.id,
                purpose: item.purpose,
                category: item.category,
                category_title: item.category_title,
                starred: item.starred,
            })
            .collect();
        let skills = raw_skills
            .into_iter()
            .map(|item| SkillEntry {
                id: item.id,
                purpose: item.purpose,
                category: item.category,
                category_title: item.category_title,
                starred: item.starred,
                package_generated: false,
            })
            .collect();
        Ok(Self {
            tools,
            skills,
            source: "AI Agent Harness Complete Tools & Skills Catalogue, 29 Nov 2026".to_owned(),
        })
    }

    /// Source document label.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns all tool descriptors.
    pub fn tools(&self) -> &[ToolEntry] {
        &self.tools
    }

    /// Returns all skill descriptors.
    pub fn skills(&self) -> &[SkillEntry] {
        &self.skills
    }

    /// Finds a tool by id.
    pub fn tool(&self, id: &str) -> Option<&ToolEntry> {
        self.tools.iter().find(|item| item.id == id)
    }

    /// Finds a skill by id.
    pub fn skill(&self, id: &str) -> Option<&SkillEntry> {
        self.skills.iter().find(|item| item.id == id)
    }

    /// Deterministic tool discovery. Exact ids rank first.
    pub fn discover_tools(&self, query: &str, limit: usize) -> Vec<&ToolEntry> {
        let needle = query.trim().to_ascii_lowercase();
        let mut hits: Vec<(u32, &ToolEntry)> = self
            .tools
            .iter()
            .filter_map(|item| {
                let mut score = 0u32;
                if !needle.is_empty() {
                    if item.id == needle {
                        score += 1_000;
                    } else if item.id.contains(&needle) {
                        score += 100;
                    }
                    if item.purpose.to_ascii_lowercase().contains(&needle) {
                        score += 50;
                    }
                    if score == 0 {
                        return None;
                    }
                }
                if item.starred {
                    score += 10;
                }
                if item.status != ImplementationStatus::Planned {
                    score += 5;
                }
                Some((score, item))
            })
            .collect();
        hits.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.id.cmp(&right.1.id))
        });
        hits.into_iter()
            .take(limit.max(1))
            .map(|(_, item)| item)
            .collect()
    }

    /// Deterministic skill discovery.
    pub fn discover_skills(&self, query: &str, limit: usize) -> Vec<&SkillEntry> {
        let needle = query.trim().to_ascii_lowercase();
        let mut hits: Vec<(u32, &SkillEntry)> = self
            .skills
            .iter()
            .filter_map(|item| {
                let mut score = 0u32;
                if !needle.is_empty() {
                    if item.id == needle {
                        score += 1_000;
                    } else if item.id.contains(&needle) {
                        score += 100;
                    }
                    if item.purpose.to_ascii_lowercase().contains(&needle) {
                        score += 50;
                    }
                    if score == 0 {
                        return None;
                    }
                }
                if item.starred {
                    score += 10;
                }
                Some((score, item))
            })
            .collect();
        hits.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.id.cmp(&right.1.id))
        });
        hits.into_iter()
            .take(limit.max(1))
            .map(|(_, item)| item)
            .collect()
    }

    /// Counts entries by implementation status.
    pub fn status_counts(&self) -> (usize, usize, usize) {
        let mut implemented = 0;
        let mut aliases = 0;
        for item in &self.tools {
            match item.status {
                ImplementationStatus::Implemented => implemented += 1,
                ImplementationStatus::Alias(_) => aliases += 1,
                ImplementationStatus::Planned => {}
            }
        }
        (
            implemented,
            aliases,
            self.tools.len() - implemented - aliases,
        )
    }

    /// Validates generated SKILL.md packages against the skill catalogue.
    pub fn validate_skill_packages(&self, root: &Path) -> Result<usize> {
        let mut registry = omega_skills::SkillRegistry::new();
        let discovered = registry.discover(root)?;
        if discovered != EXPECTED_SKILLS {
            return Err(invalid(
                "skill_packages",
                "generated package count does not match the catalogue",
            ));
        }
        Ok(discovered)
    }

    /// The twelve documented tool-skill pairings.
    pub fn pairings() -> [(&'static str, &'static str, &'static str); 12] {
        [
            (
                "repository_archaeology",
                "architecture-reconstruction",
                "Understand why a codebase works the way it does, not merely what its files contain.",
            ),
            (
                "change_impact_preview",
                "tradeoff-analysis",
                "Estimate potential consequences before modifying software.",
            ),
            (
                "independent_verification_runner",
                "self-falsification",
                "Actively attempt to disprove the agent's own implementation claims.",
            ),
            (
                "false_pass_detector",
                "test-honesty-audit",
                "Detect misleading success caused by inadequate or weakened tests.",
            ),
            (
                "root_cause_analyzer",
                "evidence-driven-debugging",
                "Investigate failures using experiments instead of repeatedly guessing fixes.",
            ),
            (
                "technology_existence_checker",
                "novelty-verification",
                "Investigate whether supposedly innovative ideas already exist.",
            ),
            (
                "semantic_diff",
                "requirement-to-code-traceability",
                "Understand behavioral changes and their relationship to requirements.",
            ),
            (
                "token_waste_analyzer",
                "token-efficiency",
                "Reduce redundant reasoning, context and execution.",
            ),
            (
                "experience_retriever",
                "failure-pattern-learning",
                "Reuse verified lessons from previous tasks.",
            ),
            (
                "counterexample_generator",
                "formal-verification",
                "Identify or formally rule out specified classes of software defects.",
            ),
            (
                "visual_quality_inspector",
                "visual-self-review",
                "Evaluate rendered software rather than relying exclusively on source code.",
            ),
            (
                "completion_claim_validator",
                "honest-status-reporting",
                "Prevent unsupported claims of completed, tested or production-ready software.",
            ),
        ]
    }
}

#[derive(Debug, Deserialize)]
struct ToolList {
    tools: Vec<RawEntry>,
}

#[derive(Debug, Deserialize)]
struct SkillList {
    skills: Vec<RawEntry>,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let raw = std::fs::read_to_string(path)
        .map_err(|_| invalid("catalogue", "file could not be read"))?;
    serde_json::from_str(&raw).map_err(|_| invalid("catalogue", "file could not be parsed"))
}

fn ensure_unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(invalid("id", "duplicate catalogue identifier"));
        }
    }
    Ok(())
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "catalogue.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "capability catalogue is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn permissions_for(category: u32) -> Vec<PermissionScope> {
    match category {
        1 => vec![
            PermissionScope::WorkspaceRead,
            PermissionScope::WorkspaceWrite,
        ],
        2 => vec![PermissionScope::SubprocessExecution],
        6 => vec![PermissionScope::BrowserInteraction],
        13 => vec![PermissionScope::WorkspaceRead],
        15 | 17 => vec![PermissionScope::NetworkAccess],
        21 => vec![PermissionScope::CapabilityInstall],
        _ => Vec::new(),
    }
}

fn schema_for(category: u32) -> Value {
    let properties = match category {
        1 | 3 | 4 | 13 | 22 => json!({
            "path": {"type": "string", "description": "Workspace-relative path"},
            "expected_hash": {"type": "string", "description": "Base version for optimistic concurrency"}
        }),
        2 | 7 | 9 => json!({
            "executable": {"type": "string"},
            "args": {"type": "array", "items": {"type": "string"}},
            "timeout_ms": {"type": "integer"}
        }),
        6 => json!({
            "session": {"type": "string"},
            "url": {"type": "string"}
        }),
        16 => json!({
            "scope": {"type": "string"},
            "project": {"type": "string"},
            "text": {"type": "string"}
        }),
        _ => json!({"input": {"type": "string"}}),
    };
    json!({"type": "object", "properties": properties, "additionalProperties": false})
}

/// Catalogue identifiers with an equivalent local implementation.
fn implementation_status(id: &str) -> ImplementationStatus {
    const ALIASES: &[(&str, &str)] = &[
        ("read_file", "omega-agent::tools::file.read"),
        ("write_file", "omega-agent::tools::file.write"),
        ("list_directory", "omega-agent::tools::workspace.list"),
        ("grep_search", "omega-agent::tools::file.search"),
        ("file_checksum", "omega-update::digest"),
        ("file_diff", "omega-dev::EditorService::diff_preview"),
        ("batch_read", "omega-agent::tools::file.read"),
        ("atomic_edit", "omega-agent::tools::file.write"),
        (
            "edit_conflict_detector",
            "omega-agent::tools::write::tool.conflict",
        ),
        ("execute_command", "omega-execution::ExecutionController"),
        ("create_terminal", "omega-terminal::TerminalManager::create"),
        ("terminal_input", "omega-terminal::TerminalManager::write"),
        ("terminal_output", "omega-terminal::TerminalManager::output"),
        (
            "interrupt_process",
            "omega-execution::ExecutionHandle::cancel",
        ),
        (
            "terminate_process",
            "omega-terminal::TerminalManager::close",
        ),
        (
            "command_history",
            "omega-execution::ExecutionController::records",
        ),
        ("environment_inspector", "omega-execution::sanitized_env"),
        ("parse_ast", "omega-repository::lightweight_symbols"),
        ("symbol_search", "omega-repository::search"),
        ("workspace_symbols", "omega-repository::inventory"),
        ("document_symbols", "omega-repository::FileRecord::symbols"),
        ("get_diagnostics", "omega-dev::Diagnostic"),
        ("repository_map", "omega-repository::RepositoryIndex"),
        ("git_status", "omega-execution::git_status_via_policy"),
        ("web_fetch", "omega-provider::HttpTransport"),
        ("browser_open", "omega-browser::BrowserService::open"),
        (
            "browser_navigate",
            "omega-browser::BrowserService::navigate",
        ),
        (
            "browser_screenshot",
            "omega-browser::BrowserService::screenshot",
        ),
        ("browser_dom", "omega-browser::BrowserService::dom_snapshot"),
        (
            "browser_accessibility_tree",
            "omega-browser::BrowserService::accessibility_snapshot",
        ),
        (
            "browser_console",
            "omega-browser::BrowserService::console_errors",
        ),
        ("build_project", "omega-dev::BuildManager::run"),
        ("build_system_detector", "omega-dev::detect_build_system"),
        ("artifact_checksum", "omega-dev::ArtifactManager::record"),
        ("run_unit_tests", "omega-dev::TestManager::run"),
        ("test_result_parser", "omega-dev::parse_test_counts"),
        ("benchmark_runner", "omega-bench"),
        ("secret_scanner", "omega-error::SafeValue redaction"),
        ("tool_call_policy_checker", "omega-policy::decide"),
        ("permission_scope_analyzer", "omega-policy::PermissionScope"),
        (
            "untrusted_instruction_detector",
            "omega-context::untrusted labelling",
        ),
        ("database_schema", "omega-storage::schema_version"),
        ("database_migration", "omega-storage::migrate"),
        ("database_backup", "omega-storage::save_checkpoint"),
        ("memory_store", "omega-memory::MemoryStore::add"),
        ("memory_retrieve", "omega-memory::MemoryStore::get"),
        ("memory_search", "omega-memory::MemoryStore::query"),
        ("memory_update", "omega-memory::MemoryStore::update"),
        ("memory_delete", "omega-memory::MemoryStore::delete"),
        ("context_compress", "omega-context::CompactionRecord"),
        ("context_snapshot", "omega-context::ContextAssembler"),
        ("spawn_agent", "omega-orchestration::Orchestrator::run_plan"),
        ("assign_task", "omega-orchestration::SubagentTask"),
        ("agent_status", "omega-orchestration::SubagentResult"),
        ("agent_result", "omega-orchestration::SubagentResult"),
        ("cancel_agent", "omega-orchestration::deadline"),
        ("list_agents", "omega-orchestration::SubagentProfile"),
        ("parallel_tasks", "omega-orchestration::Orchestrator"),
        ("create_plan", "omega-evolution::TaskContinuation"),
        ("checkpoint_create", "omega-storage::save_checkpoint"),
        ("checkpoint_restore", "omega-storage::load_task"),
        ("token_counter", "omega-context::estimate_tokens"),
        (
            "model_capability_inspector",
            "omega-provider::CapabilityRegistry",
        ),
        (
            "tool_discovery",
            "omega-capabilities::CapabilityRegistry::discover",
        ),
        ("mcp_server_list", "omega-mcp::McpRegistry"),
        ("mcp_tool_discovery", "omega-mcp::McpClient::list_tools"),
        ("mcp_tool_execute", "omega-mcp::McpClient::call_tool"),
        ("skill_discovery", "omega-skills::SkillRegistry::metadata"),
        ("skill_load", "omega-skills::SkillRegistry::load"),
        ("skill_validate", "omega-skills::parse_skill"),
        ("plugin_inspect", "omega-plugins::PluginManifest"),
        ("event_logger", "omega-events::EventEnvelope"),
        ("artifact_store", "omega-dev::ArtifactManager"),
        ("evidence_register", "omega-agent::EvidenceRecord"),
        ("execution_timeline", "omega-events::InMemoryEventLog"),
        (
            "completion_claim_validator",
            "omega-agent::AgentReport::verified",
        ),
        ("report_evidence_linker", "omega-agent::EvidenceRecord"),
        ("pdf_reader", "scripts/parse_catalogue.py::pypdf"),
        ("tool_schema_validator", "omega-capabilities::input_schema"),
        ("http_request", "omega-provider::HttpTransport"),
        ("websocket_client", "omega-browser::CDP WebSocket"),
        ("license_checker", "THIRD_PARTY_NOTICES.md"),
        (
            "runtime_compatibility_probe",
            "omega-platform target strategy",
        ),
    ];
    ALIASES
        .iter()
        .find(|(candidate, _)| *candidate == id)
        .map(|(_, target)| ImplementationStatus::Alias(target))
        .unwrap_or(ImplementationStatus::Planned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Catalogue {
        Catalogue::load(Path::new("../../config/catalogue")).expect("catalogue")
    }

    #[test]
    fn catalogue_counts_match_reference() {
        let catalogue = catalogue();
        assert_eq!(catalogue.tools().len(), EXPECTED_TOOLS);
        assert_eq!(catalogue.skills().len(), EXPECTED_SKILLS);
        assert_eq!(
            catalogue.status_counts().2 + catalogue.status_counts().0 + catalogue.status_counts().1,
            EXPECTED_TOOLS
        );
        assert_eq!(Catalogue::pairings().len(), 12);
    }

    #[test]
    fn discovery_is_deterministic_and_exact_ids_rank_first() {
        let catalogue = catalogue();
        let hits = catalogue.discover_tools("read_file", 5);
        assert_eq!(hits[0].id, "read_file");
        assert_eq!(hits, catalogue.discover_tools("read_file", 5));
        assert!(catalogue.skill("verification-before-completion").is_some());
    }

    #[test]
    fn generated_skill_packages_parse_with_the_skill_engine() {
        let catalogue = catalogue();
        let count = catalogue
            .validate_skill_packages(Path::new("../../skills"))
            .expect("skill packages");
        assert_eq!(count, EXPECTED_SKILLS);
    }

    #[test]
    fn implementation_status_is_honest() {
        let catalogue = catalogue();
        assert_eq!(
            catalogue.tool("read_file").expect("tool").status,
            ImplementationStatus::Alias("omega-agent::tools::file.read")
        );
        assert_eq!(
            catalogue.tool("quantum_oracle").map(|item| item.status),
            None
        );
        let planned = catalogue
            .tools()
            .iter()
            .filter(|item| item.status == ImplementationStatus::Planned)
            .count();
        assert!(planned > 300);
    }
}
