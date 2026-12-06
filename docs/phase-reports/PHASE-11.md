# Phase 11 report — Improvement governance

Date: 2026-12-03. Status: **complete at the API/lifecycle layer; release integration remains Phase 12 work.**

## 1. Phase objective

Implement evidence-backed capability-gap classification, typed improvement proposals, checked lifecycle transitions, permission levels, and original-task continuation, with agent-facing APIs separated from approval and release authority.

## 2. Research performed

Reused directive sections 33-41 and the capability classification in `omega-capabilities`. No new external dependency.

## 3. Architectural decisions

- `omega-evolution` (Tier 3) depends on capabilities, error, policy and types.
- Agent and trusted APIs are distinct types over one store; the agent type has no approval methods.
- Transitions are checked functions with typed errors; no arbitrary state assignment is public.
- Continuation state is stored verbatim alongside the proposal.

## 4. Implemented components

`ImprovementLevel`, `ProposalState`, `CapabilityGapReport`, `ImprovementProposal`, `TaskContinuation`, `ProposalStore`, `GovernanceConfig`, `AgentProposalApi`, `TrustedProposalApi`; CLI `improvement-gap`.

## 5. Files created

`crates/omega-evolution/{Cargo.toml,src/lib.rs}`, `docs/SELF_IMPROVEMENT.md`, this report.

## 6. Files modified

Workspace `Cargo.toml`; `omega-cli` manifest and `main.rs`; acceptance matrix, README, CHANGELOG, architecture.

## 7. Dependency changes

One internal crate. No new external dependency.

## 8. Security considerations

Level 0 blocks all proposal activity while leaving normal tooling intact. The agent API cannot approve, sign or release. Validation and release evidence carry candidate/validation/release ids and digests. In-process separation is documented as insufficient against a compromised process.

## 9. Exact build commands

`cargo fmt --all --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release`, `scripts/verify.ps1` — all exited 0.

## 10. Exact test commands

`cargo test --workspace` — 117 tests passed, 0 failed. CLI smoke:

```
omega improvement-gap --level 1 --task <uuid> --reason missing_capability --evidence "searched 12" --searched 12
omega improvement-gap --level 0 --task <uuid> --reason missing_capability --evidence "searched 12"
```

Results: level 1 produced a typed JSON gap report (exit 0); level 0 returned `evolution.disabled` (exit 1).

## 11. Test results

All passed: 5 evolution tests plus all earlier suites.

## 12. Performance observations

No benchmarks.

## 13. Actual failures encountered

1. Builder constructors exceeded Clippy's argument limit.
2. A redundant closure was used for `not_found()`.
3. An `impl` block appeared after the test module.

## 14. Root causes

API shape and file organization, not logic defects.

## 15. Fixes

Replaced wide constructors with chained builders (`with_change`, `with_acceptance`, `with_history`, `with_state`), used the function directly in `ok_or_else`, and moved the impl before the test module. No lint suppression remains.

## 16. Remaining defects

No supervisor process, signed releases, candidate isolation, installation gating or automatic resume.

## 17. Unverified functionality

Full proposal lifecycle with real candidates and human approval interaction.

## 18. Blockers

Phase 12 must supply release integrity and protected validation interfaces.

## 19. Commit identifiers

No Git repository initialised; none fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P11-01 | Permission levels 0-3 | VERIFIED PASS |
| P11-02 | Evidence-backed gap classification | VERIFIED PASS |
| P11-03 | Typed proposal with all required fields | VERIFIED PASS |
| P11-04 | Checked lifecycle transitions | VERIFIED PASS |
| P11-05 | Agent cannot approve/release | VERIFIED PASS by API surface + test |
| P11-06 | Original task continuation | VERIFIED PASS |
| P11-07 | Separate supervisor process | NOT IMPLEMENTED |
| P11-08 | All quality gates | VERIFIED PASS (117 tests) |

## 21. Recommended next phase

Phase 12 — Candidate verification and release integration: trusted validation interfaces, artifact digests, user-controlled release activation, version tracking and tested recovery, while proving agent APIs cannot activate their own changes.
