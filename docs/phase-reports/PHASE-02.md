# Phase 02 report — Execution and terminal

Date: 2026-12-01. Status: **complete on Windows x86_64 with declared limitations recorded below.**

This phase implemented controlled execution and terminal sessions. It did **not** create an agent loop, build manager, or security sandbox.

## 1. Phase objective

Complete the pending OS-isolation and PTY/ConPTY research, then implement a single controlled execution path with authorization, structured arguments, sanitized environment, bounded output, cancellation and process-tree lifecycle control, plus a cross-platform PTY/ConPTY terminal engine with bounded scrollback and session cleanup. Exit gate: all quality commands pass with real output.

## 2. Research performed

Primary sources fetched and verified: Microsoft ConPTY documentation, Microsoft Job Objects documentation, `portable-pty` 0.9.0 docs (crate, `MasterPty`, `CommandBuilder`), `command-group` 5.0.1 docs (`AsyncCommandGroup`, `AsyncGroupChild`). Recorded as R8-R11 in `docs/RESEARCH_REPORT.md`. Seccomp/AppContainer guarantees remain PENDING; no isolation claim depends on them.

## 3. Architectural decisions

- `omega-policy` (Tier 1) is the sole issuer of `ExecutionPermit`. Default deny; explicit canonical executable grants from a user-authored JSON policy file; permits bound to request digests.
- `omega-execution` (Tier 3) is the only managed subprocess path. Structured arguments, `env_clear()` plus explicit key allow-list, no shell string construction.
- Process groups/job objects are used for lifecycle only. No sandbox claim. Unsupported operations fail closed.
- `omega-terminal` (Tier 3) uses `portable-pty` with runtime backend selection; no backend means typed error, not fallback.
- Terminal output is raw untrusted bytes; no escape interpretation in harness code.
- Output budgets report truncation explicitly and terminate the process group.

## 4. Implemented components

- `omega-policy`: `Origin`, `PermissionScope`, `Decision`, `AuthorizationRequest`, `AuthorizationDecision`, `ExecutionPermit`, `PolicyFile`, `Policy`.
- `omega-execution`: `ExecutionRequest`, `ExecutionState`, `ExecutionResult`, `ExecutionRecord`, `ExecutionCancellation`, `ExecutionHandle`, `ExecutionController`, bounded stream readers.
- `omega-terminal`: `TerminalRequest`, `TerminalManager`, bounded scrollback, blocking reader task with bounded channel, resize/close/try_wait.
- CLI: `exec` and `terminal-demo` subcommands, both requiring a policy file.

## 5. Files created

`crates/omega-policy/{Cargo.toml,src/lib.rs}`, `crates/omega-execution/{Cargo.toml,src/lib.rs}`, `crates/omega-terminal/{Cargo.toml,src/lib.rs}`, `docs/EXECUTION_ENGINE.md`, `docs/TERMINAL_ENGINE.md`, `docs/adr/ADR-0003-policy-grants-and-process-groups.md`, `docs/adr/ADR-0004-pty-backend.md`, this report.

## 6. Files modified

Workspace `Cargo.toml` (three crates, two dependencies), `omega-cli` manifest and `main.rs`, `README.md`, `CHANGELOG.md`, `docs/RESEARCH_REPORT.md`, `docs/THREAT_MODEL.md`, `docs/PLATFORM_SUPPORT.md`, `docs/DEPENDENCY_DECISIONS.md`, `docs/ARCHITECTURE.md`, `docs/ACCEPTANCE_MATRIX.md`.

## 7. Dependency changes

Added `command-group 5.0.1` with feature `with-tokio`, and `portable-pty 0.9.0`. No Python/Node dependency. No dependency was added for sandboxing because no suitable verified isolation guarantee was selected.

## 8. Security considerations

- No process starts without a policy grant and a matching permit. Empty policy was verified to deny.
- Modified request arguments invalidate the permit (`auth.permit_mismatch`).
- Subagent and plugin origins are always denied; agent origin requires explicit user configuration.
- Environment is cleared before explicitly allow-listed keys are copied.
- ConPTY cursor-position escape bytes were retained as data and never interpreted.
- Job Objects/process groups provide lifecycle control only; this limitation is documented in code, ADR-0003, and the threat model.
- Residual risk: granted processes run with the user's normal OS privileges.

## 9. Exact build commands

```
cargo fmt --all
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

`scripts/verify.ps1` printed `ALL GATES PASSED` and exited 0. Individual gates exited 0 in Phase 02 runs.

## 10. Exact test commands

```
cargo test --workspace
```

Exit code 0 on the final run. 35 tests passed across ten crates. Live CLI commands (release binary):

```
omega exec --policy <policy.json> --program C:\Windows\System32\hostname.exe --timeout-ms 5000 --output-budget 4096
omega terminal-demo --policy <policy.json> --program C:\Windows\System32\hostname.exe
omega exec --policy <empty-policy.json> --program C:\Windows\System32\hostname.exe
```

Results:

- exec: `state=Succeeded exit=Some(0) pgid=Some(4156) stdout_bytes=11 stderr_bytes=0 elapsed_ms=61`, exit 0.
- terminal-demo: `terminal_bytes=4 text=ESC[6n`, exit 0. The first ConPTY chunk was a cursor-position report; it was retained as raw bytes.
- empty policy: exit 1, `error: [auth.denied] execution was not authorized`.

## 11. Test results

| Crate | Passed | Notes |
|---|---|---|
| omega-cli | 3 | includes parsing of new subcommands |
| omega-config | 4 | |
| omega-error | 3 | |
| omega-events | 3 | |
| omega-execution | 4 | includes live process, modified-request rejection, output-budget termination |
| omega-policy | 4 | includes default deny and untrusted origins |
| omega-runtime | 4 | |
| omega-storage | 3 | |
| omega-terminal | 3 | includes live ConPTY session |
| omega-types | 4 | |

Zero failures on the final run. No integration-test crate, property tests, fuzz tests, or failure-injection suite yet.

## 12. Performance observations

No benchmarks were run. Live `hostname.exe` completed in 61 ms including spawn, output collection, and polling; this is a single observation, not a performance claim. Live terminal session produced output within the test polling window.

## 13. Actual failures encountered

1. `command-group` feature was declared as `tokio`; crate actually uses `with-tokio` (compile error).
2. `portable_pty::ExitStatus::exit_code()` returns `u32`, not `Option<i32>`; the API expectation was wrong twice before the nested `Option` shape was correct.
3. Unused `Duration` import in terminal library; moved into the test module.
4. Unnecessary `mut` on a removed session binding.
5. `ExecutionHandle` lacked `Debug`, required by `expect_err`.
6. `ExecutionRecord` was constructed but never inserted into the ledger — a real logic bug caught by a compiler warning.
7. Unnecessary `mut child` and an initial `state` value that was always overwritten; restructured as a `loop` expression.
8. Unused `Origin` import in the CLI.
9. Empty-policy test fixture used version 0, which the policy correctly rejects as unsupported; fixture corrected to version 1 with no grants.
10. Live terminal test failed because `resize()` updated the PTY but not stored session metadata.

## 14. Root causes

1-5, 7-8: API/type mismatches resolved by reading compiler diagnostics against the verified documentation.
6: record creation and insertion were accidentally separated during refactoring; the compiler warning exposed it.
9: the test fixture contradicted the policy version rule rather than testing it.
10: stale state in the terminal manager after a successful platform call.

## 15. Fixes

1. Corrected the feature name to `with-tokio` and documented it in dependency decisions.
2. Converted the exit code with `i32::try_from(...).unwrap_or(-1)` and wrapped it in the nested `Option` required by the API.
3-5, 7-8: removed unused imports/mutability, derived `Debug`, restructured the state loop.
6. Insert the record at the start of the spawned task before state transitions.
9. Used a valid version-1 empty policy fixture.
10. Changed `resize` to `&mut self`, updated `session.size` after a successful PTY resize, and verified with the live test.

## 16. Remaining defects

- No dedicated timeout/cancellation CLI test; kill path exercised only indirectly through output-budget termination.
- No durable execution record storage.
- No Unix PTY verification, no seccomp/AppContainer isolation decision.
- No agent loop, build manager, test manager, or tool registry.
- Execution records use in-memory state; a crash loses them.

## 17. Unverified functionality

Unix PTY and Unix process-group termination; macOS; Android; any OS-level sandboxing; long-running sessions; high-throughput terminal input; ANSI rendering.

## 18. Blockers

Linux/macOS/Android verification is blocked by lack of build hosts. Higher-isolation execution is blocked until seccomp/AppContainer/wasm research is completed and a fail-closed design is selected.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P2-01 | Research before implementation | VERIFIED PASS (R8-R11) |
| P2-02 | Default-deny centralized authorization | VERIFIED PASS (4 policy tests + CLI denial) |
| P2-03 | Permit binds exact request | VERIFIED PASS (modified request test) |
| P2-04 | Unified execution controller | VERIFIED PASS (live process with pgid/exit evidence) |
| P2-05 | Bounded output with explicit truncation | VERIFIED PASS (budget test) |
| P2-06 | Cancellation/timeout lifecycle | PARTIALLY VERIFIED (kill path used; no dedicated test) |
| P2-07 | PTY/ConPTY sessions | PARTIALLY VERIFIED (Windows only) |
| P2-08 | Scrollback/resize/cleanup | VERIFIED PASS (live test) |
| P2-09 | Untrusted terminal output | VERIFIED PASS (raw bytes, no interpretation) |
| P2-10 | Fail closed without grant | VERIFIED PASS (CLI exit 1) |
| P2-11 | Quality gates | VERIFIED PASS (`verify.ps1` exit 0, 35 tests) |
| P2-12 | Sandbox isolation | NOT IMPLEMENTED (explicitly not claimed) |
| P2-13 | Agent/build/test integration | NOT IMPLEMENTED |

## 21. Recommended next phase

Phase 03 — Provider gateway. Complete the pending provider research, then implement canonical request/response types, model capability metadata with provenance, streaming parsers with deterministic fixtures, bounded retries, credential references (no raw secrets), and explicit provider routing. Keep the agent loop absent until Phase 04 so provider behaviour can be verified independently. Continue to treat fixture tests as fixtures, never as live-provider evidence.
