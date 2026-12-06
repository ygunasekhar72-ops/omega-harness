# Multi-agent orchestration (Phase 10 groundwork)

Status: implemented and verified on Windows x86_64. This work was completed ahead of Phase 09 because it is independent of plugin/MCP integration.

## 1. Boundaries

`SubagentProfile` declares an explicit objective scope, permission set, token budget and wall-clock deadline. A `SubagentRunner` receives only a profile and an objective; it is structurally unable to spawn another subagent because it has no orchestrator reference.

`Orchestrator` enforces `max_concurrent` with a semaphore acquired before spawn and `max_total` against the plan size. Dependency order is topological and rejects cycles, unknown dependencies and missing profiles before any task starts.

## 2. Results

Each `SubagentResult` carries the task id, agent id, success flag, a bounded distilled summary and a SHA-256 digest over those authoritative fields. A subagent's claim is evidence only; the parent remains responsible for synthesis and verification.

## 3. Timeouts

Each task runs under `tokio::time::timeout(profile.deadline_ms)`. A timeout produces a typed failure result rather than an unbounded wait.

## 4. Safety note

An earlier draft used an `unsafe` raw pointer to share the runner with spawned tasks. This violated the workspace `unsafe_code = "forbid"` policy and was replaced with `Arc<dyn SubagentRunner>` before any gate was run. No unsafe code exists in this subsystem.

## 5. Verification evidence

- 3 `omega-orchestration` tests: bounded plan with distilled results, cycle/limit rejection, invalid budget rejection.
- CLI `orchestration-plan --plan <file>` validates dependency order without executing subagents (a plan-only runner returns `orchestration.plan_only` if invoked).
- All workspace gates passed (106 tests, clippy clean, no unsafe).

## 6. Limits

No adaptive topology, parent-context inheritance, shared workspaces, result conflict resolution, or supervisor-enforced process isolation yet. The current runner interface is deliberately minimal.
