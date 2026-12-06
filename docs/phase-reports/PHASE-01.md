# Phase 01 report — Rust foundation

Date: 2026-12-01. Status: **complete; all declared gates passed on the Windows x86_64 host.**

This phase implemented foundations only. It did **not** produce a working coding agent. See section 20 for the acceptance classification.

## 1. Phase objective

Create the Cargo workspace and implement Tier 0-2 foundations plus a minimal CLI: domain types, typed errors, configuration, event envelopes, versioned SQLite persistence, bounded async runtime with cancellation/shutdown, and a runnable CLI. Exit gate: all four quality commands pass with real output.

## 2. Research performed

No new primary-source research was required beyond Phase 00. Dependency behaviour was verified empirically during compilation: rusqlite 0.43.0 with `bundled` compiled SQLite from C source on this host; clap 4.6.10 derive API behaved as documented; Tokio 1.54.1 supported the cancellation and backpressure patterns used.

## 3. Architectural decisions

- Virtual workspace, `resolver = "3"`, `members = ["crates/*"]`, all shared metadata in `[workspace.*]`.
- Seven crates: `omega-error`, `omega-types` (Tier 0); `omega-config`, `omega-events` (Tier 1); `omega-storage`, `omega-runtime` (Tier 2); `omega-cli` (Tier 4).
- `unsafe_code = "forbid"` inherited by every crate. No unsafe code written.
- `OmegaError` keeps a stable code, category, retryability, message, ids, and safe context; message stored as `Arc<str>` to keep `Result` small (Clippy `result_large_err`).
- Task state transitions and approval consumption are checked functions; approvals bind to a SHA-256 digest of the exact request plus scope, policy version, and expiry.
- Config is JSON for Phase 01 (no new TOML dependency); credentials are structurally absent from the config type.
- SQLite uses a migration ledger with SHA-256 checksum of migration SQL; only an `events` table exists because that is the only current durable requirement.
- Runtime concurrency is bounded by a semaphore acquired before spawn; cancellation is cooperative through `ShutdownSignal`, with abort after a grace period for work that ignores it.

## 4. Implemented components

- `omega-error`: `OmegaError`, `ErrorCategory`, `Retryability`, `SafeValue`, `Result<T>`, safe conversions from `std::io::Error` and `serde_json::Error`.
- `omega-types`: 30 typed identifiers, `TaskState` with checked transitions, `ApprovalState`, `RequestDigest`, `ActionRequest`, `Approval` with one-shot consumption and replay rejection, `TrustStatus`, `LifecycleStatus`, `Versioned<T>`.
- `omega-config`: `OmegaConfig`, `ProviderConfig`, validation of budgets, improvement level, provider ids and URL credential rejection.
- `omega-events`: `EventKind`, `EventContext`, `EventEnvelope`, bounded deduplicating `InMemoryEventLog`.
- `omega-storage`: `Database` with idempotent migrations, schema version query, event insert/list/count, and event schema-version checks.
- `omega-runtime`: `Runtime`, `ShutdownSignal`, `ShutdownResult`, bounded spawn, cancellation, ordered shutdown.
- `omega-cli`: `status`, `config-validate`, `db-init`, `event-list`; blocking DB work moved into `spawn_blocking`.

## 5. Files created

`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.gitignore`, seven `crates/*/Cargo.toml` and seven `crates/*/src/*.rs`, `scripts/verify.ps1`, `docs/phase-reports/PHASE-01.md`, `docs/adr/ADR-0001-workspace-and-tiers.md`, `docs/adr/ADR-0002-error-model.md`.

## 6. Files modified

`README.md`, `CHANGELOG.md`, `docs/ACCEPTANCE_MATRIX.md`, `docs/PLATFORM_SUPPORT.md`, `docs/DEPENDENCY_DECISIONS.md`, `docs/ARCHITECTURE.md` (clarification that Tier 0 may depend on other Tier 0 crates).

## 7. Dependency changes

Added: serde 1.0.229 (`derive`, `rc`), serde_json 1.0.154, tokio 1.54.1, clap 4.6.10, tracing 0.1.44, tracing-subscriber 0.3.23, rusqlite 0.43.0 (`bundled`), libsqlite3-sys 0.40.0, uuid 1.29.3, sha2 0.10.9. `thiserror` was removed before first build because the error model uses a hand-written type. `Cargo.lock` pins 101 packages. No Python or Node dependency was added.

## 8. Security considerations

- No credential is stored in config; URLs containing userinfo are rejected at validation.
- I/O and serialization errors do not propagate raw messages that may contain user data.
- Approvals bind to request digests and are one-shot; replay is a typed error.
- Config validation rejects self-improvement level > 3.
- No subprocess execution, network access, browser, plugin, or signing capability exists in this phase. The agent cannot approve or release anything because no agent exists yet.
- Residual risk: SQLite errors are deliberately generic, so diagnostics are less detailed; this is an accepted trade-off pending a safe structured diagnostic layer.

## 9. Exact build commands

```
cargo fmt --all
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
```

`cargo check` exit 0; `cargo fmt --all` exit 0; `cargo fmt --all --check` exit 0; `cargo clippy` exit 0; `cargo build --release` exit 0 (`Finished release profile in 44.47s`). All commands run with `%USERPROFILE%\.cargo\bin` prepended to PATH because rustup did not modify PATH.

## 10. Exact test commands

```
cargo test --workspace
```

Exit code 0. A second run after the cancellation fix also exited 0.

CLI smoke commands against real files:

```
omega status
omega config-validate --path <temp>\omega_verify_config.json
omega db-init --path <temp>\omega_verify.db
omega event-list --path <temp>\omega_verify.db
```

All four exited 0. Output of `status`:

```
OMEGA 0.1.0
domain schema version: 1
database schema version: 1
self-improvement level: 0
runtime smoke: tasks=1 timed_out=false
```

## 11. Test results

24 unit tests passed, 0 failed:

| Crate | Passed |
|---|---|
| omega-cli | 3 |
| omega-config | 4 |
| omega-error | 3 |
| omega-events | 3 |
| omega-runtime | 4 |
| omega-storage | 3 |
| omega-types | 4 |

Six doctest targets ran with 0 tests each. No integration test crate was added in this phase.

## 12. Performance observations

No benchmarks were run. `cargo build --release` completed in 44.47 seconds on this host. No startup, throughput, or memory claims are made.

## 13. Actual failures encountered

1. `omega-error` used `serde_json::Error` without declaring the dependency.
2. Unused `workspace.package` fields produced Cargo warnings.
3. `rusqlite` rejected `Connection::open(...).map(Self)` for a struct with named fields.
4. `rusqlite` does not implement `ToSql`/`FromSql` for `u64`.
5. `Database::migrate` required `&mut self` for `Connection::transaction`.
6. CLI passed `u32` where `Runtime::new` expected `usize`.
7. Cancellation test failed: the supervisor's `select!` raced the work's own cancellation handler and dropped the future before it recorded cancellation.
8. `schema_version()` failed on a fresh database because the migration ledger did not exist.
9. Clippy `result_large_err` on `OmegaError`; first fix (boxed `BTreeMap`) triggered `box_collection`; second fix (`Arc<str>` message) required serde's `rc` feature.
10. Clippy `too_many_arguments` on `EventEnvelope::new` and `collapsible_if` in the event log.

## 14. Root causes

1-6: ordinary type/API mismatches discovered by the compiler.
7: a design flaw — supervisor-level cancellation raced cooperative cancellation instead of deferring to it.
8: schema introspection assumed migrations had already run.
9: an intentionally rich error type exceeded Clippy's `Result` size threshold; the first mitigation was inappropriate for an already-heap-allocated collection.
10: API shape and a nested conditional flagged by Clippy.

## 15. Fixes

1. Added `serde_json` to `omega-error`; removed unused `thiserror`.
2. Removed unused workspace fields and unused workspace dependency.
3. Used a closure to construct the named-field struct.
4. Converted timestamps, limits, and counts to `i64` at the SQLite boundary.
5. Changed `migrate` to `&mut self` and updated callers/tests.
6. Converted with `usize::try_from(...).unwrap_or(usize::MAX)` after validation.
7. Removed the supervisor-level `select!`; work now observes `ShutdownSignal` cooperatively, with abort after the grace period as the documented backstop.
8. `schema_version()` now checks `sqlite_master` and returns 0 when the ledger is absent.
9. Stored the message as `Arc<str>` and enabled serde `rc`; no lint suppression was used.
10. Introduced `EventContext` to reduce the constructor to six arguments; used a let-chain for the eviction condition.

## 16. Remaining defects

- No integration tests, property tests, fuzz tests, or failure-injection tests.
- No provider gateway, agent loop, tool registry, authorization engine, execution controller, terminal, browser, plugin, MCP, memory, repository intelligence, improvement governance, TUI, or release system.
- `InMemoryEventLog` is not durable; durable events exist but no producer/consumer pipeline is wired.
- Diagnostic detail is intentionally reduced to avoid leaking user data.

## 17. Unverified functionality

All functionality listed in section 16 as absent. Multi-platform behaviour is unverified. Release integrity and recovery are unverified.

## 18. Blockers

None for Phase 02 on this host. Linux, macOS, and Android work remains blocked until a build host for each platform is available. Completion of the pending research topics in `RESEARCH_REPORT.md` is required before selecting Tree-sitter, browser, WASM, Starlark, or TUI dependencies.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P1-01 | Cargo workspace with inherited metadata and no cycles | VERIFIED PASS (`cargo check --workspace`, `Cargo.lock`) |
| P1-02 | Typed identifiers and checked state machines | VERIFIED PASS (4 `omega-types` tests) |
| P1-03 | Typed errors with stable codes and safe context | VERIFIED PASS (3 `omega-error` tests) |
| P1-04 | Validated configuration without credentials | VERIFIED PASS (4 `omega-config` tests + CLI) |
| P1-05 | Typed event envelopes, bounded dedup log | VERIFIED PASS (3 `omega-events` tests) |
| P1-06 | Versioned SQLite migrations and event persistence | VERIFIED PASS (3 `omega-storage` tests + `db-init` CLI) |
| P1-07 | Bounded async runtime, cancellation, shutdown | VERIFIED PASS (4 `omega-runtime` tests + `status` CLI) |
| P1-08 | Minimal runnable CLI | VERIFIED PASS (3 CLI tests + 4 CLI invocations) |
| P1-09 | fmt / check / clippy / release gates | VERIFIED PASS (exit codes 0) |
| P1-10 | Integration/property/fuzz/failure-injection tests | NOT IMPLEMENTED |
| P1-11 | Provider gateway and agent loop | NOT IMPLEMENTED |
| P1-12 | Authorization engine and approval enforcement in runtime | NOT IMPLEMENTED (types exist; no enforcement path) |
| P1-13 | Multi-platform verification | BLOCKED (no Linux/macOS/Android host) |

## 21. Recommended next phase

Phase 02 — Execution and terminal. Before implementation, complete the pending OS-isolation and PTY/ConPTY research rows so the isolation decision is evidence-based. Implement the unified execution controller with structured arguments, authorization request hooks, cancellation, and output budgets, then a minimal terminal session abstraction with bounded scrollback. Do not enable arbitrary command execution until an isolation guarantee is selected and fail-closed behaviour is tested.
