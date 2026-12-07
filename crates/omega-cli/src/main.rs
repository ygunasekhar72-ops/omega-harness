//! OMEGA command-line interface. Minimal, usable surface for Phase 01.

use clap::{Parser, Subcommand};
use omega_adapters::{AdapterExecutor, AdapterRequest};
use omega_agent::{
    AgentMode, AgentRuntime, HarnessOverlay,
    fixture_model::FixtureModel,
    model_client::ProviderModelClient,
    task::{AgentTask, ContextBudget},
    tools::ToolRegistry,
};
use omega_browser::{BrowserRequest, BrowserService};
use omega_capabilities::{CapabilityDescriptor, CapabilityRegistry, DiscoveryQuery};
use omega_catalogue::Catalogue;
use omega_config::OmegaConfig;
use omega_context::{ContextAssembler, ContextFragment};
use omega_dev::{ArtifactManager, BuildManager, CommandPlan, EditorService, TestManager};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use omega_events::EventEnvelope;
use omega_evolution::{
    AgentProposalApi, GovernanceConfig, ImprovementLevel, ImprovementProposal, ProposalState,
    ProposalStore, TrustedProposalApi,
};
use omega_execution::{ExecutionController, ExecutionRequest};
use omega_mcp::McpRegistry;
use omega_memory::{
    MemoryCategory, MemoryQuery as MemoryFilter, MemoryRecord, MemoryScope, MemoryStore,
    Verification,
};
use omega_orchestration::{
    Orchestrator, SubagentProfile, SubagentResult, SubagentRunner, SubagentTask,
};
use omega_plugins::PluginManifest;
use omega_policy::{AuthorizationRequest, Decision, Origin, PermissionScope, Policy, PolicyFile};
use omega_protocol::{LocalProtocolServer, RequestEnvelope};
use omega_provider::capabilities::{
    CapabilityAssertion, CapabilityProfile, CapabilitySource, ModelCapabilities,
    RequiredCapability, require_capability,
};
use omega_recursion::{
    HarnessPatch, HarnessSnapshot, ImprovementLibrary, Ledger, Lesson, ProbeOutcome, Surface,
};
use omega_repository::{IndexLimits, RepositoryIndex};
use omega_runtime::Runtime;
use omega_skills::SkillRegistry;
use omega_storage::Database;
use omega_terminal::{TerminalManager, TerminalRequest};
use omega_toolkit::{ToolExecutor, ToolOutput, ToolRequest, permit_for, required_scope};
use omega_toolkit_async::{AsyncToolExecutor, AsyncToolRequest};
use omega_tui::{ClaymorphismTheme, DashboardState, render};
use omega_types::{
    AgentId, BrowserSessionId, CandidateId, ImprovementId, ModelId, ProjectId, ProviderId, TaskId,
    UserSessionId,
};
use omega_update::{ReleaseStore, TrustedReleaseGate, ValidationEvidence};
use serde_json::{Value, json};
use sha2::Digest;
use std::str::FromStr;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Local-first AI software engineering harness.
#[derive(Debug, Parser)]
#[command(name = "omega", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show build and configuration status.
    Status {
        /// Optional user-authored config file. Defaults are reported honestly.
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Validate a JSON configuration file.
    ConfigValidate {
        /// Path to the configuration file.
        #[arg(long)]
        path: PathBuf,
    },
    /// Create and migrate a local database.
    DbInit {
        /// Path to the SQLite database file.
        #[arg(long)]
        path: PathBuf,
    },
    /// List stored events.
    EventList {
        /// Path to the SQLite database file.
        #[arg(long)]
        path: PathBuf,
        /// Maximum number of events to show.
        #[arg(long, default_value_t = 20)]
        limit: u64,
    },
    /// Run an authorized non-interactive process.
    Exec {
        /// Path to the policy file granting this executable.
        #[arg(long)]
        policy: PathBuf,
        /// Exact executable path.
        #[arg(long)]
        program: PathBuf,
        /// Structured arguments; may be repeated.
        #[arg(long)]
        arg: Vec<String>,
        /// Timeout in milliseconds.
        #[arg(long, default_value_t = 5000)]
        timeout_ms: u64,
        /// Maximum bytes retained per output stream.
        #[arg(long, default_value_t = 65536)]
        output_budget: u64,
    },
    /// Run a short terminal smoke test through PTY/ConPTY.
    TerminalDemo {
        /// Path to the policy file granting this program.
        #[arg(long)]
        policy: PathBuf,
        /// Exact program path.
        #[arg(long)]
        program: PathBuf,
        /// Structured arguments; may be repeated.
        #[arg(long)]
        arg: Vec<String>,
    },
    /// Execute a bounded parallel subagent plan against a live model.
    SubagentsRun {
        /// Workspace root for all subagents.
        #[arg(long)]
        workspace: PathBuf,
        /// JSON file: [{"objective":"...","profile":"explorer|reviewer|verifier|worker","dependencies":[0]}]
        #[arg(long)]
        tasks_file: PathBuf,
        /// Endpoint base URL.
        #[arg(long)]
        base_url: String,
        /// Provider-facing model name.
        #[arg(long)]
        model: String,
        /// File holding the credential.
        #[arg(long)]
        key_file: PathBuf,
        /// Maximum concurrent subagents.
        #[arg(long, default_value_t = 3)]
        max_concurrent: usize,
    },
    /// Run one bounded Propose-Probe-Compose harness recursion against a live model.
    HarnessRecursion {
        /// Harness root containing editable surface files.
        #[arg(long)]
        root: PathBuf,
        /// Workspace root for tool execution.
        #[arg(long)]
        workspace: PathBuf,
        /// Task used for both baseline and candidate probes.
        #[arg(long)]
        task: String,
        /// Endpoint base URL.
        #[arg(long)]
        base_url: String,
        /// Provider-facing model name.
        #[arg(long)]
        model: String,
        /// File holding the credential (never printed).
        #[arg(long)]
        key_file: PathBuf,
        /// Surface to patch, e.g. tool_guidance.
        #[arg(long)]
        surface: String,
        /// Surface-relative path to patch.
        #[arg(long)]
        patch_path: String,
        /// File containing candidate content.
        #[arg(long)]
        patch_file: PathBuf,
        /// Ledger path.
        #[arg(long)]
        ledger: PathBuf,
        /// Improvement library path.
        #[arg(long)]
        library: PathBuf,
    },
    /// Run the reproducible evaluation suite with fixture-backed scenarios.
    Evaluate {
        /// Only run this scenario id.
        #[arg(long)]
        scenario: Option<String>,
    },
    /// Run bounded health checks and print a status snapshot.
    Health {
        /// Environment variable checked for credential presence only.
        #[arg(long, default_value = "OMEGA_PROVIDER_KEY")]
        credential_env: String,
    },
    /// Run the real agent loop against a live OpenAI-compatible provider.
    AgentLive {
        /// Workspace root containing the files to inspect.
        #[arg(long)]
        workspace: PathBuf,
        /// Policy file granting workspace read and tool ids.
        #[arg(long)]
        policy: PathBuf,
        /// Path to the local state database.
        #[arg(long)]
        db: PathBuf,
        /// OpenAI-compatible API base URL.
        #[arg(long)]
        base_url: String,
        /// Provider-facing model name, for example stepfun-ai/step-5-preview.
        #[arg(long)]
        model: String,
        /// User objective for this run.
        #[arg(long)]
        task: String,
        /// Environment variable holding the credential.
        #[arg(long, default_value = "OMEGA_PROVIDER_KEY")]
        credential_env: String,
        /// Explicit provenance for the tool-calling capability.
        /// Tool calls are blocked unless the user declares or measures them.
        #[arg(long, default_value = "unknown")]
        tool_calling_source: String,
        /// Maximum agent turns.
        #[arg(long, default_value_t = 8)]
        max_turns: u32,
        /// Operating mode: chat, research, planning, development, review, debugging, verification.
        #[arg(long, default_value = "development")]
        mode: String,
    },
    /// Run a deterministic agent demo using a local model fixture.
    AgentDemo {
        /// Workspace root containing the files to inspect.
        #[arg(long)]
        workspace: PathBuf,
        /// Policy file granting workspace read and tool ids.
        #[arg(long)]
        policy: PathBuf,
        /// JSON file containing canonical model responses to replay.
        #[arg(long)]
        fixture: PathBuf,
        /// User objective for this run.
        #[arg(long)]
        task: String,
        /// Path to the local state database.
        #[arg(long)]
        db: PathBuf,
        /// Explicit acceptance requirement; may be repeated.
        #[arg(long)]
        requirement: Vec<String>,
        /// Operating mode.
        #[arg(long, default_value = "development")]
        mode: String,
    },
    /// Execute one catalogue tool through the unified toolkit.
    ToolRun {
        /// Catalogue tool identifier.
        #[arg(long)]
        id: String,
        /// Structured JSON arguments.
        #[arg(long, default_value = "{}")]
        args: String,
        /// Optional file containing JSON arguments, preferred on shells that mangle quotes.
        #[arg(long)]
        args_file: Option<PathBuf>,
        /// Workspace root.
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
    },
    /// Execute one container/service adapter tool.
    ToolAdapterRun {
        /// Catalogue tool id.
        #[arg(long)]
        id: String,
        /// Structured JSON arguments.
        #[arg(long, default_value = "{}")]
        args: String,
        /// Optional file containing JSON arguments.
        #[arg(long)]
        args_file: Option<PathBuf>,
        /// Exact Docker executable path.
        #[arg(long)]
        docker: PathBuf,
        /// Exact Git executable path. Defaults to `git` from PATH.
        #[arg(long, default_value = "git")]
        git: PathBuf,
        /// Exact Cargo executable path. Defaults to `cargo` from PATH.
        #[arg(long, default_value = "cargo")]
        cargo: PathBuf,
    },
    /// Execute one async browser/debugger/profiler tool through CDP.
    ToolAsyncRun {
        /// Catalogue tool id.
        #[arg(long)]
        id: String,
        /// Structured JSON arguments.
        #[arg(long, default_value = "{}")]
        args: String,
        /// Optional file containing JSON arguments.
        #[arg(long)]
        args_file: Option<PathBuf>,
        /// Browser executable path.
        #[arg(long)]
        program: PathBuf,
    },
    /// Audit how many catalogue tools have working local handlers.
    ToolAudit {
        /// Optional workspace root; an isolated temporary workspace is used by default.
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Print the ids that still require external integrations.
        #[arg(long)]
        list_remaining: bool,
    },
    /// Live provider check; requires the credential to be set in the environment.
    ProviderLive {
        /// Provider family: openai or anthropic.
        #[arg(long)]
        provider: String,
        /// API base URL, for example https://api.openai.com/v1.
        #[arg(long)]
        base_url: String,
        /// Provider model name.
        #[arg(long)]
        model: String,
        /// Prompt to send.
        #[arg(long)]
        prompt: String,
        /// Environment variable holding the credential reference.
        #[arg(long, default_value = "OMEGA_PROVIDER_KEY")]
        credential_env: String,
    },
    /// Stage a candidate workspace for governed improvement validation.
    CandidateStage {
        /// Source directory to copy.
        #[arg(long)]
        source: PathBuf,
        /// Originating improvement proposal id.
        #[arg(long)]
        proposal: String,
    },
    /// Generate a synthetic repo and measure indexing at a target LOC.
    ScaleBenchmark {
        /// Logical lines of code to generate.
        #[arg(long, default_value_t = 10_000)]
        loc: u64,
        /// Maximum generated files.
        #[arg(long, default_value_t = 100)]
        files: u32,
        /// Measurement iterations.
        #[arg(long, default_value_t = 3)]
        iterations: usize,
    },
    /// Create a governed improvement proposal in a persistent ledger.
    ProposalCreate {
        /// Persistent proposal store file.
        #[arg(long)]
        store: PathBuf,
        /// Originating task id.
        #[arg(long)]
        task: String,
        /// Classification reason.
        #[arg(long)]
        reason: String,
        /// Evidence text supporting the gap.
        #[arg(long)]
        evidence: String,
        /// Number of capabilities searched before reporting.
        #[arg(long, default_value_t = 0)]
        searched: u32,
        /// Target component name.
        #[arg(long)]
        target: String,
        /// Improvement level.
        #[arg(long, default_value_t = 0)]
        level: u8,
    },
    /// Inspect a proposal and its lifecycle state.
    ProposalInspect {
        /// Persistent proposal store file.
        #[arg(long)]
        store: PathBuf,
        /// Proposal id.
        #[arg(long)]
        id: String,
    },
    /// Trusted lifecycle transition for a proposal.
    ProposalTransition {
        /// Persistent proposal store file.
        #[arg(long)]
        store: PathBuf,
        /// Proposal id.
        #[arg(long)]
        id: String,
        /// Target state: submitted, under_review, development_authorized,
        /// candidate_available, validation_pending, validation_passed,
        /// approval_pending, approved, rejected or withdrawn.
        #[arg(long)]
        state: String,
    },
    /// Inspect a persistent release ledger.
    ReleaseInspect {
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
    },
    /// Attach passing validation evidence to a release candidate.
    ReleaseValidate {
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
        /// Release id.
        #[arg(long)]
        id: String,
        /// Candidate id bound to the validation.
        #[arg(long)]
        candidate: String,
        /// Exact artifact digest examined.
        #[arg(long)]
        digest: String,
        /// Acceptance criteria satisfied.
        #[arg(long)]
        criteria_met: usize,
        /// Total acceptance criteria.
        #[arg(long)]
        criteria_total: usize,
        /// Security review passed.
        #[arg(long)]
        security: bool,
        /// Compatibility checks passed.
        #[arg(long)]
        compatibility: bool,
    },
    /// Trusted approval of a registered release candidate.
    ReleaseApprove {
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
        /// Release id.
        #[arg(long)]
        id: String,
    },
    /// Trusted activation of an approved release.
    ReleaseActivate {
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
        /// Release id.
        #[arg(long)]
        id: String,
    },
    /// Trusted rollback to the previously active release.
    ReleaseRollback {
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
        /// Release id.
        #[arg(long)]
        id: String,
    },
    /// Decide an approval request for a catalogue tool (trusted CLI action).
    PolicyDecide {
        /// Catalogue tool id.
        #[arg(long)]
        tool: String,
        /// User decision: allow or deny.
        #[arg(long)]
        decision: String,
        /// Optional user-authored policy file. Without it, an explicit inline
        /// grant for this tool only is used and reported as such.
        #[arg(long)]
        policy: Option<PathBuf>,
    },
    /// Inspect the validated 468/347 capability catalogue.
    Catalogue {
        /// Optional deterministic discovery query.
        #[arg(long)]
        text: Option<String>,
        /// Maximum results.
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
    /// Render the minimal flat/light claymorphism dashboard.
    TuiRender {
        /// Session label.
        #[arg(long)]
        session: String,
        /// Task objective.
        #[arg(long)]
        objective: String,
        /// Optional JSON state file; when absent, only the supplied labels are shown.
        #[arg(long)]
        state: Option<PathBuf>,
    },
    /// Handle one local protocol request with token access control.
    ProtocolHandle {
        /// Client token supplied in the request.
        #[arg(long)]
        token: String,
        /// Server token; defaults to the client token.
        #[arg(long)]
        server_token: Option<String>,
        /// Method: ping or status.
        #[arg(long)]
        method: String,
    },
    /// Verify a release artifact against its declared digest.
    ReleaseVerify {
        /// Artifact file path.
        #[arg(long)]
        artifact: PathBuf,
        /// Declared SHA-256 digest.
        #[arg(long)]
        declared_digest: String,
        /// Persistent release store file.
        #[arg(long)]
        store: PathBuf,
        /// Originating proposal id.
        #[arg(long)]
        proposal: String,
        /// Candidate id.
        #[arg(long)]
        candidate: String,
        /// Version label.
        #[arg(long, default_value = "0.1.0")]
        version: String,
    },
    /// Classify a capability gap under an explicit improvement permission level.
    ImprovementGap {
        /// Permission level 0-3.
        #[arg(long)]
        level: u8,
        /// Originating task identifier.
        #[arg(long)]
        task: String,
        /// Gap classification from the capability registry.
        #[arg(long)]
        reason: String,
        /// Evidence supporting the classification.
        #[arg(long)]
        evidence: String,
        /// Number of capabilities searched.
        #[arg(long, default_value_t = 0)]
        searched: u32,
    },
    /// Validate a plugin manifest without activating it.
    PluginValidate {
        /// Path to a plugin manifest JSON file.
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Show MCP server enablement state from a JSON name list.
    McpServers {
        /// JSON array of server names.
        #[arg(long)]
        config: PathBuf,
        /// Explicitly enable one configured server.
        #[arg(long)]
        enable: Option<String>,
    },
    /// Validate a subagent plan's dependency order without executing it.
    OrchestrationPlan {
        /// JSON file with `tasks` and `profiles` arrays.
        #[arg(long)]
        plan: PathBuf,
    },
    /// Verify a local page through an isolated CDP browser session.
    BrowserCheck {
        /// Exact browser executable path granted by policy.
        #[arg(long)]
        program: PathBuf,
        /// URL to load.
        #[arg(long)]
        url: String,
        /// Policy file granting the browser executable.
        #[arg(long)]
        policy: PathBuf,
    },
    /// Run an authorized build through the shared execution controller.
    BuildRun {
        /// Project root containing a supported manifest.
        #[arg(long)]
        root: PathBuf,
        /// Exact build executable path granted by policy.
        #[arg(long)]
        program: PathBuf,
        /// Policy file granting this executable.
        #[arg(long)]
        policy: PathBuf,
    },
    /// Run an authorized test command and report parsed counts.
    TestRun {
        /// Exact test executable path granted by policy.
        #[arg(long)]
        program: PathBuf,
        /// Structured arguments; may be repeated.
        #[arg(long)]
        arg: Vec<String>,
        /// Working directory.
        #[arg(long)]
        cwd: PathBuf,
        /// Policy file granting this executable.
        #[arg(long)]
        policy: PathBuf,
    },
    /// Record a file as an artifact with a digest.
    ArtifactRecord {
        /// File path.
        #[arg(long)]
        path: PathBuf,
        /// Artifact kind label.
        #[arg(long)]
        kind: String,
    },
    /// Read a bounded UTF-8 document for editor clients.
    EditorOpen {
        /// File path.
        #[arg(long)]
        path: PathBuf,
    },
    /// Inspect a repository inventory and optionally search indexed symbols.
    RepoInspect {
        /// Repository root.
        #[arg(long)]
        root: PathBuf,
        /// Deterministic search query.
        #[arg(long)]
        query: Option<String>,
    },
    /// Add a memory record with explicit provenance and verification class.
    MemoryAdd {
        /// Path to the SQLite database.
        #[arg(long)]
        db: PathBuf,
        /// Memory content.
        #[arg(long)]
        content: String,
        /// Scope: session, project, user_global or temporary.
        #[arg(long, default_value = "user_global")]
        scope: String,
        /// Project identifier for project scope.
        #[arg(long)]
        project: Option<String>,
        /// Provenance description.
        #[arg(long, default_value = "user")]
        provenance: String,
        /// Verification class: verified or inferred.
        #[arg(long, default_value = "verified")]
        verification: String,
    },
    /// Query project-scoped persistent memory.
    MemoryQuery {
        /// Path to the SQLite database.
        #[arg(long)]
        db: PathBuf,
        /// Scope: session, project, user_global or temporary.
        #[arg(long)]
        scope: Option<String>,
        /// Required project identifier for project scope.
        #[arg(long)]
        project: Option<String>,
        /// Case-insensitive text filter.
        #[arg(long)]
        text: Option<String>,
    },
    /// Assemble bounded context from a JSON fragment fixture.
    ContextAssemble {
        /// JSON array of context fragments.
        #[arg(long)]
        fragments: PathBuf,
        /// Estimated token budget.
        #[arg(long, default_value_t = 4096)]
        max_tokens: u32,
    },
    /// Discover capabilities from a registry fixture using deterministic ranking.
    CapabilitiesDiscover {
        /// JSON file containing an array of capability descriptors.
        #[arg(long)]
        registry: PathBuf,
        /// Exact id or keyword text.
        #[arg(long)]
        text: Option<String>,
        /// Maximum results.
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Discover SKILL.md packages and print their metadata only.
    SkillsList {
        /// Directory whose children contain SKILL.md files.
        #[arg(long)]
        root: PathBuf,
    },
    /// Inspect declared model capabilities without contacting a provider.
    ProviderCheck {
        /// Path to a capability profile JSON file.
        #[arg(long)]
        profile: PathBuf,
        /// Require a declared capability: streaming, tool_calling, structured_output, vision, file_input.
        #[arg(long)]
        require: Option<String>,
    },
}

struct InlineSecret(String);

impl omega_provider::credentials::SecretStore for InlineSecret {
    fn get(&self, _reference: &omega_provider::credentials::CredentialRef) -> Result<String> {
        Ok(self.0.clone())
    }
}

async fn live_probe(
    snapshot: &HarnessSnapshot,
    workspace: &Path,
    task: &str,
    key: &str,
    base_url: &str,
    model: &str,
) -> Result<ProbeOutcome> {
    use omega_provider::{
        ProviderGateway, RegisteredAdapter, adapters::openai::OpenAiCompatibleAdapter,
        retry::RetryPolicy,
    };
    let provider = ProviderId::new();
    let model_id = ModelId::new();
    let mut gateway = ProviderGateway::new();
    gateway.register(RegisteredAdapter {
        provider,
        adapter: Box::new(OpenAiCompatibleAdapter::new(
            base_url,
            omega_provider::credentials::CredentialRef::new(provider, "inline"),
            Arc::new(InlineSecret(key.to_owned())),
            Duration::from_secs(60),
            RetryPolicy::default(),
        )?),
    });
    gateway.register_capabilities(CapabilityProfile {
        provider,
        model: model_id,
        capabilities: omega_provider::capabilities::ModelCapabilities {
            tool_calling: CapabilityAssertion::new(true, CapabilitySource::UserDeclared),
            ..Default::default()
        },
    });
    gateway.set_default(provider);
    let client =
        ProviderModelClient::with_model_name(gateway, Some(provider), model.to_owned(), true);
    let ids: Vec<String> = ToolRegistry::new(workspace, 65_536)?
        .names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let policy = Policy::from_file(&PolicyFile {
        version: 1,
        allowed_tool_ids: ids,
        allowed_workspace_roots: vec![workspace.to_string_lossy().into_owned()],
        allow_agent_requests: true,
        ..Default::default()
    })?;
    let tools = ToolRegistry::new(workspace, 65_536)?;
    let runtime = AgentRuntime::new_with_mode(
        policy,
        tools,
        Box::new(client),
        model_id,
        ContextBudget::new(4_096)?,
        6,
        None,
        AgentMode::Development,
    )?
    .with_overlay(HarnessOverlay {
        system: snapshot.system_addendum(),
        tool_guidance: snapshot.tool_guidance(),
        memory: snapshot.memory_text(),
    });
    let mut agent_task = AgentTask::new(UserSessionId::new(), None, task.to_owned(), Vec::new());
    let report = runtime.run(&mut agent_task).await?;
    let success = report.state == omega_types::TaskState::Completed;
    let answer = report.final_answer.clone().unwrap_or_default();
    // Completion dominates; unnecessary extra turns are penalised. Raw
    // evidence counts must not reward noisy runs over efficient ones.
    let extra_steps = report.steps.saturating_sub(3) as u32;
    let score = if success {
        100u32
            .saturating_sub(5u32.saturating_mul(extra_steps))
            .saturating_add(if answer.is_empty() { 0 } else { 10 })
    } else {
        10
    };
    Ok(ProbeOutcome {
        success,
        score,
        evidence: format!(
            "state={:?} steps={} evidence={} answer={}",
            report.state,
            report.steps,
            report.evidence,
            answer.chars().take(400).collect::<String>()
        ),
    })
}

fn parse_surface(raw: &str) -> Result<Surface> {
    match raw {
        "system_prompt" => Ok(Surface::SystemPrompt),
        "guardrails" => Ok(Surface::Guardrails),
        "memory" => Ok(Surface::Memory),
        "tool_guidance" => Ok(Surface::ToolGuidance),
        "subagents" => Ok(Surface::Subagents),
        "skills" => Ok(Surface::Skills),
        "scripts" => Ok(Surface::Scripts),
        "plugins" => Ok(Surface::Plugins),
        other => Err(OmegaError::new(
            "recursion.surface_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "harness surface is not recognized",
        )
        .with_context("value", omega_error::SafeValue::Text(other.to_owned()))),
    }
}

fn parse_agent_mode(raw: &str) -> Result<AgentMode> {
    match raw {
        "chat" => Ok(AgentMode::Chat),
        "research" => Ok(AgentMode::Research),
        "planning" => Ok(AgentMode::Planning),
        "development" => Ok(AgentMode::Development),
        "review" => Ok(AgentMode::Review),
        "debugging" => Ok(AgentMode::Debugging),
        "verification" => Ok(AgentMode::Verification),
        other => Err(OmegaError::new(
            "agent.mode_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "agent mode is not recognized",
        )
        .with_context("value", omega_error::SafeValue::Text(other.to_owned()))),
    }
}

fn parse_gap_reason(raw: &str) -> Result<omega_capabilities::GapReason> {
    use omega_capabilities::GapReason;
    match raw {
        "missing_capability" => Ok(GapReason::MissingCapability),
        "existing_not_discovered" => Ok(GapReason::ExistingCapabilityNotDiscovered),
        "incorrect_selection" => Ok(GapReason::IncorrectCapabilitySelection),
        "invalid_arguments" => Ok(GapReason::InvalidToolArguments),
        "insufficient_context" => Ok(GapReason::InsufficientContext),
        "permission_denial" => Ok(GapReason::PermissionDenial),
        "missing_dependency" => Ok(GapReason::MissingExternalDependency),
        "unsupported_platform" => Ok(GapReason::UnsupportedPlatform),
        "provider_failure" => Ok(GapReason::TemporaryProviderFailure),
        "resource_exhaustion" => Ok(GapReason::ResourceExhaustion),
        "implementation_defect" => Ok(GapReason::ImplementationDefect),
        "incorrect_reasoning" => Ok(GapReason::IncorrectModelReasoning),
        other => Err(OmegaError::new(
            "evolution.reason_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "unknown capability gap reason",
        )
        .with_context("value", omega_error::SafeValue::Text(other.to_owned()))),
    }
}

fn parse_proposal_state(raw: &str) -> Result<ProposalState> {
    match raw {
        "draft" => Ok(ProposalState::Draft),
        "submitted" => Ok(ProposalState::Submitted),
        "under_review" => Ok(ProposalState::UnderReview),
        "development_authorized" => Ok(ProposalState::DevelopmentAuthorized),
        "candidate_available" => Ok(ProposalState::CandidateAvailable),
        "validation_pending" => Ok(ProposalState::ValidationPending),
        "validation_passed" => Ok(ProposalState::ValidationPassed),
        "validation_failed" => Ok(ProposalState::ValidationFailed),
        "approval_pending" => Ok(ProposalState::ApprovalPending),
        "approved" => Ok(ProposalState::Approved),
        "rejected" => Ok(ProposalState::Rejected),
        "withdrawn" => Ok(ProposalState::Withdrawn),
        "expired" => Ok(ProposalState::Expired),
        "released" => Ok(ProposalState::Released),
        "rolled_back" => Ok(ProposalState::RolledBack),
        other => Err(OmegaError::new(
            "evolution.state_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "proposal state is not recognized",
        )
        .with_context("value", omega_error::SafeValue::Text(other.to_owned()))),
    }
}

/// True when a tool output explicitly reports that no side effect occurred.
/// Such an outcome is a typed response, not evidence of real execution.
/// Distinguishes a handler that did nothing from one that ran a real probe and
/// reported a negative result.
///
/// The earlier version treated `available: false` as proof of a placeholder,
/// which mislabelled truthful probes such as `compiler_detector` (it really does
/// look the program up) and hid genuine stubs in the same bucket. A handler now
/// marks a completed probe with `probe: "ran"`; without that marker, a negative
/// availability answer is still treated as unimplemented.
fn synthetic_outcome(output: &ToolOutput) -> bool {
    let value = &output.output;
    let false_flag = |key: &str| value.get(key).and_then(Value::as_bool) == Some(false);
    let probe_ran = value.get("probe").and_then(Value::as_str) == Some("ran");
    false_flag("side_effects")
        || false_flag("submitted")
        || false_flag("applied")
        || (false_flag("available") && !probe_ran)
        || value
            .get("execution")
            .and_then(Value::as_str)
            .is_some_and(|mode| mode == "placeholder" || mode == "metadata_only")
        || value.get("mode").and_then(Value::as_str) == Some("local record")
        || value.get("result").and_then(Value::as_str) == Some("authorized placeholder")
}

/// Distinguishes "the tool could not be reached" from "the arguments were
/// wrong". A DNS failure, a refused connection or a timeout says nothing about
/// the request shape, but the audit previously attributed all of them to
/// `invalid_arguments`, which turned ordinary network flakiness into a
/// reported defect.
fn is_transport_failure(err: &OmegaError) -> bool {
    matches!(
        err.category(),
        ErrorCategory::Provider | ErrorCategory::Resource
    ) || err.retryable() == Retryability::Transient
}

/// Rejects endpoint URLs that could carry or leak a credential.
fn validate_endpoint(url: &str) -> Result<()> {
    let invalid = |code: &'static str, message: &'static str| {
        OmegaError::new(
            code,
            ErrorCategory::Validation,
            Retryability::Never,
            message,
        )
    };
    if url.contains('@') {
        return Err(invalid(
            "provider.url_userinfo",
            "endpoint URL must not embed user information",
        ));
    }
    if url.starts_with("https://")
        || url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
    {
        Ok(())
    } else {
        Err(invalid(
            "provider.url_insecure",
            "remote endpoints must use https; plain http is allowed only on loopback",
        ))
    }
}

fn tool_policy(executor: &ToolExecutor) -> Result<Policy> {
    let ids: Vec<String> = executor
        .catalogue()
        .tools()
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    Policy::from_file(&PolicyFile {
        version: 1,
        allowed_tool_ids: ids,
        allow_agent_requests: true,
        ..Default::default()
    })
}

struct PlanOnlyRunner;

#[async_trait::async_trait]
impl SubagentRunner for PlanOnlyRunner {
    async fn run(
        &self,
        _task: &SubagentTask,
        _profile: &SubagentProfile,
    ) -> Result<SubagentResult> {
        Err(OmegaError::new(
            "orchestration.plan_only",
            ErrorCategory::Unsupported,
            Retryability::Never,
            "this command validates plans but does not execute subagents",
        ))
    }
}

/// Real bounded subagent runner backed by the live provider gateway.
/// It cannot spawn subagents and uses the parent's policy and workspace.
struct LiveSubagentRunner {
    key: String,
    base_url: String,
    model: String,
    workspace: PathBuf,
}

#[async_trait::async_trait]
impl SubagentRunner for LiveSubagentRunner {
    async fn run(&self, task: &SubagentTask, profile: &SubagentProfile) -> Result<SubagentResult> {
        use omega_provider::{
            ProviderGateway, RegisteredAdapter, adapters::openai::OpenAiCompatibleAdapter,
            retry::RetryPolicy,
        };
        let mode = match profile.name.as_str() {
            "explorer" => AgentMode::Research,
            "reviewer" => AgentMode::Review,
            "verifier" => AgentMode::Verification,
            _ => AgentMode::Development,
        };
        let tool_calling = !matches!(mode, AgentMode::Chat | AgentMode::Planning);
        let provider = ProviderId::new();
        let model_id = ModelId::new();
        let mut gateway = ProviderGateway::new();
        gateway.register(RegisteredAdapter {
            provider,
            adapter: Box::new(OpenAiCompatibleAdapter::new(
                &self.base_url,
                omega_provider::credentials::CredentialRef::new(provider, "inline"),
                Arc::new(InlineSecret(self.key.clone())),
                Duration::from_secs(profile.deadline_ms.min(60_000)),
                RetryPolicy::default(),
            )?),
        });
        gateway.register_capabilities(CapabilityProfile {
            provider,
            model: model_id,
            capabilities: omega_provider::capabilities::ModelCapabilities {
                tool_calling: CapabilityAssertion::new(
                    tool_calling,
                    CapabilitySource::UserDeclared,
                ),
                ..Default::default()
            },
        });
        gateway.set_default(provider);
        let client = ProviderModelClient::with_model_name(
            gateway,
            Some(provider),
            self.model.clone(),
            tool_calling,
        );
        let tools = ToolRegistry::new(&self.workspace, 4_096)?;
        let mut ids: Vec<String> = tools
            .names()
            .into_iter()
            .filter(|name| mode.allows_tool(name))
            .map(str::to_owned)
            .collect();
        if !profile.permits(PermissionScope::WorkspaceWrite) {
            ids.retain(|name| name != "file.write");
        }
        let policy = Policy::from_file(&PolicyFile {
            version: 1,
            allowed_tool_ids: ids,
            allowed_workspace_roots: vec![self.workspace.to_string_lossy().into_owned()],
            allow_agent_requests: true,
            ..Default::default()
        })?;
        let runtime = AgentRuntime::new_with_mode(
            policy,
            tools,
            Box::new(client),
            model_id,
            ContextBudget::new(profile.max_tokens.max(1_024))?,
            4,
            None,
            mode,
        )?;
        let mut agent_task = AgentTask::new(
            UserSessionId::new(),
            None,
            task.objective.clone(),
            Vec::new(),
        );
        let report = runtime.run(&mut agent_task).await?;
        let success = report.state == omega_types::TaskState::Completed;
        let summary = report
            .final_answer
            .unwrap_or_else(|| format!("state={:?}", report.state))
            .chars()
            .take(2_000)
            .collect();
        Ok(SubagentResult::new(task.id, profile.id, success, summary))
    }
}

fn parse_memory_scope(value: &str) -> Result<MemoryScope> {
    match value {
        "session" => Ok(MemoryScope::Session),
        "project" => Ok(MemoryScope::Project),
        "user_global" => Ok(MemoryScope::UserGlobal),
        "temporary" => Ok(MemoryScope::Temporary),
        _ => Err(OmegaError::new(
            "memory.scope_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "unknown memory scope",
        )),
    }
}

fn parse_verification(value: &str) -> Result<Verification> {
    match value {
        "verified" => Ok(Verification::Verified),
        "inferred" => Ok(Verification::Inferred),
        _ => Err(OmegaError::new(
            "memory.verification_invalid",
            ErrorCategory::Validation,
            Retryability::Never,
            "unknown verification class",
        )),
    }
}

fn join_error() -> OmegaError {
    OmegaError::new(
        "runtime.blocking_failed",
        ErrorCategory::Execution,
        Retryability::Never,
        "blocking worker failed",
    )
}

async fn blocking<F, T>(work: F) -> Result<T>
where
    F: FnOnce() -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| join_error())?
}

#[tokio::main]
async fn main() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();

    if let Err(err) = run(Cli::parse()).await {
        eprintln!("error: {err}");
        // Context values are `SafeValue`s. Text variants are caller-supplied
        // strings, not secrets: credentials are kept only in the environment
        // and never placed in error context. Printing context made real
        // provider failures diagnosable.
        for (key, value) in err.context() {
            eprintln!("  {key}: {value:?}");
        }
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Status { config } => status(config.as_deref()).await,
        Command::ConfigValidate { path } => {
            let config = blocking(move || OmegaConfig::load(&path)).await?;
            println!(
                "configuration valid: {} provider(s)",
                config.providers.len()
            );
            Ok(())
        }
        Command::DbInit { path } => {
            let version = blocking(move || {
                let mut db = Database::open(&path)?;
                db.migrate()?;
                db.schema_version()
            })
            .await?;
            println!("database schema version: {version}");
            Ok(())
        }
        Command::EventList { path, limit } => {
            let events: Vec<EventEnvelope> = blocking(move || {
                let db = Database::open(&path)?;
                db.list_events(limit)
            })
            .await?;
            for event in events {
                println!(
                    "{} {} {} {}",
                    event.id(),
                    event.timestamp_ms(),
                    serde_json::to_string(&event.event_type())
                        .unwrap_or_else(|_| "unknown".to_owned()),
                    event.origin()
                );
            }
            Ok(())
        }
        Command::Exec {
            policy,
            program,
            arg,
            timeout_ms,
            output_budget,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let request = ExecutionRequest {
                executable: program,
                args: arg,
                env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
                timeout: Duration::from_millis(timeout_ms),
                output_budget,
                ..Default::default()
            };
            let permit = policy.issue_execution_permit(&request.authorization_request())?;
            let controller = ExecutionController::new();
            let result = controller.start(request, &permit)?.wait().await?;
            println!(
                "state={:?} exit={:?} pgid={:?} stdout_bytes={} stderr_bytes={} elapsed_ms={}",
                result.state,
                result.exit_code,
                result.process_group_id,
                result.stdout.len(),
                result.stderr.len(),
                result.elapsed_ms
            );
            Ok(())
        }
        Command::TerminalDemo {
            policy,
            program,
            arg,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let request = TerminalRequest {
                program,
                args: arg,
                env_keys: vec!["PATH".to_owned(), "SystemRoot".to_owned()],
                ..Default::default()
            };
            let permit = policy.issue_execution_permit(&request.authorization_request())?;
            let mut manager = TerminalManager::new(2)?;
            manager.create(request, &permit)?;
            let id = manager.list()[0];
            let mut output = Vec::new();
            for _ in 0..50 {
                output = manager.output(id, 4096).await?;
                if !output.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            println!(
                "terminal_bytes={} text={}",
                output.len(),
                String::from_utf8_lossy(&output).trim()
            );
            manager.close(id).await?;
            Ok(())
        }
        Command::SubagentsRun {
            workspace,
            tasks_file,
            base_url,
            model,
            key_file,
            max_concurrent,
        } => {
            validate_endpoint(&base_url)?;
            let key = fs::read_to_string(&key_file)?.trim().to_owned();
            if key.is_empty() {
                return Err(OmegaError::new(
                    "orchestration.key_missing",
                    ErrorCategory::Authorization,
                    Retryability::AfterUserAction,
                    "credential file is empty",
                ));
            }
            let raw = fs::read_to_string(&tasks_file)?;
            let items: Value = serde_json::from_str(&raw)?;
            let entries = items.as_array().ok_or_else(|| {
                OmegaError::new(
                    "orchestration.tasks_invalid",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "tasks file must be a JSON array",
                )
            })?;
            if entries.len() > 20 {
                return Err(OmegaError::new(
                    "orchestration.total_limit",
                    ErrorCategory::Resource,
                    Retryability::Never,
                    "a single plan may contain at most 20 subagents",
                ));
            }
            let ids: Vec<TaskId> = (0..entries.len()).map(|_| TaskId::new()).collect();
            let mut profiles = HashMap::new();
            for (name, scopes, tokens) in [
                ("explorer", vec![PermissionScope::WorkspaceRead], 16_384),
                ("reviewer", vec![PermissionScope::WorkspaceRead], 16_384),
                ("verifier", vec![PermissionScope::WorkspaceRead], 16_384),
                (
                    "worker",
                    vec![
                        PermissionScope::WorkspaceRead,
                        PermissionScope::WorkspaceWrite,
                    ],
                    32_768,
                ),
            ] {
                let id = AgentId::new();
                profiles.insert(id, SubagentProfile::new(id, name, scopes, tokens, 120_000)?);
            }
            let profile_by_name: HashMap<&str, AgentId> = profiles
                .values()
                .map(|profile| (profile.name.as_str(), profile.id))
                .collect();
            let mut tasks = Vec::new();
            for (index, item) in entries.iter().enumerate() {
                let objective = item["objective"].as_str().ok_or_else(|| {
                    OmegaError::new(
                        "orchestration.objective_missing",
                        ErrorCategory::Validation,
                        Retryability::Never,
                        "task objective is required",
                    )
                })?;
                let profile_name = item["profile"].as_str().unwrap_or("explorer");
                let profile_id = *profile_by_name.get(profile_name).ok_or_else(|| {
                    OmegaError::new(
                        "orchestration.profile_missing",
                        ErrorCategory::Validation,
                        Retryability::Never,
                        "subagent profile is not registered",
                    )
                })?;
                let dependencies = item["dependencies"]
                    .as_array()
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_u64)
                            .filter_map(|index| ids.get(index as usize).copied())
                            .collect()
                    })
                    .unwrap_or_default();
                tasks.push(SubagentTask {
                    id: ids[index],
                    profile: profile_id,
                    objective: objective.to_owned(),
                    dependencies,
                });
            }
            let runner = Arc::new(LiveSubagentRunner {
                key,
                base_url: base_url.clone(),
                model: model.clone(),
                workspace: workspace.clone(),
            });
            let orchestrator = Orchestrator::new(max_concurrent, tasks.len().max(1), runner)?;
            let results = orchestrator.run_plan(tasks, profiles).await?;
            println!("{}", serde_json::to_string_pretty(&results)?);
            Ok(())
        }
        Command::HarnessRecursion {
            root,
            workspace,
            task,
            base_url,
            model,
            key_file,
            surface,
            patch_path,
            patch_file,
            ledger,
            library,
        } => {
            validate_endpoint(&base_url)?;
            let key = fs::read_to_string(&key_file)?.trim().to_owned();
            if key.is_empty() {
                return Err(OmegaError::new(
                    "recursion.key_missing",
                    ErrorCategory::Authorization,
                    Retryability::AfterUserAction,
                    "credential file is empty",
                ));
            }
            let target_surface = parse_surface(&surface)?;
            let candidate_content = fs::read_to_string(&patch_file)?;
            let baseline_snapshot = HarnessSnapshot::from_root(&root)?;
            let baseline = live_probe(
                &baseline_snapshot,
                &workspace,
                &task,
                &key,
                &base_url,
                &model,
            )
            .await?;

            let patch = HarnessPatch {
                surface: target_surface,
                path: patch_path.clone(),
                content: candidate_content.clone(),
                rationale: "user-supplied candidate from improvement proposal".to_owned(),
            };
            let mut candidate_snapshot = baseline_snapshot.clone();
            let mut replaced = false;
            for file in &mut candidate_snapshot.files {
                if file.surface == target_surface && file.path == patch_path {
                    file.content = candidate_content.clone();
                    file.digest =
                        format!("{:x}", sha2::Sha256::digest(candidate_content.as_bytes()));
                    replaced = true;
                    break;
                }
            }
            if !replaced {
                candidate_snapshot
                    .files
                    .push(omega_recursion::SurfaceFile::new(
                        target_surface,
                        patch_path.clone(),
                        candidate_content.clone(),
                    ));
            }
            candidate_snapshot.digest = format!(
                "{:x}",
                sha2::Sha256::digest(candidate_snapshot.digest.as_bytes())
            );
            let candidate_outcome = live_probe(
                &candidate_snapshot,
                &workspace,
                &task,
                &key,
                &base_url,
                &model,
            )
            .await?;

            let task_id = TaskId::new();
            let mut ledger_file = Ledger::open(ledger.clone())?;
            let result = omega_recursion::recursion_step(
                task_id,
                &baseline_snapshot,
                &baseline,
                vec![(patch.clone(), candidate_outcome.clone())],
                &mut ledger_file,
            )?;
            if !result.applied.is_empty() {
                let destination = root.join(&patch_path);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&destination, &patch.content)?;
                let library_path = library.clone();
                let mut library = ImprovementLibrary::load(&library_path)?;
                library.add(
                    &library_path,
                    Lesson {
                        kind: patch.surface.name().to_owned(),
                        text: format!(
                            "adopted {} after baseline {} → candidate {}",
                            patch.path, baseline.score, candidate_outcome.score
                        ),
                        evidence_digest: patch.digest(),
                    },
                )?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "baseline": baseline,
                    "candidate": candidate_outcome,
                    "result": result,
                }))?
            );
            Ok(())
        }
        Command::Evaluate { scenario } => {
            let root = std::env::temp_dir().join(format!(
                "omega-eval-cli-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            fs::create_dir_all(&root)?;
            let cases = omega_evaluation::scenarios();
            if let Some(filter) = &scenario
                && !cases.iter().any(|case| case.id == filter)
            {
                return Err(OmegaError::new(
                    "evaluation.scenario_unknown",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "evaluation scenario id is not registered",
                )
                .with_context("id", omega_error::SafeValue::Text(filter.clone())));
            }
            let mut results = Vec::new();
            for case in cases {
                if scenario.as_deref().is_some_and(|filter| filter != case.id) {
                    continue;
                }
                results.push(omega_evaluation::run_scenario(&case, &root).await?);
            }
            let passed = results.iter().filter(|item| item.passed).count();
            let value = json!({
                "total": results.len(),
                "passed": passed,
                "failed": results.len() - passed,
                "results": results,
            });
            println!("{}", serde_json::to_string_pretty(&value)?);
            let _ = fs::remove_dir_all(&root);
            Ok(())
        }
        Command::Health { credential_env } => {
            let snapshot = omega_observability::check_health(Path::new("."), &credential_env);
            println!("{}", serde_json::to_string_pretty(&snapshot)?);
            Ok(())
        }
        Command::AgentLive {
            workspace,
            policy,
            db,
            base_url,
            model,
            task,
            credential_env,
            tool_calling_source,
            max_turns,
            mode,
        } => {
            use omega_provider::{
                ProviderGateway, RegisteredAdapter,
                adapters::openai::OpenAiCompatibleAdapter,
                credentials::{CredentialRef, EnvSecretStore},
                retry::RetryPolicy,
            };

            validate_endpoint(&base_url)?;
            let source = match tool_calling_source.as_str() {
                "user_declared" => CapabilitySource::UserDeclared,
                "vendor_documented" => CapabilitySource::VendorDocumented,
                "measured" => CapabilitySource::Measured,
                "unknown" => CapabilitySource::Unknown,
                other => {
                    return Err(OmegaError::new(
                        "agent.capability_source_invalid",
                        ErrorCategory::Validation,
                        Retryability::Never,
                        "tool-calling provenance must be unknown, user_declared, vendor_documented or measured",
                    )
                    .with_context(
                        "value",
                        omega_error::SafeValue::Text(other.to_owned()),
                    ));
                }
            };
            let tool_calling = source != CapabilitySource::Unknown;
            let provider = ProviderId::new();
            let model_id = ModelId::new();
            let mut gateway = ProviderGateway::new();
            gateway.register(RegisteredAdapter {
                provider,
                adapter: Box::new(OpenAiCompatibleAdapter::new(
                    &base_url,
                    CredentialRef::new(provider, credential_env.clone()),
                    Arc::new(EnvSecretStore),
                    Duration::from_secs(60),
                    RetryPolicy::default(),
                )?),
            });
            // Capabilities are explicit. Tool calling is never inferred.
            gateway.register_capabilities(CapabilityProfile {
                provider,
                model: model_id,
                capabilities: ModelCapabilities {
                    streaming: CapabilityAssertion::new(false, CapabilitySource::Unknown),
                    tool_calling: CapabilityAssertion::new(tool_calling, source),
                    ..Default::default()
                },
            });
            gateway.set_default(provider);
            let client = ProviderModelClient::with_model_name(
                gateway,
                Some(provider),
                model.clone(),
                tool_calling,
            );

            let policy = blocking(move || Policy::load(&policy)).await?;
            let tools = ToolRegistry::new(&workspace, 65_536)?;
            let storage = blocking(move || {
                let mut database = Database::open(&db)?;
                database.migrate()?;
                Ok(Arc::new(Mutex::new(database)))
            })
            .await?;
            let runtime = AgentRuntime::new_with_mode(
                policy,
                tools,
                Box::new(client),
                model_id,
                ContextBudget::new(4_096)?,
                max_turns,
                Some(storage),
                parse_agent_mode(&mode)?,
            )?;
            let mut agent_task = AgentTask::new(UserSessionId::new(), None, task, Vec::new());
            let report = runtime.run(&mut agent_task).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Command::AgentDemo {
            workspace,
            policy,
            fixture,
            task,
            db,
            requirement,
            mode,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let tools = ToolRegistry::new(&workspace, 65_536)?;
            let model = FixtureModel::load(&fixture)?;
            let storage = blocking(move || {
                let mut database = Database::open(&db)?;
                database.migrate()?;
                Ok(Arc::new(Mutex::new(database)))
            })
            .await?;
            let runtime = AgentRuntime::new_with_mode(
                policy,
                tools,
                Box::new(model),
                ModelId::new(),
                ContextBudget::new(4_096)?,
                8,
                Some(storage),
                parse_agent_mode(&mode)?,
            )?;
            let mut agent_task = AgentTask::new(UserSessionId::new(), None, task, requirement);
            let report = runtime.run(&mut agent_task).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Command::ToolRun {
            id,
            args,
            args_file,
            workspace,
        } => {
            let executor = ToolExecutor::new(Path::new("config/catalogue"))?;
            let policy = tool_policy(&executor)?;
            let raw = match args_file {
                Some(path) => std::fs::read_to_string(path).map_err(OmegaError::from)?,
                None => args,
            };
            let arguments: serde_json::Value = serde_json::from_str(&raw)?;
            let request = ToolRequest::new(&id, arguments, workspace);
            let permit = permit_for(
                omega_types::OperationId::new(),
                &id,
                executor.catalogue(),
                &policy,
            )?;
            let output = executor.execute(&request, &permit)?;
            println!("{}", serde_json::to_string_pretty(&output)?);
            Ok(())
        }
        Command::ToolAdapterRun {
            id,
            args,
            args_file,
            docker,
            git,
            cargo,
        } => {
            let raw = match args_file {
                Some(path) => std::fs::read_to_string(path).map_err(OmegaError::from)?,
                None => args,
            };
            let arguments: serde_json::Value = serde_json::from_str(&raw)?;
            let policy = Policy::from_file(&PolicyFile {
                version: 1,
                allowed_executables: vec![
                    docker.to_string_lossy().into_owned(),
                    git.to_string_lossy().into_owned(),
                    cargo.to_string_lossy().into_owned(),
                ],
                allowed_tool_ids: omega_adapters::AdapterExecutor::wired_ids()
                    .iter()
                    .map(|id| (*id).to_owned())
                    .collect(),
                allow_agent_requests: true,
                ..Default::default()
            })?;
            let executor = AdapterExecutor::new(policy, docker, git, cargo);
            let permit = executor.permit(omega_types::OperationId::new(), &id)?;
            let request = AdapterRequest {
                id,
                arguments,
                workspace: std::env::current_dir().unwrap_or_default(),
            };
            let output = executor.execute(&request, &permit).await?;
            println!("{}", serde_json::to_string_pretty(&output)?);
            Ok(())
        }
        Command::ToolAsyncRun {
            id,
            args,
            args_file,
            program,
        } => {
            let raw = match args_file {
                Some(path) => std::fs::read_to_string(path).map_err(OmegaError::from)?,
                None => args,
            };
            let arguments: serde_json::Value = serde_json::from_str(&raw)?;
            let policy = Policy::from_file(&PolicyFile {
                version: 1,
                allowed_executables: vec![program.to_string_lossy().into_owned()],
                allowed_tool_ids: AsyncToolExecutor::wired_ids()
                    .iter()
                    .map(|id| (*id).to_owned())
                    .collect(),
                allow_agent_requests: true,
                ..Default::default()
            })?;
            let mut executor = AsyncToolExecutor::new(policy, 2)?;
            let permit = executor.permit(omega_types::OperationId::new(), &id)?;
            let request = AsyncToolRequest {
                id,
                arguments,
                browser_executable: program,
            };
            let output = executor.execute(&request, &permit).await?;
            println!("{}", serde_json::to_string_pretty(&output)?);
            executor.close_all().await?;
            Ok(())
        }
        Command::ToolAudit {
            workspace,
            list_remaining,
        } => {
            let executor = ToolExecutor::new(Path::new("config/catalogue"))?;
            let policy = tool_policy(&executor)?;
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let audit_root = std::env::temp_dir().join(format!("omega-tool-audit-{nonce}"));
            std::fs::create_dir_all(&audit_root).map_err(OmegaError::from)?;
            std::fs::write(audit_root.join("README.md"), b"omega tool audit fixture")
                .map_err(OmegaError::from)?;
            std::fs::write(audit_root.join("sample.txt"), b"omega tool audit fixture")
                .map_err(OmegaError::from)?;
            std::fs::write(
                audit_root.join("Cargo.toml"),
                "[package]\nname = \"omega-audit\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n",
            )
            .map_err(OmegaError::from)?;
            let workspace = workspace.unwrap_or_else(|| audit_root.clone());
            let mut typed_outcomes = 0usize;
            let mut synthetic = 0usize;
            let mut external = 0usize;
            let mut invalid = 0usize;
            let mut transport = 0usize;
            let mut unauthorized = 0usize;
            let mut remaining_ids = Vec::new();
            let mut synthetic_ids: Vec<String> = Vec::new();
            let mut transport_ids: Vec<String> = Vec::new();
            for entry in executor.catalogue().tools() {
                // Restore the benign fixture in case a mutating tool ran.
                std::fs::write(audit_root.join("README.md"), b"omega tool audit fixture")
                    .map_err(OmegaError::from)?;
                std::fs::write(audit_root.join("sample.txt"), b"omega tool audit fixture")
                    .map_err(OmegaError::from)?;
                let permit = match permit_for(
                    omega_types::OperationId::new(),
                    &entry.id,
                    executor.catalogue(),
                    &policy,
                ) {
                    Ok(permit) => permit,
                    Err(_) => {
                        unauthorized += 1;
                        continue;
                    }
                };
                let request = ToolRequest::new(
                    &entry.id,
                    json!({
                        "path": "README.md",
                        "target": "copy.txt",
                        "text": "omega",
                        "content": "omega tool audit fixture",
                        "expression": "2+3",
                        "values": [1,2,3],
                        "confirm": true,
                        "url": "https://httpbin.org/get",
                        "query": "omega harness",
                        "selector": "h1",
                        "session": "audit",
                        "container": "omega-audit",
                        "command": "version",
                        "image": "alpine:latest",
                        "tag": "omega-audit:latest",
                        "matrix": [[1, 2], [3, 4]],
                        "left": "a",
                        "right": "a",
                        "coefficients": [1, -3, 2],
                        "name": "omega-audit",
                        "tool": "read_file",
                        "title": "OMEGA audit",
                        "lines": ["line one", "line two"],
                        "host": "localhost",
                        "pid": "0",
                        "agent": "audit-agent",
                        "server": "audit-server",
                        "schema": {"type": "object"},
                        "symbol": "omega",
                        "prefix": "fn",
                        "query": "omega",
                        "target": "omega-audit",
                        "device": "audit-device",
                        "port": 1,
                        "program": "cargo",
                        "args": ["--version"],
                        "ref": "main",
                        "package": "serde",
                        "target": "x86_64-pc-windows-msvc",
                        "message": "omega audit"
                    }),
                    workspace.clone(),
                );
                match executor.execute(&request, &permit) {
                    Ok(output) => {
                        typed_outcomes += 1;
                        if synthetic_outcome(&output) {
                            synthetic += 1;
                            synthetic_ids.push(entry.id.clone());
                        }
                    }
                    Err(err) if err.code() == "toolkit.external_dependency_required" => {
                        external += 1;
                        remaining_ids.push(entry.id.clone());
                    }
                    // A handler that reached its dependency and failed there is
                    // not an argument error. The earlier version counted every
                    // non-`external_dependency_required` error as
                    // `invalid_arguments`, so one transient DNS or connection
                    // failure in `research_paper_search` reported
                    // `invalid_arguments=1` and silently changed
                    // `typed_outcomes` between otherwise identical runs.
                    Err(err) if is_transport_failure(&err) => {
                        transport += 1;
                        transport_ids.push(entry.id.clone());
                    }
                    Err(err) => {
                        invalid += 1;
                        if invalid <= 12 {
                            eprintln!("invalid {}: {}", entry.id, err.code());
                        }
                    }
                }
            }
            let async_wired = AsyncToolExecutor::wired_ids()
                .iter()
                .filter(|id| executor.catalogue().tool(id).is_some())
                .count();
            let adapter_wired = omega_adapters::AdapterExecutor::wired_ids()
                .iter()
                .filter(|id| executor.catalogue().tool(id).is_some())
                .count();
            let wired: std::collections::HashSet<&str> = AsyncToolExecutor::wired_ids()
                .iter()
                .chain(omega_adapters::AdapterExecutor::wired_ids().iter())
                .copied()
                .collect();
            let remaining = remaining_ids
                .iter()
                .filter(|id| !wired.contains(id.as_str()))
                .count();
            // Every tool must land in exactly one bucket. The earlier version
            // had no such check, so when one handler flipped from `Ok` to a
            // transient `Err` the totals moved (319 -> 318) and nothing said
            // so. An audit whose parts do not sum to its whole cannot be used
            // as evidence, because a lost entry is indistinguishable from a
            // changing codebase.
            let total_tools = executor.catalogue().tools().len();
            let accounted = typed_outcomes + external + invalid + transport + unauthorized;
            if accounted != total_tools {
                return Err(OmegaError::new(
                    "audit.buckets_do_not_sum",
                    ErrorCategory::Internal,
                    Retryability::Never,
                    format!(
                        "audit buckets sum to {accounted} but the catalogue has {total_tools} tools"
                    ),
                ));
            }
            println!(
                "total={} typed_outcomes={typed_outcomes} synthetic_outcomes={synthetic} substantive_outcomes={} async_wired={async_wired} adapter_wired={adapter_wired} remaining_external={remaining} external_dependency={external} unauthorized={unauthorized} invalid_arguments={invalid} transport_failures={transport}",
                total_tools,
                typed_outcomes.saturating_sub(synthetic),
            );
            if list_remaining {
                for id in remaining_ids
                    .iter()
                    .filter(|id| !wired.contains(id.as_str()))
                {
                    println!("remaining {id}");
                }
                // A transient network failure is reported, not swallowed: it
                // means this run did not establish an outcome for the tool, so
                // the run is not evidence about that handler either way.
                for id in &transport_ids {
                    println!("transport {id}");
                }
                // The count alone is not actionable: a reviewer needs the names
                // to decide whether a handler is a stub or a deliberate no-op.
                for id in &synthetic_ids {
                    println!("synthetic {id}");
                }
            }
            let _ = std::fs::remove_dir_all(&audit_root);
            Ok(())
        }
        Command::ProviderLive {
            provider,
            base_url,
            model,
            prompt,
            credential_env,
        } => {
            validate_endpoint(&base_url)?;
            let secret = std::env::var_os(&credential_env).ok_or_else(|| {
                OmegaError::new(
                    "provider.credential_missing",
                    ErrorCategory::Authorization,
                    Retryability::AfterUserAction,
                    "live check requires the credential environment variable to be set",
                )
                .with_context(
                    "variable",
                    omega_error::SafeValue::Text(credential_env.clone()),
                )
            })?;
            let key = secret.to_string_lossy().into_owned();
            let (url, body) = match provider.as_str() {
                "openai" => (
                    format!("{}/chat/completions", base_url.trim_end_matches('/')),
                    json!({
                        "model": model,
                        "messages": [{"role": "user", "content": prompt}],
                        "stream": false,
                        "max_completion_tokens": 256,
                    }),
                ),
                "anthropic" => (
                    format!("{}/messages", base_url.trim_end_matches('/')),
                    json!({
                        "model": model,
                        "max_tokens": 256,
                        "messages": [{"role": "user", "content": prompt}],
                    }),
                ),
                _ => {
                    return Err(OmegaError::new(
                        "provider.family_unsupported",
                        ErrorCategory::Unsupported,
                        Retryability::AfterUserAction,
                        "unsupported live provider family",
                    ));
                }
            };
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|_| {
                    OmegaError::new(
                        "provider.client_failed",
                        ErrorCategory::Provider,
                        Retryability::Never,
                        "live HTTP client could not be built",
                    )
                })?;
            let started = std::time::Instant::now();
            let mut request = client.post(&url).json(&body);
            request = if provider == "anthropic" {
                request
                    .header("x-api-key", key)
                    .header("anthropic-version", "2023-06-01")
            } else {
                request.header("authorization", format!("Bearer {key}"))
            };
            let response = request.send().await.map_err(|_| {
                OmegaError::new(
                    "provider.live_request_failed",
                    ErrorCategory::Provider,
                    Retryability::Transient,
                    "live provider request failed",
                )
            })?;
            let status = response.status().as_u16();
            let value: serde_json::Value = response.json().await.map_err(|_| {
                OmegaError::new(
                    "provider.live_invalid_json",
                    ErrorCategory::Provider,
                    Retryability::Never,
                    "live provider response was not valid JSON",
                )
            })?;
            if status >= 400 {
                return Err(OmegaError::new(
                    "provider.live_http_error",
                    ErrorCategory::Provider,
                    Retryability::Transient,
                    "live provider returned an error status",
                )
                .with_context("status", omega_error::SafeValue::Count(status.into())));
            }
            let text = value["choices"][0]["message"]["content"]
                .as_str()
                .or_else(|| value["content"][0]["text"].as_str())
                .unwrap_or("");
            let finish = value["choices"][0]["finish_reason"]
                .as_str()
                .or_else(|| value["stop_reason"].as_str())
                .unwrap_or("unknown");
            let usage = &value["usage"];
            println!(
                "provider={} model={} status={} finish_reason={} text_chars={} input_tokens={} output_tokens={} elapsed_ms={}",
                provider,
                model,
                status,
                finish,
                text.chars().count(),
                usage["prompt_tokens"]
                    .as_u64()
                    .or_else(|| usage["input_tokens"].as_u64())
                    .unwrap_or(0),
                usage["completion_tokens"]
                    .as_u64()
                    .or_else(|| usage["output_tokens"].as_u64())
                    .unwrap_or(0),
                started.elapsed().as_millis()
            );
            Ok(())
        }
        Command::CandidateStage { source, proposal } => {
            let root =
                std::env::temp_dir().join(format!("omega-candidates-{}", std::process::id()));
            let manager = omega_candidate::CandidateManager::new(root)?;
            let proposal_id = omega_types::ImprovementId::from_str(&proposal)?;
            let id = manager.stage(proposal_id, &source)?;
            let record = manager.get(id)?;
            println!(
                "candidate={} files={} bytes={} digest={} state={:?}",
                record.id, record.files, record.bytes, record.digest, record.state
            );
            Ok(())
        }
        Command::ScaleBenchmark {
            loc,
            files,
            iterations,
        } => {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let root = std::env::temp_dir().join(format!("omega-scale-{nonce}"));
            let workload = omega_scale::generate(&root, loc, files)?;
            let result = omega_scale::benchmark(&root, &workload, iterations)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            let _ = std::fs::remove_dir_all(&root);
            Ok(())
        }
        Command::ProposalCreate {
            store,
            task,
            reason,
            evidence,
            searched,
            target,
            level,
        } => {
            let task_id = TaskId::from_str(&task)?;
            let ledger = Arc::new(Mutex::new(ProposalStore::load(&store)?));
            let api = AgentProposalApi::new(
                Arc::clone(&ledger),
                GovernanceConfig {
                    level: ImprovementLevel::from_u8(level)?,
                },
            );
            let gap = api.report_gap(
                task_id,
                None,
                parse_gap_reason(&reason)?,
                evidence,
                searched,
            )?;
            let id = ImprovementId::new();
            let proposal = ImprovementProposal::new(id, task_id, None, gap, target)
                .with_acceptance(vec!["governed validation".to_owned()]);
            let id = api.create(proposal)?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "evolution.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "proposal ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("proposal={id} state=draft store={}", store.display());
            Ok(())
        }
        Command::ProposalInspect { store, id } => {
            let proposal_id = ImprovementId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ProposalStore::load(&store)?));
            let api = AgentProposalApi::new(Arc::clone(&ledger), GovernanceConfig::default());
            let (proposal, state) = api.inspect(proposal_id)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"proposal": proposal, "state": state}))?
            );
            Ok(())
        }
        Command::ProposalTransition { store, id, state } => {
            let proposal_id = ImprovementId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ProposalStore::load(&store)?));
            TrustedProposalApi::new(Arc::clone(&ledger))
                .transition(proposal_id, parse_proposal_state(&state)?)?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "evolution.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "proposal ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("proposal={id} state={state} persisted=true");
            Ok(())
        }
        Command::ReleaseInspect { store } => {
            let ledger = ReleaseStore::load(&store)?;
            for record in ledger.records() {
                println!(
                    "release={} version={} state={:?} digest={}",
                    record.id, record.version, record.lifecycle, record.artifact_digest
                );
            }
            Ok(())
        }
        Command::ReleaseValidate {
            store,
            id,
            candidate,
            digest,
            criteria_met,
            criteria_total,
            security,
            compatibility,
        } => {
            let release_id = omega_types::ReleaseId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ReleaseStore::load(&store)?));
            TrustedReleaseGate::new(Arc::clone(&ledger)).record_validation(
                release_id,
                ValidationEvidence {
                    id: omega_types::ValidationId::new(),
                    candidate: CandidateId::from_str(&candidate)?,
                    artifact_digest: digest,
                    criteria_met,
                    criteria_total,
                    security_review_passed: security,
                    compatibility_passed: compatibility,
                    recorded_at_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                },
            )?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "release.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "release ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("release={id} lifecycle=validated persisted=true");
            Ok(())
        }
        Command::ReleaseApprove { store, id } => {
            let release_id = omega_types::ReleaseId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ReleaseStore::load(&store)?));
            TrustedReleaseGate::new(Arc::clone(&ledger)).approve(release_id)?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "release.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "release ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("release={id} lifecycle=approved persisted=true");
            Ok(())
        }
        Command::ReleaseActivate { store, id } => {
            let release_id = omega_types::ReleaseId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ReleaseStore::load(&store)?));
            TrustedReleaseGate::new(Arc::clone(&ledger)).activate(release_id)?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "release.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "release ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("release={id} lifecycle=active persisted=true");
            Ok(())
        }
        Command::ReleaseRollback { store, id } => {
            let release_id = omega_types::ReleaseId::from_str(&id)?;
            let ledger = Arc::new(Mutex::new(ReleaseStore::load(&store)?));
            TrustedReleaseGate::new(Arc::clone(&ledger)).rollback(release_id)?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "release.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "release ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("release={id} lifecycle=rolled_back persisted=true");
            Ok(())
        }
        Command::PolicyDecide {
            tool,
            decision,
            policy,
        } => {
            if decision != "allow" && decision != "deny" {
                return Err(OmegaError::new(
                    "policy.decision_invalid",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "decision must be allow or deny",
                )
                .with_context("value", omega_error::SafeValue::Text(decision.clone())));
            }
            let catalogue = Catalogue::load(Path::new("config/catalogue"))?;
            // Agent-facing ids such as `file.write` map to catalogue ids such
            // as `write_file`; resolve both before deciding.
            let resolved = if catalogue.tool(&tool).is_some() {
                tool.clone()
            } else {
                let alternative = match tool.as_str() {
                    "file.read" => "read_file".to_owned(),
                    "file.write" => "write_file".to_owned(),
                    other => other.replace('.', "_"),
                };
                if catalogue.tool(&alternative).is_some() {
                    alternative
                } else {
                    return Err(OmegaError::new(
                        "toolkit.unknown_tool",
                        ErrorCategory::Validation,
                        Retryability::Never,
                        "tool id is not in the validated catalogue",
                    ));
                }
            };
            let entry = catalogue.tool(&resolved).expect("resolved tool");
            let scope = required_scope(entry, &resolved);
            let (engine, source) = match policy {
                Some(path) => (Policy::load(&path)?, "file"),
                None => (
                    Policy::from_file(&PolicyFile {
                        version: 1,
                        allowed_tool_ids: vec![resolved.clone()],
                        allow_agent_requests: true,
                        ..Default::default()
                    })?,
                    "inline",
                ),
            };
            let operation = omega_types::OperationId::new();
            let request = AuthorizationRequest::new(operation, Origin::Agent, scope, &resolved);
            let verdict = engine.decide(&request);
            let policy_allowed = verdict.decision() == Decision::Allow;
            let authorized = decision == "allow" && policy_allowed;
            let result = json!({
                "decision": decision,
                "requested_tool": tool,
                "tool": resolved,
                "operation": operation.to_string(),
                "scope": serde_json::to_value(scope)?,
                "policy_source": source,
                "policy_version": verdict.policy_version(),
                "policy_reason": verdict.reason(),
                "policy_allowed": policy_allowed,
                "authorized": authorized,
                "reason": if authorized { "granted" } else if decision == "deny" { "user_denied" } else { verdict.reason() },
            });
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        Command::Catalogue { text, limit } => {
            let catalogue = Catalogue::load(Path::new("config/catalogue"))?;
            let (implemented, aliases, planned) = catalogue.status_counts();
            println!(
                "tools={} skills={} implemented={} aliases={} descriptor_only={}",
                catalogue.tools().len(),
                catalogue.skills().len(),
                implemented,
                aliases,
                planned
            );
            if let Some(query) = text {
                for entry in catalogue.discover_tools(&query, limit) {
                    println!("{} [{}] {}", entry.id, entry.category_title, entry.purpose);
                }
            }
            Ok(())
        }
        Command::TuiRender {
            session,
            objective,
            state,
        } => {
            let state = match state {
                Some(path) => serde_json::from_str(&fs::read_to_string(path)?)?,
                None => DashboardState::new(session, objective),
            };
            println!("{}", render(&state, &ClaymorphismTheme::default())?);
            Ok(())
        }
        Command::ProtocolHandle {
            token,
            server_token,
            method,
        } => {
            let server_token = server_token.unwrap_or_else(|| token.clone());
            let server = LocalProtocolServer::new(server_token, 4096)?;
            let request = serde_json::to_string(&RequestEnvelope {
                version: omega_protocol::PROTOCOL_VERSION,
                request_id: "cli".to_owned(),
                method,
                params: serde_json::Value::Null,
                token,
            })?;
            println!("{}", server.handle(&request)?);
            Ok(())
        }
        Command::ReleaseVerify {
            artifact,
            declared_digest,
            store,
            proposal,
            candidate,
            version,
        } => {
            let ledger = Arc::new(Mutex::new(ReleaseStore::load(&store)?));
            let id = TrustedReleaseGate::new(Arc::clone(&ledger)).register_candidate(
                ImprovementId::from_str(&proposal)?,
                CandidateId::from_str(&candidate)?,
                version,
                artifact,
                &declared_digest,
            )?;
            ledger
                .lock()
                .map_err(|_| {
                    OmegaError::new(
                        "release.poisoned",
                        ErrorCategory::Internal,
                        Retryability::Never,
                        "release ledger lock was poisoned",
                    )
                })?
                .save(&store)?;
            println!("release_id={id} state=candidate digest_verified=true persisted=true");
            Ok(())
        }
        Command::ImprovementGap {
            level,
            task,
            reason,
            evidence,
            searched,
        } => {
            let reason = parse_gap_reason(&reason)?;
            let store = Arc::new(Mutex::new(Default::default()));
            let api = AgentProposalApi::new(
                store,
                GovernanceConfig {
                    level: ImprovementLevel::from_u8(level)?,
                },
            );
            let report =
                api.report_gap(TaskId::from_str(&task)?, None, reason, evidence, searched)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Command::PluginValidate { manifest } => {
            let raw =
                blocking(move || std::fs::read_to_string(&manifest).map_err(OmegaError::from))
                    .await?;
            let parsed: PluginManifest = serde_json::from_str(&raw)?;
            parsed.validate()?;
            println!(
                "plugin={} version={} api={} requested_permissions={}",
                parsed.name,
                parsed.version,
                parsed.api_compatibility,
                parsed.requested_permissions.len()
            );
            Ok(())
        }
        Command::McpServers { config, enable } => {
            let raw = blocking(move || std::fs::read_to_string(&config).map_err(OmegaError::from))
                .await?;
            let names: Vec<String> = serde_json::from_str(&raw)?;
            let mut registry = McpRegistry::new();
            for name in names {
                registry.add(name);
            }
            if let Some(name) = enable {
                registry.enable(&name)?;
            }
            println!("{}", serde_json::to_string_pretty(&registry)?);
            Ok(())
        }
        Command::OrchestrationPlan { plan } => {
            #[derive(serde::Deserialize)]
            struct PlanFile {
                tasks: Vec<SubagentTask>,
                profiles: Vec<SubagentProfile>,
            }
            let raw =
                blocking(move || std::fs::read_to_string(&plan).map_err(OmegaError::from)).await?;
            let file: PlanFile = serde_json::from_str(&raw)?;
            let profiles: std::collections::HashMap<_, _> = file
                .profiles
                .into_iter()
                .map(|profile| (profile.id, profile))
                .collect();
            let orchestrator = Orchestrator::new(2, 16, Arc::new(PlanOnlyRunner))?;
            let ordered = orchestrator.dependency_order(&file.tasks, &profiles)?;
            for task in ordered {
                println!("{} {}", task.id, task.objective);
            }
            Ok(())
        }
        Command::BrowserCheck {
            program,
            url,
            policy,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let mut service = BrowserService::new(ExecutionController::new(), policy, 2)?;
            let id = BrowserSessionId::new();
            service
                .open(BrowserRequest {
                    id,
                    executable: program,
                    url: "about:blank".to_owned(),
                    ..Default::default()
                })
                .await?;
            service.navigate(id, url).await?;
            let dom = service.dom_snapshot(id).await?;
            let a11y = service.accessibility_snapshot(id).await?;
            let screenshot = service.screenshot(id).await?;
            let errors = service.console_errors(id).await;
            println!(
                "dom_bytes={} truncated={} a11y_nodes={} screenshot_bytes={} screenshot_sha256={} console_errors={}",
                dom.html.len(),
                dom.truncated,
                a11y.nodes.len(),
                screenshot.bytes.len(),
                screenshot.digest,
                errors.len()
            );
            service.close(id).await?;
            Ok(())
        }
        Command::BuildRun {
            root,
            program,
            policy,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let manager = BuildManager::new(ExecutionController::new(), policy);
            let plan = manager.plan(&root, program)?;
            let outcome = manager.run(&plan).await?;
            println!(
                "state={:?} exit={:?} diagnostics={} stdout_bytes={} stderr_bytes={}",
                outcome.state,
                outcome.exit_code,
                outcome.diagnostics.len(),
                outcome.stdout_bytes,
                outcome.stderr_bytes
            );
            if !outcome.success() {
                return Err(OmegaError::new(
                    "dev.build_failed",
                    ErrorCategory::Execution,
                    Retryability::Never,
                    "build did not complete successfully",
                ));
            }
            Ok(())
        }
        Command::TestRun {
            program,
            arg,
            cwd,
            policy,
        } => {
            let policy = blocking(move || Policy::load(&policy)).await?;
            let plan = CommandPlan {
                executable: program,
                args: arg,
                working_dir: cwd,
            };
            let manager = TestManager::new(ExecutionController::new(), policy);
            let outcome = manager.run(&plan).await?;
            println!(
                "state={:?} exit={:?} passed={} failed={} skipped={}",
                outcome.state,
                outcome.exit_code,
                outcome.counts.passed,
                outcome.counts.failed,
                outcome.counts.skipped
            );
            if !outcome.success() {
                return Err(OmegaError::new(
                    "dev.test_failed",
                    ErrorCategory::Execution,
                    Retryability::Never,
                    "test run did not complete successfully",
                ));
            }
            Ok(())
        }
        Command::ArtifactRecord { path, kind } => {
            let artifact = ArtifactManager::new().record(&path, kind)?;
            println!(
                "artifact_id={} digest={} bytes={}",
                artifact.id, artifact.digest, artifact.bytes
            );
            Ok(())
        }
        Command::EditorOpen { path } => {
            println!("{}", EditorService::default().open_document(&path)?);
            Ok(())
        }
        Command::RepoInspect { root, query } => {
            let index =
                blocking(move || RepositoryIndex::build(&root, IndexLimits::default())).await?;
            println!("{}", serde_json::to_string_pretty(&index.inventory())?);
            if let Some(query) = query {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&index.search(&query, 20))?
                );
            }
            Ok(())
        }
        Command::MemoryAdd {
            db,
            content,
            scope,
            project,
            provenance,
            verification,
        } => {
            let scope = parse_memory_scope(&scope)?;
            let verification = parse_verification(&verification)?;
            let project = match project {
                Some(raw) => Some(ProjectId::from_str(&raw)?),
                None => None,
            };
            let category = match verification {
                Verification::Verified => MemoryCategory::VerifiedRepositoryFact,
                Verification::Inferred => MemoryCategory::VerificationObservation,
            };
            let record =
                MemoryRecord::new(scope, project, category, content, provenance, verification)?;
            let payload = serde_json::to_string(&record)?;
            let id = record.id.to_string();
            let scope_key = serde_json::to_value(scope)?
                .as_str()
                .unwrap_or("session")
                .to_owned();
            blocking(move || {
                let db = Database::open(&db)?;
                db.save_memory(&id, &scope_key, project, &payload)
            })
            .await?;
            println!("memory_saved");
            Ok(())
        }
        Command::MemoryQuery {
            db,
            scope,
            project,
            text,
        } => {
            let scope = match scope.as_deref() {
                None => None,
                Some(value) => Some(parse_memory_scope(value)?),
            };
            let project = match project {
                Some(raw) => Some(ProjectId::from_str(&raw)?),
                None => None,
            };
            let rows = blocking(move || {
                let db = Database::open(&db)?;
                db.load_memories()
            })
            .await?;
            let mut store = MemoryStore::new();
            for row in rows {
                let record: MemoryRecord = serde_json::from_str(&row)?;
                store.add(record)?;
            }
            let results = store.query(&MemoryFilter {
                scope,
                project,
                text,
                limit: 50,
                ..Default::default()
            });
            println!("{}", serde_json::to_string_pretty(&results)?);
            Ok(())
        }
        Command::ContextAssemble {
            fragments,
            max_tokens,
        } => {
            let raw =
                blocking(move || std::fs::read_to_string(&fragments).map_err(OmegaError::from))
                    .await?;
            let fragments: Vec<ContextFragment> = serde_json::from_str(&raw)?;
            let assembler = ContextAssembler::new(max_tokens)?;
            let assembled = assembler.assemble(fragments);
            println!(
                "estimated_tokens={} dropped={:?}",
                assembled.estimated_tokens, assembled.dropped
            );
            for message in assembled.messages {
                println!("{:?}: {}", message.role, message.text_content());
            }
            Ok(())
        }
        Command::CapabilitiesDiscover {
            registry,
            text,
            limit,
        } => {
            let raw =
                blocking(move || std::fs::read_to_string(&registry).map_err(OmegaError::from))
                    .await?;
            let descriptors: Vec<CapabilityDescriptor> = serde_json::from_str(&raw)?;
            let mut registry = CapabilityRegistry::new();
            for descriptor in descriptors {
                registry.register(descriptor);
            }
            let hits = registry.discover(&DiscoveryQuery {
                text,
                limit,
                ..Default::default()
            });
            println!("{}", serde_json::to_string_pretty(&hits)?);
            Ok(())
        }
        Command::SkillsList { root } => {
            let mut registry = SkillRegistry::new();
            let discovered = registry.discover(&root)?;
            println!("{}", serde_json::to_string_pretty(&registry.metadata())?);
            println!("discovered={discovered}");
            Ok(())
        }
        Command::ProviderCheck { profile, require } => {
            let raw = blocking(move || std::fs::read_to_string(&profile).map_err(OmegaError::from))
                .await?;
            let declared: CapabilityProfile = serde_json::from_str(&raw)?;
            if let Some(name) = require {
                let requirement = match name.as_str() {
                    "streaming" => RequiredCapability::Streaming,
                    "tool_calling" => RequiredCapability::ToolCalling,
                    "structured_output" => RequiredCapability::StructuredOutput,
                    "vision" => RequiredCapability::Vision,
                    "file_input" => RequiredCapability::FileInput,
                    _ => {
                        return Err(OmegaError::new(
                            "provider.requirement_invalid",
                            ErrorCategory::Validation,
                            Retryability::Never,
                            "unknown capability requirement",
                        ));
                    }
                };
                require_capability(&declared, requirement)?;
                println!("capability verified: {name}");
            } else {
                println!("provider={} model={}", declared.provider, declared.model);
                println!(
                    "streaming={:?} tool_calling={:?} structured_output={:?}",
                    declared.capabilities.streaming,
                    declared.capabilities.tool_calling,
                    declared.capabilities.structured_output
                );
            }
            Ok(())
        }
    }
}

async fn status(config_path: Option<&Path>) -> Result<()> {
    let (config, config_source) = match config_path {
        Some(path) => (OmegaConfig::load(path)?, "file"),
        None => (OmegaConfig::default(), "defaults"),
    };
    config.validate()?;

    let limit = usize::try_from(config.max_concurrent_tasks).unwrap_or(usize::MAX);
    let mut runtime = Runtime::new(limit)?;
    let signal = runtime.subscribe();
    runtime
        .spawn("status-smoke", async move {
            let mut signal = signal;
            signal.cancelled().await;
        })
        .await?;
    let outcome = runtime.shutdown(Duration::from_millis(500)).await;

    println!("OMEGA {}", env!("CARGO_PKG_VERSION"));
    println!("domain schema version: {}", omega_types::SCHEMA_VERSION);
    println!(
        "database schema version: {}",
        omega_storage::CURRENT_SCHEMA_VERSION
    );
    println!("config source: {config_source}");
    println!("self-improvement level: {}", config.self_improvement_level);
    println!(
        "runtime smoke: tasks={} timed_out={}",
        outcome.tasks_observed, outcome.timed_out
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_all_subcommands() {
        let cli = Cli::try_parse_from(["omega", "status"]).expect("status");
        assert!(matches!(cli.command, Command::Status { .. }));

        let cli = Cli::try_parse_from(["omega", "config-validate", "--path", "omega.json"])
            .expect("config validate");
        assert!(matches!(cli.command, Command::ConfigValidate { .. }));

        let cli = Cli::try_parse_from(["omega", "db-init", "--path", "state.db"]).expect("db init");
        assert!(matches!(cli.command, Command::DbInit { .. }));

        let cli =
            Cli::try_parse_from(["omega", "event-list", "--path", "state.db", "--limit", "3"])
                .expect("event list");
        match cli.command {
            Command::EventList { limit, .. } => assert_eq!(limit, 3),
            _ => panic!("wrong subcommand"),
        }

        let cli = Cli::try_parse_from([
            "omega",
            "exec",
            "--policy",
            "policy.json",
            "--program",
            "tool.exe",
            "--arg",
            "one",
            "--arg",
            "two",
            "--timeout-ms",
            "1000",
        ])
        .expect("exec");
        match cli.command {
            Command::Exec {
                arg, timeout_ms, ..
            } => {
                assert_eq!(arg, vec!["one", "two"]);
                assert_eq!(timeout_ms, 1000);
            }
            _ => panic!("wrong subcommand"),
        }

        assert!(
            Cli::try_parse_from(["omega", "terminal-demo", "--policy", "policy.json"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "terminal-demo",
                "--policy",
                "policy.json",
                "--program",
                "shell.exe"
            ])
            .is_ok()
        );

        assert!(
            Cli::try_parse_from([
                "omega",
                "subagents-run",
                "--workspace",
                ".",
                "--tasks-file",
                "tasks.json",
                "--base-url",
                "https://api.example.com/v1",
                "--model",
                "example/model",
                "--key-file",
                "key.txt"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "harness-recursion",
                "--root",
                "harness",
                "--workspace",
                ".",
                "--task",
                "inspect",
                "--base-url",
                "https://api.example.com/v1",
                "--model",
                "example/model",
                "--key-file",
                "key.txt",
                "--surface",
                "tool_guidance",
                "--patch-path",
                "harness/tools.md",
                "--patch-file",
                "candidate.md",
                "--ledger",
                "ledger.jsonl",
                "--library",
                "library.json"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "evaluate"]).is_ok());
        assert!(
            Cli::try_parse_from(["omega", "evaluate", "--scenario", "hash_then_write"]).is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "health"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "omega",
                "proposal-create",
                "--store",
                "proposals.json",
                "--task",
                "00000000-0000-0000-0000-000000000001",
                "--reason",
                "missing_capability",
                "--evidence",
                "observed",
                "--target",
                "omega-toolkit",
                "--level",
                "1"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "proposal-transition",
                "--store",
                "proposals.json",
                "--id",
                "00000000-0000-0000-0000-000000000002",
                "--state",
                "submitted"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "release-approve",
                "--store",
                "releases.json",
                "--id",
                "00000000-0000-0000-0000-000000000003"
            ])
            .is_ok()
        );

        assert!(
            Cli::try_parse_from([
                "omega",
                "agent-live",
                "--workspace",
                ".",
                "--policy",
                "policy.json",
                "--db",
                "state.db",
                "--base-url",
                "https://api.example.com/v1",
                "--model",
                "example/model",
                "--task",
                "inspect the repo",
                "--tool-calling-source",
                "user_declared"
            ])
            .is_ok()
        );

        let cli = Cli::try_parse_from([
            "omega",
            "agent-demo",
            "--workspace",
            ".",
            "--policy",
            "policy.json",
            "--fixture",
            "model.json",
            "--task",
            "inspect the repo",
            "--db",
            "state.db",
            "--requirement",
            "read the file",
        ])
        .expect("agent demo");
        match cli.command {
            Command::AgentDemo { requirement, .. } => {
                assert_eq!(requirement, vec!["read the file"])
            }
            _ => panic!("wrong subcommand"),
        }

        assert!(
            Cli::try_parse_from([
                "omega",
                "tool-run",
                "--id",
                "read_file",
                "--args",
                "{\"path\":\"README.md\"}"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "tool-adapter-run",
                "--id",
                "container_health_check",
                "--docker",
                "docker.exe"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "tool-async-run",
                "--id",
                "browser_dom",
                "--program",
                "chrome.exe"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "tool-audit"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "omega",
                "provider-live",
                "--provider",
                "openai",
                "--base-url",
                "https://api.openai.com/v1",
                "--model",
                "gpt-4o-mini",
                "--prompt",
                "hello"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "candidate-stage",
                "--source",
                ".",
                "--proposal",
                "00000000-0000-0000-0000-000000000001"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "scale-benchmark",
                "--loc",
                "10000",
                "--files",
                "100"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "policy-decide",
                "--tool",
                "file.write",
                "--decision",
                "allow"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "catalogue", "--text", "read_file"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "omega",
                "tui-render",
                "--session",
                "s1",
                "--objective",
                "task"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "protocol-handle",
                "--token",
                "t",
                "--method",
                "ping"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "release-verify",
                "--artifact",
                "release.bin",
                "--declared-digest",
                "0123456789abcdef",
                "--store",
                "releases.json",
                "--proposal",
                "00000000-0000-0000-0000-000000000001",
                "--candidate",
                "00000000-0000-0000-0000-000000000002"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "improvement-gap",
                "--level",
                "1",
                "--task",
                "00000000-0000-0000-0000-000000000001",
                "--reason",
                "missing_capability",
                "--evidence",
                "searched 12"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from(["omega", "plugin-validate", "--manifest", "plugin.json"]).is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "mcp-servers", "--config", "servers.json"]).is_ok());
        assert!(
            Cli::try_parse_from(["omega", "orchestration-plan", "--plan", "plan.json"]).is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "browser-check",
                "--program",
                "chrome.exe",
                "--url",
                "http://127.0.0.1:1",
                "--policy",
                "policy.json"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "build-run",
                "--root",
                ".",
                "--program",
                "cargo",
                "--policy",
                "policy.json"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "test-run",
                "--program",
                "cargo",
                "--cwd",
                ".",
                "--policy",
                "policy.json"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "artifact-record",
                "--path",
                "file.bin",
                "--kind",
                "build"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "editor-open", "--path", "file.rs"]).is_ok());
        assert!(Cli::try_parse_from(["omega", "repo-inspect", "--root", "."]).is_ok());
        assert!(
            Cli::try_parse_from([
                "omega",
                "memory-add",
                "--db",
                "state.db",
                "--content",
                "preference"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "memory-query",
                "--db",
                "state.db",
                "--scope",
                "project"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from(["omega", "context-assemble", "--fragments", "fragments.json"])
                .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "omega",
                "capabilities-discover",
                "--registry",
                "caps.json",
                "--text",
                "read"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["omega", "skills-list", "--root", "skills"]).is_ok());

        let cli = Cli::try_parse_from([
            "omega",
            "provider-check",
            "--profile",
            "capabilities.json",
            "--require",
            "tool_calling",
        ])
        .expect("provider check");
        match cli.command {
            Command::ProviderCheck { require, .. } => {
                assert_eq!(require.as_deref(), Some("tool_calling"))
            }
            _ => panic!("wrong subcommand"),
        }
    }

    #[test]
    fn unknown_subcommand_is_rejected() {
        assert!(Cli::try_parse_from(["omega", "destroy-everything"]).is_err());
    }

    #[test]
    fn transport_failures_are_not_counted_as_argument_errors() {
        // The audit counted every error that was not
        // `toolkit.external_dependency_required` as `invalid_arguments`. A
        // transient DNS or connection failure in a search handler therefore
        // reported `invalid_arguments=1`, which reads as "a tool was called
        // wrongly" when nothing about the call was wrong.
        let flaky = OmegaError::new(
            "toolkit.http_failed",
            ErrorCategory::Provider,
            Retryability::Transient,
            "authorized HTTP request failed",
        );
        assert!(is_transport_failure(&flaky));

        let raced = OmegaError::new(
            "toolkit.http_too_large",
            ErrorCategory::Resource,
            Retryability::Never,
            "response exceeds the configured byte limit",
        );
        assert!(is_transport_failure(&raced));

        let denied = OmegaError::new(
            "network.egress_denied",
            ErrorCategory::Authorization,
            Retryability::Never,
            "destination is not permitted by the network policy",
        );
        assert!(
            !is_transport_failure(&denied),
            "a policy denial is a real finding, not flakiness"
        );

        let wrong_args = OmegaError::new(
            "toolkit.invalid_arguments",
            ErrorCategory::Validation,
            Retryability::Never,
            "tool arguments are invalid",
        );
        assert!(
            !is_transport_failure(&wrong_args),
            "an argument error must still count as invalid_arguments"
        );
    }
}
