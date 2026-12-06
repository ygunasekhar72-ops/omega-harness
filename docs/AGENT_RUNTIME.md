# Agent runtime (Phase 04)

Status: implemented and verified as a deterministic vertical slice using a local model fixture. No hosted provider was contacted.

## 1. Goal of the slice

A user objective becomes a bounded sequence of: context assembly → structured model response → tool/action validation → policy authorization → read-only workspace execution → evidence recording → checkpoint → verified completion report.

## 2. Lifecycle

`Created -> ContextPreparing -> Planning -> Ready -> Running -> (Verifying -> Completed | PartiallyCompleted)`. Transitions use the checked `TaskState` state machine; invalid transitions return typed errors.

## 3. Trust boundaries

- The system prompt is trusted runtime text; repository files, tool results, and model text are untrusted data.
- The model may only name registered tool identifiers; unknown tools are rejected.
- Every tool invocation requires a `ToolPermit` issued by `omega-policy` for the exact canonical absolute path and scope.
- The runtime never approves its own actions; policy grants are explicit and user-authored.
- Repeated failures (3 consecutive) stop the run with `PartiallyCompleted` instead of looping.

## 4. Context and budget

`ContextBudget` keeps the trusted system message plus the most recent messages that fit an explicit estimated-token budget (characters/4). This is an estimate, not provider-reported usage, and is reported separately.

## 5. Built-in tools (read-only)

| Tool | Purpose |
|---|---|
| `workspace.list` | Bounded directory listing |
| `file.read` | Bounded file read with explicit truncation marker |
| `file.search` | Bounded line-oriented substring search (max 200 matches) |

Paths are resolved against the canonical workspace root and must stay inside it. Output is bounded; truncation is reported, never silent. Write/execute/browser capabilities are intentionally absent from this slice.

## 6. Evidence and recovery

Every model response and tool invocation produces an `EvidenceRecord` with a digest over operation, success, and bounded observation. Checkpoints serialize the full task to SQLite via schema version 2 (`agent_tasks`, `agent_checkpoints`). A task can be reloaded and resumed from its recorded state.

## 7. Dev fixture boundary

`FixtureModel` is behind the `dev-fixtures` Cargo feature and is only enabled by the CLI `agent-demo` command. It replays canonical responses from a JSON file. It is a deterministic development/evaluation tool, **not** a production model source, and never constitutes live-provider evidence.

## 8. Verification evidence

- 9 `omega-agent` unit tests: full authorized loop, forbidden-tool rejection, permit mismatch, path escape, bounded output, evidence digests, context budgeting.
- CLI positive run: `state=completed`, `steps=1`, `evidence=4`, `checkpoints=1`, final answer `inspected: omega vertical slice`.
- CLI negative run: forbidden tool produced `state=partially_completed`, `steps=3`, and the target file remained unchanged.
- All workspace gates passed after the phase (72 tests, clippy clean, release build).

## 9. Limitations of this slice

No write tools, planning graph, subagents, interactive approval UI, or durable session/message ledger beyond task/checkpoint records. These are scheduled for later phases.
