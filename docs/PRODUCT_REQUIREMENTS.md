# OMEGA product requirements (condensed)

Source: the governing directive supplied by the user. Requirement identifiers below are stable and are reused in [ACCEPTANCE_MATRIX.md](ACCEPTANCE_MATRIX.md). Status is recorded only in the matrix, never here.

## PR-CORE — core product

- PR-CORE-01: Understand user requirements, investigate repositories, discover documentation, design architecture, plan tasks.
- PR-CORE-02: Implement and edit code, execute authorized commands, build, debug, test.
- PR-CORE-03: Inspect GUIs and test web applications through a browser.
- PR-CORE-04: Coordinate constrained subagents and maintain persistent project knowledge.
- PR-CORE-05: Verify work and produce evidence-backed reports.
- PR-CORE-06: Detect capability gaps, prepare improvements, integrate explicitly approved improvements, and resume the original task.

## PR-LOCAL — local-first and ownership

- PR-LOCAL-01: No mandatory backend/account/cloud DB/hosted orchestration/analytics/telemetry.
- PR-LOCAL-02: Disclose what is transmitted to configured providers; offline functionality where possible.
- PR-LOCAL-03: User controls projects, data, provider config, credentials, capabilities, permissions, budgets, proposals, releases, backups, history.
- PR-LOCAL-04: Export and delete user data.

## PR-PROVIDER — provider gateway

- PR-PROVIDER-01: OpenAI-compatible Chat Completions, OpenAI Responses, Anthropic Messages, Gemini-compatible, configurable OpenAI-compatible endpoints, local model servers.
- PR-PROVIDER-02: Track actual model capabilities with provenance; overrides allowed; never infer from names.
- PR-PROVIDER-03: Canonical request/response models; normalize messages, tools, images, usage, errors, streaming events, completion reasons.
- PR-PROVIDER-04: Streaming parsers, bounded retries with jitter, timeouts, cancellation, connection reuse, auth diagnostics, partial-stream handling.
- PR-PROVIDER-05: OS credential storage; no raw credentials in model context, plugins, ordinary logs, or agent commands.
- PR-PROVIDER-06: Explicit routing; never silently switch provider when privacy/cost/data-sharing changes.

## PR-AGENT — runtime and planning

- PR-AGENT-01: Explicit task state machine with states from directive section 11.
- PR-AGENT-02: Structured, schema-validated actions; no unrestricted natural-language privileged actions.
- PR-AGENT-03: Modes (chat, research, planning, development, review, debugging, verification) that do not bypass authorization.
- PR-AGENT-04: Progress tracking, repeated-failure detection, bounded attempts, truthful partial results.
- PR-AGENT-05: Hierarchical plans, dependency graph, cycle detection, acceptance criteria, checkpoints, replanning with history.

## PR-CONTEXT — context engineering

- PR-CONTEXT-01: Prioritized sources with trusted constraints first; untrusted sources tagged as data.
- PR-CONTEXT-02: Explicit budgets for instructions/conversation/repo/tool schemas/skills/output/memory/subagents; estimated and actual usage reported separately.
- PR-CONTEXT-03: Staged progressive disclosure (A-E); no full tool catalog or skill dump.
- PR-CONTEXT-04: Structured compaction preserving requirements, state, decisions, defects, references, approvals, evidence.
- PR-CONTEXT-05: Bounded output with pagination and artifact references, no silent meaning-changing truncation.

## PR-CAP — capability system

- PR-CAP-01: Unified registry for tools/skills/plugins/workflows/adapters/resources/subagent profiles with full descriptor metadata.
- PR-CAP-02: Registration, discovery, filtering, ranking, dependency resolution, version compatibility, deactivation, revocation, quarantine, deprecation.
- PR-CAP-03: Discovery separated from permission to execute; deterministic discovery first; structured capability-gap result.
- PR-CAP-04: Built-in tool families per directive section 16; skills per section 17 with SKILL.md compatibility; versioned plugins per section 18; MCP client per section 19.

## PR-EXEC — execution, terminal, platform

- PR-EXEC-01: One execution controller for all managed subprocesses with validation, origin, workspace, authorization, resources, tracking, cancellation, persistence.
- PR-EXEC-02: Structured arguments preferred; no unrestricted command path; sanitized environment.
- PR-EXEC-03: Cross-platform PTY/ConPTY terminal engine with bounded scrollback, resize, detach/attach, process-tree termination.
- PR-EXEC-04: Fail closed when isolation guarantee unavailable; documented platform limitations.

## PR-AUTH — security and authorization

- PR-AUTH-01: Centralized decisions considering origin, intent, project, operation, resource, permissions, policy, approval, budget, risk.
- PR-AUTH-02: Decisions Allow/Deny/RequireApproval/Unsupported; permission scopes enumerated in directive section 23.
- PR-AUTH-03: Approvals bound to request digest, scope, policy version, expiry; replay/modification rejected.
- PR-AUTH-04: Agent cannot approve itself or elevate itself/subagents; no agent tool for supervisor administration.

## PR-DATA — persistence, events, memory, repo intelligence

- PR-DATA-01: Versioned migrations, transactions, FK enforcement, indexes, retention, crash recovery, backup/restore, migration tests.
- PR-DATA-02: Typed events with envelope fields, bounded delivery, idempotency, duplicate detection, retry limits, dead-letter, replay; no exactly-once claim.
- PR-DATA-03: Memory scopes and categories with provenance/confidence/retention; verified facts separated from inferences; project isolation; no credentials.
- PR-DATA-04: Repository inventory, symbols, imports, diagnostics, incremental indexing, stale-index detection; source files authoritative.

## PR-EVOLVE — governed self-improvement

- PR-EVOLVE-01: Evidence-backed capability-gap classification distinguishing at least the eleven causes in directive section 35.
- PR-EVOLVE-02: Typed improvement proposals with the full field set and the lifecycle in section 36; no arbitrary transitions.
- PR-EVOLVE-03: Levels 0-3; no level grants release authority to the model.
- PR-EVOLVE-04: Candidate workspace separated from active installation; no signing authority, supervisor credentials, or unrelated secrets.
- PR-EVOLVE-05: Validation bound to exact candidate revision/digest; reviews invalidated on change.
- PR-EVOLVE-06: Human approval required; rejected candidates stay inactive; rollback verified; original task resumes from a valid checkpoint.

## PR-QUALITY — verification, tests, performance, release

- PR-QUALITY-01: Verification engine records exact command, environment, revision, config, times, exit status, output, artifacts, counts, limitations.
- PR-QUALITY-02: Unit/integration/E2E/property/fuzz/failure-injection tests per directive section 47.
- PR-QUALITY-03: Security negative tests per section 48.
- PR-QUALITY-04: Reproducible evaluation suite with 20 tasks and the metrics in section 49.
- PR-QUALITY-05: Benchmarks with documented hardware profiles, p50/p95/p99 where meaningful; before/after optimization.
- PR-QUALITY-06: Supply-chain management: lockfile, MSRV, license/advisory checks, SBOM, provenance.
- PR-QUALITY-07: Release with verified platform builds, checksums, applicable signatures, notices, known limitations, recovery instructions.

## PR-UI — interfaces

- PR-UI-01: CLI with the commands in section 45; TUI with minimal flat/light claymorphism visual direction; versioned local client protocol with access control.
- PR-UI-02: Core functionality independent of presentation; no separate agent engine per UI.

## UI direction

Minimal, flat, light claymorphism: soft neutral background, low-contrast elevated surfaces, subtle diffuse shadows, restrained accent, generous spacing, no heavy gradients or skeuomorphic depth. Accessibility and readable streaming output take priority over decoration. This is a presentation requirement only; it must not influence core architecture.
