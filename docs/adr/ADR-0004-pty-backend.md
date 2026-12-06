# ADR-0004: Single Rust-facing terminal service via portable-pty

- Status: Accepted (Phase 02)
- Date: 2026-12-01

## Context

The terminal engine must work on Windows (ConPTY), Linux/macOS (PTY), and must not implement a browser/terminal rendering engine from scratch. It must keep UI separate from process ownership and treat output as untrusted.

## Decision

Use `portable-pty` 0.9.0 with its runtime-selected native implementation. Expose one Rust-facing `TerminalManager`; all backends are hidden behind that API. Session creation fails with a typed error when no native backend is available. Terminal bytes are retained raw; escape sequences are interpreted only by presentation clients.

## Consequences

- One API across supported platforms; platform-specific code lives in the dependency.
- ConPTY deadlock guidance is respected by servicing output on a dedicated blocking reader task with a bounded channel.
- No personal shell profile or authentication state is imported automatically.
- Terminal output cannot influence authorization because it never reaches policy code as instructions.

## Alternatives considered

- Hand-written ConPTY/PTY FFI: high platform risk and unsafe code, contrary to the safe-Rust preference.
- Hiding an external terminal emulator: would couple UI to process ownership and complicate session reconnection.
- Treating terminal bytes as trusted text: would allow control sequences to affect privileged UI. Rejected.

## Evidence

Phase 02 research R10. Live Windows ConPTY session verified: output produced, scrollback bounded, resize metadata updated, session closed cleanly.
