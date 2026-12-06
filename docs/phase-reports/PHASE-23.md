# Phase 23 report — Scale benchmarks and candidate isolation

Date: 2026-12-04. Status: complete; all quality gates pass.

## 1. Objective

Close the two local gaps identified when assessing readiness for large projects and governed self-improvement:

1. reproduce measured repository-index scaling from 10k to 5M LOC;
2. add an isolated candidate workspace whose approval is digest-bound and trusted-only.

## 2. New components

### `omega-scale`

- Deterministic synthetic source generator (`generate`) and measured indexer (`benchmark`).
- Reports p50/p95/p99 microseconds, indexed files, skipped files.
- CLI: `omega scale-benchmark --loc <n> --files <n> --iterations <n>`.

Measured on this host (Windows x86_64, release build):

| Target LOC | Files | p50 index (us) | Indexed | Skipped |
|---|---|---|---|---|
| 10,000 | 200 | 113,129 | 200 | 0 |
| 100,000 | 200 | 114,413 | 200 | 0 |
| 1,000,000 | 200 | 425,442 | 200 | 0 |
| 5,000,000 | 1,000 | 1,890,101 | 1,000 | 0 |

These are host observations, not hardware-independent guarantees. File count is the dominant cost, so a 5M LOC tree spread across 1,000 files indexes in about 1.9 s.

### `omega-candidate`

- `CandidateManager` stages a source tree into an isolated workspace and records a SHA-256 over file names and contents.
- Validation is bound to the exact staged digest; stale evidence is rejected with `candidate.validation_stale`.
- Approval requires `ValidationPassed` (`candidate.not_validated` otherwise); promotion requires `Approved`.
- `AgentCandidateView` is read-only: no approve/promote methods, so an agent cannot activate its own changes.
- CLI: `omega candidate-stage --source <dir> --proposal <id>`.

## 3. Exact commands

```
cargo test --workspace → 155 passed, 0 failed
cargo clippy --workspace --all-targets -- -D warnings → exit 0
cargo build --release → Finished release profile
scripts/verify.ps1 → ALL GATES PASSED (exit 0)
omega candidate-stage --source <tmp> --proposal 00000000-...-0001
  → candidate=<uuid> files=1 bytes=14 digest=<sha256> state=Staged
omega scale-benchmark --loc 5000000 --files 1000 --iterations 2 → exit 0
```

## 4. Failures and fixes

1. `omega-scale`/`omega-candidate` declared only as workspace dependencies produced an "unused workspace dependency" warning; consumed them from `omega-cli`.
2. `Result::ok` type mismatch in `read_dir` iterator; replaced with an explicit `|entry| entry.ok()` closure, then removed the redundant closure flagged by clippy.
3. Two candidate tests shared a temp path keyed only by process id and raced on cleanup (`Access is denied`, exit 101). Replaced with per-test unique roots (label + nanosecond nonce).
4. A self-comparison assertion (`record.path == record.path`) was removed as meaningless; the real isolation check (files/digest) remains.

No failing component was disabled.

## 5. Acceptance

| ID | Classification |
|---|---|
| P23-01 | 5M LOC scale benchmark — VERIFIED PASS (measured) |
| P23-02 | Isolated candidate staging — VERIFIED PASS |
| P23-03 | Digest-bound validation and stale-evidence rejection — VERIFIED PASS |
| P23-04 | Trusted-only approval/promotion — VERIFIED PASS |
| P23-05 | No agent self-activation path — VERIFIED PASS |
| P23-06 | All quality gates — VERIFIED PASS |
