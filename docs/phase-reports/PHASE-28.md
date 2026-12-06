# Phase 28 report — Build out the remaining locally implementable directive items

Date: 2026-12-06. Status: complete for the items below; remaining gaps listed explicitly.

## 1. Objective

Build the non-UI missing pieces identified by the directive audit, in dependency order, with evidence.

## 2. Implemented components

### Missing documentation
- `docs/APPROVAL_MODEL.md` — real approval scope, digest binding, CLI semantics and limits.
- `docs/TESTING_STRATEGY.md` — test layers and explicit gaps.
- `docs/SUPERVISOR_BOUNDARY.md` — what the supervisor protects and what it does not.

### Agent modes (`omega-agent`)
- `AgentMode`: Chat, Research, Planning, Development, Review, Debugging, Verification.
- Modes narrow offered tools and add a system-prompt directive; a mode-requested tool outside
  its capability set fails with `agent.mode_tool_denied` before execution. Modes never grant
  authority that policy withheld.
- CLI flags `--mode` on `agent-demo` and `agent-live`.

### Typed planning (`omega-plan`)
- `Plan`, `PlanStep`, `Milestone`, `ReplanRecord`, dependencies, readiness gating, cycle
  detection, critical-path length and replan history that never erases failed attempts.

### Progressive disclosure (`omega-context`)
- `DisclosureStage` A–E and `StagedDisclosure`. Stage A loads only trusted core; tools are
  admitted at C, skills at D, all fragments at E, with a per-stage ceiling. The full
  catalogue is never inserted early.

### Resource governor (`omega-resources`)
- `ResourceLimits`, `ResourceAccount`, hierarchical `spawn_child` with ceilings clamped to
  the parent, hard rejection before state mutation, release for concurrent resources, and
  explicit labelling of cost as an estimate.

### Protected credential file store (`omega-provider`)
- `ProtectedFileSecretStore`: owner-only ACL on Windows (current-user SID via `whoami`,
  `/inheritance:r`) and mode 0600 on Unix. Documented as **not** an OS credential manager.

### Incremental indexing (`omega-repository`)
- `RepositoryIndex::incremental` reuses extracted symbols for files whose path, hash, bytes
  and line count are unchanged, while source files remain authoritative.

### Missing provider adapters (`omega-provider`)
- `ResponsesAdapter` for OpenAI Responses (`/responses`) and `GeminiAdapter` for
  `generateContent`, both normalizing text, tool calls, usage and finish reasons.
  Streaming fails closed with `provider.stream_unsupported` unless declared.

### Verification engine (`omega-verification`)
- `VerificationClaim` binds exact command, environment label, source revision, timing,
  outcome, exit status, output digest, test counts, skipped checks and limitations.
  Incoherent claims are rejected; limits are never hidden to make a claim pass.

### Supervisor boundary (`omega-supervisor`)
- `Supervisor` owns policy version, operation grants, release authorization and the
  autonomous-operation switch. `SupervisorView` is read-only by construction. Grants are
  policy-version checked; disabling autonomous operations fails verification closed.
  Explicitly documented as an in-process boundary, not an OS sandbox.

### Observability export (`omega-observability`)
- `DiagnosticExport` from bounded health history; user content, conversation content,
  credential values and tool stdout are explicitly omitted.

### Evaluation suite (`omega-evaluation`)
- Expanded from 6 to 20 deterministic fixture-backed scenarios covering the directive §49
  task list. These are **fixture proxies**, not live end-to-end engineering tasks.

### Supply chain
- `scripts/supply_chain.ps1` + `deny.toml`: Cargo.lock, licenses, `cargo audit`, `cargo deny`.
  Yanked `pin-project-lite` 0.2.18 updated to 0.2.19. Skipped tools are reported as skips,
  never as passes.

## 3. Evidence

```
cargo fmt --all --check → exit 0
cargo clippy --workspace --all-targets -- -D warnings → exit 0
cargo test --workspace -j 2 → 180 passed, 0 failed
cargo build --release -j 2 → exit 0
scripts/verify.ps1 → exit 0
scripts/supply_chain.ps1 → exit 0 (advisories ok, bans ok, licenses ok, sources ok)
omega evaluate → total=20 passed=20 failed=0
```

Notable failure and fix: a full rebuild without `-j 2` exhausted memory and produced
invalid metadata errors; rebuilding with limited parallelism succeeded. The protected
credential store initially failed `icacls` because account display names did not resolve;
it now uses the current user SID. Both were root-caused, not suppressed.

## 4. Remaining gaps

- Tree-sitter/LSP integration; real OS credential manager; OS-level supervisor isolation.
- Real subagent execution (orchestration remains plan-only) and web-app assertion loop.
- Live GitHub API deployment, non-Windows platforms, signed releases, installation packages.
- Recovery tests for failed startup/incompatible plugin/corrupted migration.
- Most catalogue handlers remain synthetic/approximate; `tool-audit` reports this honestly.
- UI integration awaits the user's UI files.
