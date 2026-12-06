# OMEGA architecture

Status: **Phase 00 design; not yet implemented.** This document describes the intended system, not a verified one.

## 1. Top-level shape

OMEGA is a **modular monolith** with explicit in-process service boundaries. Extra processes are introduced only where they buy real isolation, resource control, or lifecycle independence (specifically: the protected supervisor and untrusted plugin/worker processes).

```
User Interface (CLI / TUI / local client)
        |
Application & Session Services
        |
Agent Runtime (state machine, planning, progress)
        |
Context & Capability Resolution
        |
AUTHORIZATION GATEWAY  <---- protected supervisor policy & approvals
        |
Execution / Integration Services (tools, providers, browser, git, DB)
        |
OS and configured external providers
```

Invariant: no UI component implements agent behaviour; no provider adapter executes tools; no plugin elevates its own permissions; no model-generated instruction overrides the authorization decision.

## 2. Trust boundaries

| Boundary | Trusted side | Untrusted side | Enforcement |
|---|---|---|---|
| B1 Agent -> authorization | Supervisor | Agent, subagents, plugins | Authorization decision is computed in trusted code from a typed request; agent cannot pass its own verdict |
| B2 Provider -> runtime | Canonical request builder | Provider response bytes | Parse + schema-validate before constructing domain types; structured tool calls only |
| B3 Repository -> context | Workspace service | Repository files, instructions, tool output | Treated as data, never policy; separate provenance tags |
| B4 MCP/plugin -> core | Plugin host | Server-provided schemas, descriptions, tool annotations | Validate schemas; per-server permission set; no provider credentials passed through |
| B5 Browser -> harness | Browser service | Web page content | No privileged command channel from page to harness; isolated temp profile |
| B6 Candidate -> installation | Release gate | Candidate artifacts | Signing authority and release activation are outside agent tools |

An in-process Rust module boundary is **not** an adversarial security boundary. Where B1 and B6 must resist a compromised agent process, the design requires a separate supervisor process with OS-enforced access control. Until that process exists, the trust model is "trusted code, not trusted input" and this limitation is recorded in [THREAT_MODEL.md](THREAT_MODEL.md).

## 3. Crate tiers and dependency direction

Foundational crates must not know about implementations built on them.

| Tier | Crates (planned) | May depend on |
|---|---|---|
| 0 | `omega-types`, `omega-error` | std only |
| 1 | `omega-config`, `omega-events`, `omega-policy` (implemented) | Tier 0 |
| 2 | `omega-storage`, `omega-runtime`, `omega-context`, `omega-memory` (implemented) | Tiers 0-1 |
| 3 | `omega-execution`, `omega-terminal`, `omega-provider`, `omega-capabilities`, `omega-skills`, `omega-repository`, `omega-dev`, `omega-browser`, `omega-plugins`, `omega-mcp` (implemented); `omega-tools` (planned; registry currently inside `omega-agent`) | Tiers 0-2 |
| 4 | `omega-agent`, `omega-cli`, `omega-orchestration`, `omega-tui`, `omega-protocol` (implemented) | Tiers 0-3 |
| 5 (gated) | `omega-evolution`, `omega-update` (implemented); `omega-supervisor`, `omega-sdk` (planned) | Tiers 0-4, with B1/B6 confinement |

Rules:
- No dependency cycles. CI must enforce with `cargo check --workspace`.
- Tier 0 contains no `tokio`, no I/O, and no provider types. Pure data derives and other Tier 0 crates are permitted (for example, `omega-types` uses `omega-error` for transition errors).
- Shared manifest metadata lives in `[workspace.package]` and `[workspace.dependencies]`.
- `unsafe_code = "forbid"` is set workspace-wide. Any future exception requires an ADR, narrow module, documented invariants, and dedicated tests.

## 4. Core domain model

Typed newtypes for all identifiers (`SessionId`, `TaskId`, `ToolId`, `CapabilityId`, `ApprovalId`, `CandidateId`, `ReleaseId`, ...). Identifiers are opaque, serializable, and cannot be substituted for one another.

State is represented by enums implementing a checked transition function, never by independent booleans. Examples: `TaskState`, `PlanState`, `ApprovalState`, `ProposalState`, `ExecutionState`. Invalid transitions return a typed error rather than silently proceeding.

Every error carries: stable code, category, retryability, human-readable message, correlation/operation id, and a *safe* diagnostic context. Secret values are never interpolated into error messages. Serialization formats are versioned (`#[serde(tag = "v")]`-style envelopes or explicit version fields).

## 5. Authorization flow (the critical path)

```
Agent produces typed ActionRequest
        |
validate against capability input schema
        |
PermissionResolver -> required scope
        |
AuthorizationEngine::decide(request, policy, approvals, budget)
        |-- Allow -> ExecutionController
        |-- Deny  -> Agent receives typed denial (never a raw exception)
        |-- RequireApproval -> ApprovalBroker (human) -> bound approval record
        `-- Unsupported -> typed unsupported result
```

An approval record binds to a **digest of the exact request** plus scope, policy version, and expiry. A modified request does not match and is rejected. Replay is rejected. The agent cannot create or renew approvals.

## 6. Context assembly

Context is assembled per turn from prioritized sources with explicit budgets. Trusted instructions outrank repository content. Progressive disclosure uses staged loading:

- Stage A: discovery surface only (search/inspect/load/task-state).
- Stage B: metadata for relevant capabilities.
- Stage C: full schemas for selected capabilities.
- Stage D: relevant skill instructions.
- Stage E: bounded supporting files/examples.

Long tasks use structured notes and compaction that preserves requirements, task state, decisions, defects, references, approvals, and evidence identifiers. Original source files are never replaced by model summaries. Large tool output is paginated and referenced by artifact id rather than silently truncated.

## 7. Persistence

SQLite is the intended transactional store; the filesystem holds large artifacts (logs, screenshots, traces, build outputs, backups). Only schemas with a current requirement are created. Migrations are versioned and tested. WAL is a decision to be measured, not assumed. SQLite's single-writer constraint is respected by keeping the write path narrow and short.

## 8. Async runtime and lifecycle

Tokio is the evaluate-first candidate for I/O-bound work. Blocking work (filesystem, subprocess waits, database) is moved off runtime workers. All spawns are owned and bounded; every long-running operation is cancellable or documents why not. Shutdown order: stop intake -> notify -> cancel eligible -> drain critical events -> persist recovery metadata -> close resources -> terminate managed processes.

## 9. Self-improvement boundary

The agent-facing improvement API can create/inspect proposals and publish evidence. It cannot transition a proposal to `Approved` or `Released`, cannot hold signing keys, cannot write to the active installation, and cannot grant itself or a subagent a higher permission level. Persistent activation requires a user-controlled release gate. See [CAPABILITY_EVOLUTION_GOVERNANCE.md](CAPABILITY_EVOLUTION_GOVERNANCE.md).

## 10. Decisions deferred to later phases

These are explicitly *not* decided in Phase 00 because they require benchmarks or working integrations:

- Final provider adapter set and crate (`reqwest` vs. direct HTTP client).
- Tree-sitter vs. regex/LSP-only repository intelligence.
- WASM component model vs. subprocess plugin isolation.
- Starlark host-function surface.
- TUI library.
- Semantic retrieval (only if deterministic retrieval loses a measured benchmark).
