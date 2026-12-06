# Phase 04 report — Basic agent runtime (first vertical slice)

Date: 2026-12-02. Status: **complete; all gates passed on Windows x86_64.** No hosted provider was contacted.

## 1. Phase objective

Deliver the first genuinely working coding-agent vertical slice: user objective → context assembly → structured model response → action validation → authorization → bounded workspace tool → evidence → checkpoint → truthful report.

## 2. Research performed

No new primary-source research was required. Phase 03 research R12-R15 and Phase 02 research R8-R11 were reused. The deterministic fixture approach follows the directive's requirement that fixture tests never be labelled live-provider tests.

## 3. Architectural decisions

- `omega-agent` (Tier 4) depends on policy, provider, storage and types; no direct provider SDK dependency.
- `ModelClient` is the runtime's only model boundary; `ProviderModelClient` wraps the gateway, and `FixtureModel` is feature-gated for deterministic development.
- All tool calls require a `ToolPermit` bound to the exact tool and canonical absolute path; the runtime cannot grant itself permission.
- Read-only tools only in this slice; write/execute/browser capabilities are deferred.
- Checkpoints and tasks are persisted in SQLite schema version 2 with an additive migration.

## 4. Implemented components

- `omega-agent::task`: `AgentTask`, `AgentStep`, `EvidenceRecord`, `ContextBudget`.
- `omega-agent::tools`: `ToolRegistry` with `workspace.list`, `file.read`, `file.search`, canonical path containment, bounded output.
- `omega-agent::model_client`: `ModelClient`, `ProviderModelClient`, feature-gated `FixtureModel`.
- `omega-agent::AgentRuntime`: bounded state-machine loop, structured tool calls, validation, authorization, evidence, checkpoints, partial-result detection.
- Policy: `ToolPermit` and workspace-scope decisions with explicit tool ids and workspace roots.
- Storage: schema version 2 with `agent_tasks` and `agent_checkpoints`, save/load/list operations.
- CLI: `agent-demo` command.

## 5. Files created

`crates/omega-agent/{Cargo.toml,src/lib.rs,src/task.rs,src/tools.rs,src/model_client.rs,src/fixture_model.rs}`, `docs/AGENT_RUNTIME.md`, this report.

## 6. Files modified

Workspace `Cargo.toml`; `omega-policy` (tool permits, workspace grants, tests); `omega-storage` (migration 2, task/checkpoint APIs, tests); `omega-cli` manifest and `main.rs`; `omega-execution`/`omega-terminal` test policy literals; `docs/ACCEPTANCE_MATRIX.md`, `README.md`, `CHANGELOG.md`, `docs/ARCHITECTURE.md`, `docs/PLATFORM_SUPPORT.md`, `docs/THREAT_MODEL.md`, `docs/DEPENDENCY_DECISIONS.md`.

## 7. Dependency changes

No new external dependency. `omega-agent` gained a `dev-fixtures` Cargo feature, enabled only by the CLI.

## 8. Security considerations

- Model-requested tool ids are validated against a registry; unknown tools are rejected.
- Tool calls bind to canonical paths and explicit policy grants; path escape is denied.
- Model text and tool output are recorded as data and never influence policy.
- Repeated failures terminate the run rather than looping.
- The fixture model cannot be selected outside the dev-fixtures feature and is never described as a live provider.

## 9. Exact build commands

```
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

`scripts/verify.ps1` exited 0 with `ALL GATES PASSED` after fixes.

## 10. Exact test commands

```
cargo test --workspace
```

Exit 0: 72 tests passed, 0 failed (9 in omega-agent, 4 in omega-storage, 5 in omega-policy, 22 provider unit + 4 provider HTTP fixture, and the earlier crates). CLI smoke:

```
omega agent-demo --workspace <dir> --policy <policy.json> --fixture <model.json> --task "inspect notes.txt" --db <state.db> --requirement "read the file"
omega agent-demo --workspace <dir> --policy <policy.json> --fixture <forbidden.json> --task "attempt forbidden tool" --db <state.db>
omega db-init --path <state.db>
```

Positive result: `state=completed`, `steps=1`, `evidence=4`, `checkpoints=1`, final answer `inspected: omega vertical slice`, exit 0. Negative result: `state=partially_completed`, `steps=3`, exit 0, target file unchanged. `db-init` reported `database schema version: 2`.

## 11. Test results

All 72 tests passed. No failures on the final run.

## 12. Performance observations

No benchmarks were run. The CLI vertical slice completed within the shell timeout; no latency claim is made.

## 13. Actual failures encountered

1. A policy test referenced `uuid` without declaring the dependency.
2. Extending `PolicyFile` with new fields broke struct literals in four test modules.
3. `ToolRegistry::names().contains(&tool_id)` compared `&&str` with `&String`.
4. A scripted test model used `Vec::remove(0)` (not `Option`) where an error fallback was expected.
5. Clippy rejected `map(...).flatten()` in token estimation.
6. Tool tests failed because authorization used a relative path while the workspace root was canonical (Windows `\\?\` prefix).
7. Clippy rejected `ok_or_else(|| permit_mismatch())` as a redundant closure.
8. The first CLI smoke used a stale release binary because the earlier verify run failed at clippy.

## 14. Root causes

1-5, 7, 8: ordinary compile/lint/staleness issues.
6: a genuine path-representation bug: policy canonicalizes paths, while the runtime and tool comparisons used non-canonical strings.

## 15. Fixes

1. Replaced the uuid dependency with a timestamp/process-id nonce.
2. Added `..Default::default()` to the four test literals.
3. Used `tool_id.as_str()`.
4. Switched the script to `VecDeque::pop_front().ok_or_else(...)`.
5. Used `flat_map`.
6. Resolved paths to canonical absolute form before building authorization requests and compared canonical paths in the tool.
7. Used the function directly as `ok_or_else(permit_mismatch)`.
8. Re-ran the full verify script after the lint fix, then repeated the CLI smoke with the rebuilt binary.

## 16. Remaining defects

No write tools, plan graph, subagents, approval UI, or durable session/message ledger. The runtime uses a fixed model id and a simple system prompt rather than a full context engineering subsystem.

## 17. Unverified functionality

Multi-turn model interactions beyond the fixture script, hosted-provider execution of the loop, crash-recovery resume from a partially written checkpoint, and concurrent task execution.

## 18. Blockers

None for Phase 05 on this host. Live-provider verification remains blocked by lack of user-authorized credentials.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P4-01 | Task state machine and bounded loop | VERIFIED PASS (9 agent tests) |
| P4-02 | Structured action validation | VERIFIED PASS (unknown tool rejection) |
| P4-03 | Authorization before tool execution | VERIFIED PASS (ToolPermit tests + CLI negative run) |
| P4-04 | Read-only workspace tools with path containment | VERIFIED PASS (path escape/permit tests) |
| P4-05 | Bounded tool output with explicit truncation | VERIFIED PASS (truncation test) |
| P4-06 | Context budget | VERIFIED PASS (budget test) |
| P4-07 | Evidence records with digests | VERIFIED PASS (digest test + CLI evidence=4) |
| P4-08 | Durable checkpoints and task persistence | VERIFIED PASS (storage test + CLI checkpoints=1, schema 2) |
| P4-09 | CLI vertical slice | VERIFIED PASS (positive and negative runs) |
| P4-10 | Write/edit tools | NOT IMPLEMENTED (scheduled Phase 05+) |
| P4-11 | Provider-backed model client in the loop | IMPLEMENTED BUT UNVERIFIED (fixture used; gateway tested separately) |
| P4-12 | All quality gates | VERIFIED PASS (72 tests, verify.ps1 exit 0) |

## 21. Recommended next phase

Phase 05 — Capability infrastructure: unified capability registry with full descriptors, deterministic discovery/ranking, progressive schema loading, skill engine with SKILL.md compatibility, and read/write/execute tool composition behind the same authorization gateway. Preserve the working vertical slice and add write support only with optimistic concurrency and conflict detection.
