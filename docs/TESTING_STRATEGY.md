# Testing strategy

Status: implemented across the workspace; gaps listed at the end.

## Layers

| Layer | Where | Evidence |
|---|---|---|
| Unit | every crate | `cargo test --workspace` → 163 passing |
| Integration | `omega-integration` | end-to-end local fixture task, migrations, failure injection |
| Property / invariants | `omega-robustness` | 225 state pairs, 1,000 sequences, 1,000 fuzz-style parser inputs |
| Evaluation | `omega-evaluation` | 6 deterministic scenarios, `omega evaluate` |
| HTTP fixture | `omega-provider/tests/http_fixture.rs` | real loopback HTTP, streaming, capability blocking |
| Live provider | `scripts/live_agent_test.ps1` | real hosted endpoint, tool call and conflict-safe write |
| Security negatives | `omega-policy`, `omega-agent`, `omega-toolkit`, `omega-update` | replay, scope, path escape, capability, self-activation |
| Reproducible gates | `scripts/verify.ps1` | fmt, check, test, clippy, release build |

## Rules

- Deterministic fixtures are labeled as fixtures; they are never presented as
  live-provider evidence.
- A failing component is never disabled to produce a green gate.
- Every phase report records exact commands and observed results.
- Synthetic tool outcomes are reported separately from substantive ones by
  `omega tool-audit`.

## Gaps

- `omega-evaluation` covers 6 of the 20 tasks in directive §49.
- No dedicated fuzzing target (e.g. `cargo-fuzz`) is configured; the robustness
  crate uses fixed-seed deterministic inputs instead.
- No `cargo-audit` / `cargo-deny` gate is active.
- OS-level isolation and adversarial supervisor tests are not implemented.
