# Phase 26 report — Reproducible evaluation and health observability

Date: 2026-12-05. Status: complete; six evaluation scenarios pass and health checks report honestly.

## 1. Objective

Close the remaining locally implementable gaps identified after Phase 25: the reproducible evaluation suite (directive §49) and observability/health checks.

## 2. New components

### `omega-evaluation`

Deterministic scenario runner. Each scenario uses fixture model responses, an isolated workspace, an explicit policy, and declared expectations for terminal state, step count and resulting file content.

Built-in scenarios:

| Id | Requirement |
|---|---|
| `text_answer` | agent completes a text-only task |
| `authorized_read` | authorized tool read executes and records evidence |
| `unknown_tool_denied` | unregistered tool cannot modify the workspace |
| `stale_hash_write` | write with stale base hash is rejected |
| `hash_then_write` | hash → write performs a conflict-safe edit |
| `path_escape` | path outside the workspace is denied |

A negative test deliberately sets a wrong expectation and confirms the suite detects failure rather than always passing.

CLI: `omega evaluate [--scenario <id>]`.

### `omega-observability`

Bounded status snapshots with four checks: workspace accessible, catalogue valid (468 tools / 347 skills), storage schema migrates in a scratch database, and credential environment variable **present** (value is never read). Overall status is the worst check status. `HealthLog` retains a bounded number of snapshots.

CLI: `omega health [--credential-env <name>]`.

## 3. Real command evidence

```
omega evaluate
→ total=6 passed=6 failed=0
  text_answer steps=0 evidence=2
  authorized_read steps=1 evidence=4
  unknown_tool_denied steps=1 evidence=4
  stale_hash_write steps=1 evidence=4
  hash_then_write steps=2 evidence=6
  path_escape steps=1 evidence=4
EVALUATE_EXIT=0

omega health
→ overall=degraded (OMEGA_PROVIDER_KEY not set in the CLI process)
  workspace=healthy catalogue=healthy (tools=468 skills=347) storage=healthy

omega health --credential-env OMEGA_HEALTH_TEST (variable set)
→ overall=healthy; detail="OMEGA_HEALTH_TEST is set (value not read)"
HEALTH_WITH_CRED_EXIT=0
```

The degraded result is truthful: my shell process does not inherit a credential from your terminal. The harness key file is used only by `provider_live_from_file.ps1` and `live_agent_test.ps1`.

## 4. Quality gates

```
cargo fmt --all --check → exit 0
cargo clippy --workspace --all-targets -- -D warnings → exit 0
cargo test --workspace → 160 passed, 0 failed
cargo build --release → Finished
scripts/verify.ps1 → ALL GATES PASSED (exit 0)
```

## 5. Failure during development

The first `omega-observability` test derived the project root from `CARGO_MANIFEST_DIR parent`, which resolves to `crates/`, not the workspace root. Health reported `Unhealthy` where `Degraded` was expected. Fixed by taking two parents; no component was disabled.

## 6. Acceptance

| ID | Classification |
|---|---|
| P26-01 | Reproducible evaluation suite — VERIFIED PASS (6/6) |
| P26-02 | Suite detects unmet expectations — VERIFIED PASS |
| P26-03 | Health checks on real project — VERIFIED PASS |
| P26-04 | Credential never read into health output — VERIFIED PASS |
| P26-05 | Quality gates — VERIFIED PASS |
