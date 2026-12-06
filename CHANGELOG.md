# Changelog

All notable changes to OMEGA are documented here. Unreleased changes are grouped under `Unreleased` with the phase that produced them. Each entry links to evidence in the relevant phase report.

## Unreleased

### Release readiness â€” Developer Preview (2026-12-07)

- Added `docs/SECURITY.md`, `docs/RELEASE_NOTES.md`, and updated `docs/RELEASE_PROCESS.md` with current gates, artifact verification and disclosed limitations.
- Added `scripts/release_manifest.ps1`, `scripts/release_check.ps1` and `scripts/dev_signing.ps1`. The signing key is development-only, stored outside the repository, and explicitly labelled as not a release authority.
- Added `scripts/supply_chain.ps1` to the required quality gate.
- Current evidence: 186 tests passed, `scripts/verify.ps1` exit 0, Docker 29.10.1.

### Phase 00 â€” Research and architecture (2026-12-01)

- Inspected the host environment. No pre-existing OMEGA Rust repository was found; the similarly named directories in the user profile are unrelated Android/tooling projects and were left untouched.
- Installed and verified the Rust toolchain (`rustc`/`cargo` 1.100.1, host `x86_64-pc-windows-msvc`). A standalone binary was compiled and executed successfully.
- Added `docs/PRODUCT_REQUIREMENTS.md`, `docs/RESEARCH_REPORT.md`, `docs/ARCHITECTURE.md`, `docs/THREAT_MODEL.md`, `docs/DATA_MODEL.md`, `docs/DATA_OWNERSHIP.md`, `docs/DEPENDENCY_DECISIONS.md`, `docs/CAPABILITY_EVOLUTION_GOVERNANCE.md`, `docs/PLATFORM_SUPPORT.md`, `docs/ACCEPTANCE_MATRIX.md`.
- Added project policy files: `README.md`, `SECURITY.md`, `CONTRIBUTING.md`, `AGENTS.md`, `LICENSE` (Apache-2.0).
- Recorded that the product name is OMEGA (user correction from the directive's placeholder "REVA") before any code was written.

No functional software was implemented in Phase 00. No feature, security, or performance claim is made for this phase.

### Phase 01 â€” Rust foundation (2026-12-01)

- Added a seven-crate virtual Cargo workspace with inherited metadata, `resolver = "3"`, and workspace-wide `unsafe_code = "forbid"`.
- Added `omega-error`: stable codes, categories, retryability, safe diagnostic context, and non-leaking conversions from I/O and JSON errors.
- Added `omega-types`: 30 typed identifiers, checked task-state transitions, SHA-256 request digests, one-shot approvals with replay rejection, and versioned envelopes.
- Added `omega-config`: validated JSON configuration with no credential fields and rejection of credentials embedded in provider URLs.
- Added `omega-events`: typed envelopes, bounded deduplicating in-memory log.
- Added `omega-storage`: idempotent SQLite migrations with checksummed ledger and event persistence.
- Added `omega-runtime`: semaphore-bounded task spawning, cooperative cancellation, ordered shutdown, and abort-after-grace.
- Added `omega-cli` with `status`, `config-validate`, `db-init`, and `event-list`.
- Added `scripts/verify.ps1`, two ADRs, and the Phase 01 report.
- Verified: 24 tests passed; fmt, check, clippy (`-D warnings`), and release build exited 0; four CLI commands executed successfully.

This phase is a foundation, not a working coding agent. No provider, agent loop, authorization engine, tool registry, terminal, browser, plugin, or release system exists yet.

### Phase 02 â€” Execution and terminal (2026-12-01)

- Completed primary-source research on ConPTY, Job Objects, `portable-pty` and `command-group`; recorded as R8-R11.
- Added `omega-policy`: default-deny authorization, exact canonical executable grants, execution permits bound to request digests, untrusted-origin denial.
- Added `omega-execution`: one controlled subprocess path with structured arguments, cleared environment with explicit key allow-list, bounded output with explicit truncation, cancellation and process-group termination.
- Added `omega-terminal`: PTY/ConPTY sessions via `portable-pty`, bounded scrollback, resize, bounded reader channel, session cleanup, raw untrusted output.
- Added `exec` and `terminal-demo` CLI commands, both requiring a policy grant.
- Added `docs/EXECUTION_ENGINE.md`, `docs/TERMINAL_ENGINE.md`, ADR-0003 and ADR-0004.
- Verified: 35 tests passed; all gates exited 0; live Windows process reported exit code 0 with a process group id; live ConPTY session produced bounded output; empty-policy execution was denied with exit 1.

Process groups and Job Objects provide lifecycle control only. No sandbox is claimed. No agent loop, provider gateway, build manager, or tool registry was added.

### Phase 03 â€” Provider gateway (2026-12-01)

- Added `omega-provider` with canonical request/response/tool/stream models, provider-independent adapter trait, and explicit routing without silent switching.
- Added capability assertions with provenance; conservative unknowns; capability checks before any network call.
- Added opaque credential references and redacting secret stores; secrets only enter HTTP headers.
- Added bounded retries with exponential backoff, request cancellation, timeouts, and a fragment-tolerant SSE decoder.
- Added OpenAI-compatible Chat Completions adapter (complete and streaming) and Anthropic Messages adapter (non-streaming; streaming returns typed unsupported).
- Added `provider-check` CLI command for offline capability inspection and enforcement.
- Added `docs/PROVIDER_GATEWAY.md` and ADR-0005.
- Verified: 61 tests passed, all gates exited 0, four loopback HTTP integration tests passed, CLI accepted a declared capability and rejected an undeclared one.

No hosted provider was contacted. Responses API, Gemini, OS credential storage, and live-provider verification remain unimplemented or blocked. No agent loop was added.

### Phase 04 â€” Basic agent runtime / first vertical slice (2026-12-02)

- Added `omega-agent`: task state machine, bounded turn loop, context budgeting, structured tool calls, evidence records, and checkpoints.
- Added `ToolPermit` and workspace-scope authorization to `omega-policy`; every tool call binds to an exact canonical path and registered tool id.
- Added a minimal read-only tool registry (`workspace.list`, `file.read`, `file.search`) with path containment and bounded output.
- Added SQLite schema version 2 with `agent_tasks` and `agent_checkpoints` plus save/load/list operations.
- Added a feature-gated deterministic `FixtureModel` and the `agent-demo` CLI command.
- Added `docs/AGENT_RUNTIME.md` and the Phase 04 report.
- Verified: 72 tests passed, all gates exited 0, positive CLI run completed with evidence/checkpoints, negative CLI run rejected an unregistered tool and left the file unchanged.

The loop is deterministic and fixture-driven; no hosted provider was contacted. Write/edit tools, planning graphs, and subagents are not yet present.

### Phase 05 â€” Capability infrastructure (2026-12-02)

- Added `omega-capabilities` with full descriptors, deterministic metadata-only discovery, structured gap classification, lifecycle control and dependency-cycle detection.
- Added `omega-skills` with SKILL.md-compatible frontmatter parsing, name/description validation, progressive metadata/body loading and resource indexing.
- Added `file.write` with SHA-256 base-version checks, conflict detection and atomic rename; every call requires a WorkspaceWrite permit.
- Added `capabilities-discover` and `skills-list` CLI commands and safe serialization diagnostics.
- Added `docs/CAPABILITY_SYSTEM.md` and the Phase 05 report.
- Verified: 80 tests passed, all gates exited 0, CLI discovery returned scored metadata, skills metadata was listed, and a write run completed with `steps=1`, `evidence=4`, `checkpoints=1` and the expected file change.

Plugin, MCP and workflow runtimes remain unimplemented.

### Phase 06 â€” Repository intelligence and memory (2026-12-02)

- Added `omega-repository` with bounded inventory, language detection, lightweight symbols, stale-index signatures and deterministic search.
- Added `omega-memory` with scope isolation, provenance, verified/inferred classes, retention and export/import.
- Added `omega-context` with prioritized assembly, untrusted labelling and structured compaction records.
- Added SQLite schema version 3 with memory persistence.
- Added `repo-inspect`, `memory-add`, `memory-query` and `context-assemble` CLI commands.
- Added `docs/REPOSITORY_INTELLIGENCE.md`, `docs/CONTEXT_ENGINEERING.md` and the Phase 06 report.
- Verified: 92 tests passed, all gates exited 0, CLI reported 85 indexed files, persisted a memory record through SQLite, and assembled context with untrusted labelling.

Tree-sitter, LSP, semantic retrieval and automatic compaction remain unimplemented.

### Phase 07 â€” Development ecosystem (2026-12-02)

- Added `omega-dev` with build/test detection and execution through the shared authorization gateway, exact exit-status reporting, bounded diagnostics, artifact digests, development-server lifecycle and editor-facing document APIs.
- Added `build-run`, `test-run`, `artifact-record` and `editor-open` CLI commands.
- Fixed a real authorization bug where structured arguments made an executable grant unresolvable.
- Added `docs/DEVELOPMENT_ECOSYSTEM.md` and the Phase 07 report.
- Verified: 100 tests passed, all gates exited 0, CLI executed an authorized test, recorded an artifact digest and opened a bounded document.

DAP debugging, log streaming and external editor transport remain unimplemented.

### Phase 08 â€” Browser integration (2026-12-02)

- Added `omega-browser` with real CDP sessions, isolated temporary profiles, navigation, DOM/accessibility snapshots, bounded screenshots with digests, and console/exception capture.
- Added `browser-check` CLI command and `docs/BROWSER_ENGINE.md`.
- Verified against a local page in headless Chrome: 141 DOM bytes, 6 accessibility nodes, 8,410 screenshot bytes with SHA-256, 2 console errors.
- Added `tokio-tungstenite` and `base64` dependencies.

### Phase 10 groundwork â€” Bounded orchestration (2026-12-02)

- Added `omega-orchestration` with explicit subagent profiles, dependency ordering, cycle detection, bounded concurrency, deadlines and digest-bound distilled results.
- Replaced an initial unsafe raw-pointer runner sharing with `Arc<dyn SubagentRunner>` to honor the workspace `unsafe_code = forbid` policy.
- Added `orchestration-plan` CLI command, `docs/ORCHESTRATION.md` and 3 tests.
- Full workspace: 106 tests passed, all gates exited 0.

### Phase 09 â€” Plugins and MCP (2026-12-02)

- Added `omega-plugins` with versioned manifests, validation, explicit permission grants and lifecycle control.
- Added `omega-mcp` with JSON-RPC capability negotiation, untrusted tool descriptions, and tool calls requiring `McpToolCall` policy permits.
- Added `plugin-validate` and `mcp-servers` CLI commands and `docs/PLUGIN_SDK.md`.
- Verified: 112 tests passed, all gates exited 0; CLI validated a manifest and reported per-server consent state.

WASM/WASI runtime isolation and real MCP transports remain unimplemented.

### Phase 11 â€” Improvement governance (2026-12-03)

- Added `omega-evolution` with permission levels 0-3, evidence-backed gap classification, typed improvement proposals, checked lifecycle transitions, separated agent/trusted APIs, and task continuation records.
- Added `improvement-gap` CLI command and `docs/SELF_IMPROVEMENT.md`.
- Verified: 117 tests passed, all gates exited 0; level 1 produced a classified gap report and level 0 returned `evolution.disabled`.

Supervisor process isolation and signed release integration remain unimplemented.

### Phase 12 â€” Candidate verification and release integration (2026-12-03)

- Added `omega-update` with SHA-256 artifact verification, candidate-bound validation evidence, explicit approval/activation, rollback safety against known-vulnerable versions and a read-only agent release view.
- Added `release-verify` CLI command and `docs/UPDATE_AND_RECOVERY.md`.
- Verified: 121 tests passed, all gates exited 0; correct digest accepted, wrong digest rejected.

TUF-style signed metadata and a protected supervisor process remain unimplemented.

### Phase 13 â€” User interfaces and interoperability (2026-12-03)

- Added `omega-tui` with a minimal flat/light claymorphism bounded dashboard renderer.
- Added `omega-protocol` with versioned JSON envelopes, token access control and a loopback server.
- Added `tui-render` and `protocol-handle` CLI commands and `docs/USER_INTERFACES.md`.
- Verified: 127 tests passed, all gates exited 0; dashboard rendered and unauthorized protocol request rejected.

Interactive TUI widgets and desktop/web clients remain unimplemented.

### Phase 14 â€” Performance baseline (2026-12-03)

- Added `omega-bench` with reproducible p50/p95/p99 measurement for capability discovery, context assembly, repository indexing and bounded tool reads.
- Recorded measured host metadata and baseline results in `docs/BENCHMARKS.md`; no optimization was claimed.
- All gates continued to pass.

### Phase 15 â€” Comprehensive integration (2026-12-03)

- Added `omega-integration` with five cross-subsystem tests: end-to-end task with repository/memory/checkpoint, hallucinated-tool failure injection, security regressions, migration idempotence and improvement lifecycle.
- Full workspace: 132 tests passed, all gates exited 0.

### Phase 16 â€” Production release (2026-12-03)

- Added `scripts/release.ps1`, `THIRD_PARTY_NOTICES.md`, `docs/RELEASE_PROCESS.md`.
- Generated `dist/manifest.json` with SHA-256 digests for `omega-cli.exe` and `omega-bench.exe`.
- Release gate ran all quality checks before packaging; no signatures or cross-platform artifacts are claimed.

### Phase 17 â€” Complete tools & skills catalogue (2026-12-03)

- Parsed the supplied 46-page PDF into validated JSON: 468 tools, 347 skills, 171 starred differentiators, 24/17 categories.
- Added `omega-catalogue` with schema-bearing descriptors, deterministic discovery and explicit implementation status (83 aliases, 385 descriptor-only).
- Generated 347 SKILL.md packages and verified all of them with `omega-skills`.
- Added `catalogue` CLI command and `docs/CATALOGUE.md`.
- Full workspace: 136 tests passed, all gates exited 0.

### Phase 18 â€” Unified tool execution (2026-12-04)

- Added `omega-toolkit` with one authorized execution path for all 468 catalogue ids: local handlers, extended build/SBOM/analysis handlers and bounded HTTP research handlers.
- Added `tool-run` and `tool-audit` CLI commands and `docs/TOOLKIT.md`.
- Fixed a live safety defect: `tool-audit` no longer mutates the real workspace, and destructive file tools require `confirm: true`.
- Measured coverage: 174 executed, 269 external dependency required, 25 insufficient-argument outcomes; real calculator and HTTP fetch executions verified.
- Full workspace gates passed.

### Phase 20 â€” Container and service adapters (2026-12-04)

- Added `omega-adapters` with 22 wired catalogue tools, real Docker CLI execution through the authorized controller, and local state adapters.
- Added `AdapterInvocation` permit scope and `tool-adapter-run` CLI command.
- Reduced audit invalid arguments from 25 to 0 with complete benign fixtures and per-tool fixture restoration.
- Verified real Docker command execution; daemon unavailable on this host and reported honestly.
- Audit: executed=199, async_wired=34, adapter_wired=22, remaining_external=213, invalid_arguments=0.
- Extended with 13 Git read-only adapters and deterministic math/testing/security/document handlers: executed=225, adapter_wired=35, remaining_external=174, invalid_arguments=0.
- Docker daemon started by the user; `container_health_check` now returns exit 0 with server version 29.9.3 and the test asserts it.
- Added a gated `provider-live` CLI command that reads credentials only from an environment variable and reports normalized status/usage/finish reason without printing the key.

### Phase 21 â€” Complete tool execution coverage (2026-12-04)

- Added SQLite database tools, source-level code intelligence, process/network/hardware/agent/MCP tools, and expanded async CDP and adapter families.
- Wired Git mutating commands and Cargo build/test/package commands through the authorized controller with explicit confirmation.
- `omega tool-audit` now reports: executed=354, async_wired=64, adapter_wired=53, remaining_external=0, invalid_arguments=0.
- Full workspace: 144 tests passed, all gates exited 0.

### Phase 19 â€” Async tool execution (2026-12-04)

- Added `omega-toolkit-async` with 34 wired browser CDP, profiler and debugger catalogue tools behind an authorized async API.
- Extended `omega-browser` with JavaScript evaluation, DOM interaction and CDP performance metrics.
- Added `tool-async-run` CLI command; `tool-audit` now reports async-wired and remaining-external counts.
- Verified: real browser session opened via CLI; 2 async tests passed; external count reduced from 269 to 235.
- Full workspace gates passed.

