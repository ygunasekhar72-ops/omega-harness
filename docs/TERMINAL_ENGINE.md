# Terminal engine (Phase 02)

Status: implemented and verified on Windows x86_64 (ConPTY). Unix PTY code is compiled but not yet verified on a Unix host.

## 1. Architecture

`omega-terminal::TerminalManager` owns PTY sessions and their child processes. A UI or client attaches by `TerminalSessionId`; reconnecting to a session never creates a duplicate process. Terminal presentation is kept separate from process ownership.

Backends are selected at runtime by `portable_pty::native_pty_system()`: Windows ConPTY, Unix PTY, macOS PTY. If no native implementation exists, session creation returns `terminal.platform_unavailable` — there is no silent fallback to a non-PTY path.

## 2. Session lifecycle

- `create` requires a valid `ExecutionPermit` for the exact program and arguments, checks the hard session limit, opens the PTY, builds a `CommandBuilder` with structured arguments and a cleared environment, spawns the child, and starts a dedicated blocking reader task.
- `write` sends raw bytes to the PTY master input.
- `output` drains available chunks from a bounded channel into capped scrollback and returns a bounded tail.
- `resize` updates the PTY size and stored session metadata together.
- `try_wait` polls child exit status.
- `close` terminates the child through the PTY provider and aborts the reader task.

## 3. Untrusted output

Terminal output is raw bytes. The harness does **not** parse ANSI/VT escape sequences, execute commands found in output, or let terminal content influence authorization decisions. Escape handling belongs to the presentation layer. Observation during Phase 02: ConPTY emitted a cursor-position report escape sequence (`ESC[6n`) as its first output chunk; this was retained as raw bytes and not interpreted.

## 4. Bounds

- Maximum concurrent sessions is supplied at construction; exceeding it returns `terminal.limit_reached`.
- Scrollback is capped per session; oldest bytes are evicted.
- Output retrieval is capped by the caller's byte limit.
- Reader tasks use bounded Tokio channels (capacity 64 chunks), providing backpressure.

## 5. Known limitations

- Input writes use a Tokio mutex around a blocking `Write`; this is acceptable for small interactive writes but is not a high-throughput path.
- Process-tree termination semantics depend on the PTY provider and platform; only Windows ConPTY has been tested.
- No terminal history persistence, session attachment protocol, or terminal UI exists yet.
- No ANSI parser is provided; clients must implement safe rendering.

## 6. Verification evidence

Phase 02 report: live ConPTY session created, output produced, scrollback cap enforced, resize metadata updated, session closed cleanly; missing-session and untrusted-origin negative tests; all quality gates.
