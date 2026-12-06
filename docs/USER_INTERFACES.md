# User interfaces and local protocol (Phase 13)

Status: implemented and verified on Windows x86_64. Presentation remains separate from agent behaviour.

## 1. CLI

The CLI is the minimal usable surface from Phase 01 onward. It exposes status, config validation, database initialization, event listing, authorized execution/terminal operations, provider capability checks, the agent demo vertical slice, capability/skill/repository/memory/context queries, build/test/artifact/editor services, browser checks, orchestration planning, plugin/MCP/governance commands, TUI rendering, local protocol handling and release verification. No UI command implements agent logic.

## 2. TUI direction

`omega-tui` renders a minimal, flat, light claymorphism dashboard: soft neutral background (`48;5;255`), slightly raised card surface, low-contrast borders, restrained blue accent, muted secondary text, no heavy gradients or skeuomorphic depth. Sections cover requirements, tool activity, plan, subagents, approvals, improvements and diagnostics. Rendered output is capped at 65,536 bytes; oversized state is rejected rather than silently truncated. This is a presentation renderer, not yet an interactive event loop.

## 3. Local client protocol

`omega-protocol` defines versioned `RequestEnvelope`/`ResponseEnvelope` JSON frames. Every request carries a shared token; the server rejects empty tokens, wrong versions, unknown methods and unauthorized callers. `serve_loopback` binds only to a caller-supplied address and never defaults to a public interface. Messages are size-bounded.

## 4. Verification evidence

- 2 `omega-tui` tests: expected sections/palette present, oversized state rejected.
- 4 `omega-protocol` tests: valid ping, unauthorized/wrong-version rejection, empty-token rejection, real loopback TCP round-trip.
- CLI `tui-render --session s1 --objective "inspect project"` printed the styled dashboard (exit 0).
- CLI `protocol-handle --token client-token --server-token server-token --method ping` returned `protocol.unauthorized` (exit 1); matching tokens returned `"result":"pong"` (exit 0).
- All workspace gates passed (127 tests, clippy clean).

## 5. Limits

No interactive key handling, streaming redraw, file-diff widget, approval dialog, or desktop/web/mobile client yet. The protocol currently supports `ping` and `status` methods only.
