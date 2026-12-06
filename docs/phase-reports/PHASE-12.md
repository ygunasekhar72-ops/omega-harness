# Phase 12 report — Candidate verification and release integration

Date: 2026-12-03. Status: **complete at the integrity/lifecycle layer; signed releases and supervisor process remain later work.**

## 1. Phase objective

Implement trusted validation interfaces, evidence bound to exact candidates, explicit human approval, version tracking, user-controlled activation, and tested recovery, while proving agent APIs cannot activate changes.

## 2. Research performed

Reused directive sections 38-40 and 42. TUF/SLSA research remains PENDING; no provenance claim beyond SHA-256 is made.

## 3. Architectural decisions

- `omega-update` (Tier 5 gated) exposes `TrustedReleaseGate` for mutation and `AgentReleaseView` for read-only status.
- Digests bind artifacts and validation evidence to exact candidate revisions.
- Rollback refuses known-vulnerable versions.
- No signing authority is present in any agent-accessible crate.

## 4. Implemented components

`ReleaseLifecycle`, `ValidationEvidence`, `ReleaseRecord`, `ReleaseStore`, `TrustedReleaseGate`, `AgentReleaseView`; CLI `release-verify`.

## 5. Files created

`crates/omega-update/{Cargo.toml,src/lib.rs}`, `docs/UPDATE_AND_RECOVERY.md`, this report.

## 6. Files modified

Workspace `Cargo.toml`; `omega-cli` manifest and `main.rs`; acceptance matrix, README, CHANGELOG, architecture.

## 7. Dependency changes

One internal crate. No new external dependency; `sha2` reused.

## 8. Security considerations

Failed validation, wrong digest, unapproved activation and vulnerable rollback are all rejected with typed errors. The agent release view has no mutation methods.

## 9. Exact build commands

`cargo fmt --all --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release`, `scripts/verify.ps1` — all exited 0.

## 10. Exact test commands

`cargo test --workspace` — 121 tests passed, 0 failed. CLI smoke:

```
omega release-verify --artifact <file> --declared-digest <correct-sha256>
omega release-verify --artifact <file> --declared-digest 0000000000000000
```

Results: `release_id=... state=candidate digest_verified=true` (exit 0); `release.digest_mismatch` (exit 1).

## 11. Test results

All passed: 4 update tests plus earlier suites.

## 12. Performance observations

No benchmarks.

## 13. Actual failures encountered

1. `omega-evolution` was declared but unused in the update crate.
2. Borrow-checker errors from holding a mutable record borrow while reading the store.
3. A helper impl appeared after the test module.
4. A rollback `reason` parameter was unused.

## 14. Root causes

Crate wiring, borrow scoping, file organization and an unused API parameter.

## 15. Fixes

Removed the unused dependency; scoped immutable borrows before mutable ones; removed the trailing impl block; removed the unused parameter. No lint suppression was used.

## 16. Remaining defects

No signatures, persisted install record, partial-install recovery, failed-startup rollback, or supervisor process.

## 17. Unverified functionality

Real release installation and cross-process recovery.

## 18. Blockers

A maintainer-controlled signing process is required before signed metadata can be implemented.

## 19. Commit identifiers

No Git repository initialised; none fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P12-01 | Artifact digest verification | VERIFIED PASS |
| P12-02 | Evidence bound to candidate digest | VERIFIED PASS |
| P12-03 | Explicit approval before activation | VERIFIED PASS |
| P12-04 | Rollback safety | VERIFIED PASS |
| P12-05 | Agent cannot activate | VERIFIED PASS by API surface |
| P12-06 | Signed release metadata | NOT IMPLEMENTED |
| P12-07 | All quality gates | VERIFIED PASS (121 tests) |

## 21. Recommended next phase

Phase 13 — User interfaces and interoperability: complete CLI surface, native TUI with the minimal flat/light claymorphism direction, and a versioned local client protocol with access control.
