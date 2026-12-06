# Phase 03 report — Provider gateway

Date: 2026-12-01. Status: **complete on Windows x86_64 with declared limitations recorded below.** No hosted provider was contacted.

## 1. Phase objective

Implement a provider-independent gateway with canonical models, capability metadata and provenance, credential references, bounded retries, cancellation, fragmented streaming, explicit routing, and adapters for the priority protocols. Verify with deterministic local HTTP fixtures rather than claiming live-provider success.

## 2. Research performed

Primary sources fetched and verified: OpenAI Chat Completions reference, Anthropic Messages reference, reqwest 0.13.5 `Response` API, `async-trait` 0.1.92. Recorded as R12-R15. OpenAI Responses API, Gemini generateContent, and OS credential storage remain PENDING; no implemented feature depends on them.

## 3. Architectural decisions

- Canonical types in `omega-provider`; protocol JSON confined to adapters; no SDK type in core code.
- Capabilities are assertions with provenance; defaults are conservative unknowns; nothing infers from model names.
- `CredentialRef` is opaque; secrets are inserted only into HTTP headers; stores redact in `Debug`.
- `HttpTransport` uses reqwest with timeout, cancellation via `watch`, and bounded exponential retries with deterministic jitter injection.
- SSE decoder is fragment-tolerant; streaming events are delivered over a bounded Tokio channel.
- Routing is explicit (preference, configured default, or sole adapter); no silent switch.
- `async_trait` enables `dyn` adapter dispatch; the macro expansion contains no `unsafe`.

## 4. Implemented components

- `omega-provider`: canonical models, capability registry and gate, credential stores, SSE decoder, retry policy, HTTP transport, adapter trait, gateway.
- `adapters::openai`: OpenAI-compatible Chat Completions, complete and streaming.
- `adapters::anthropic`: Anthropic Messages, non-streaming; streaming returns a typed unsupported error rather than a fake stream.
- CLI `provider-check` for offline capability inspection and enforcement.

## 5. Files created

`crates/omega-provider/Cargo.toml`, `src/{lib,model,capabilities,credentials,sse,retry,transport}.rs`, `src/adapters/{mod,openai,anthropic}.rs`, `tests/http_fixture.rs`, `docs/PROVIDER_GATEWAY.md`, `docs/adr/ADR-0005-canonical-gateway-and-capability-provenance.md`, this report.

## 6. Files modified

Workspace `Cargo.toml` (crate and three dependencies), `omega-cli` manifest and `main.rs`, `docs/RESEARCH_REPORT.md`, `docs/DEPENDENCY_DECISIONS.md`, `docs/THREAT_MODEL.md`, `docs/ACCEPTANCE_MATRIX.md`, `README.md`, `CHANGELOG.md`, `docs/PLATFORM_SUPPORT.md`, `docs/ARCHITECTURE.md`.

## 7. Dependency changes

Added `reqwest 0.13.5` (features `json`, `stream`, `rustls`, default features off), `async-trait 0.1.92`, `futures-util 0.3`. No Python/Node dependency. TLS feature name corrected from `rustls-tls` to `rustls` after dependency resolution failed.

## 8. Security considerations

- No secret is placed in canonical types, errors, or logs. The fixture asserts the Authorization header only inside test code.
- Capability checks happen before HTTP; an undeclared capability produces `capability.unsupported` with no request.
- Malformed tool-call arguments from a provider are preserved as strings for validation, never executed.
- Tool descriptions and repository content remain untrusted data.
- Provider errors expose status and provider code/message but not credentials.
- Residual risk: provider responses are untrusted instructions; the future agent runtime must route every resulting action through authorization.

## 9. Exact build commands

```
cargo fmt --all
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

`scripts/verify.ps1` printed `ALL GATES PASSED` and exited 0.

## 10. Exact test commands

```
cargo test --workspace
cargo test -p omega-provider --test http_fixture
```

Both exited 0 on the final run. CLI smoke:

```
omega provider-check --profile <capabilities.json> --require tool_calling
omega provider-check --profile <capabilities.json> --require vision
```

Results: declared capability exit 0 with `capability verified: tool_calling`; undeclared capability exit 1 with `error: [capability.unsupported] model capability is not declared with evidence`.

## 11. Test results

61 tests passed, 0 failed:

| Crate | Passed | Notes |
|---|---|---|
| omega-cli | 3 | includes provider-check parsing |
| omega-config | 4 | |
| omega-error | 3 | |
| omega-events | 3 | |
| omega-execution | 4 | |
| omega-policy | 4 | |
| omega-provider (unit) | 22 | capabilities, credentials, SSE, retry, normalization, routing |
| omega-provider (loopback HTTP) | 4 | real HTTP complete/stream, Anthropic complete, capability gate |
| omega-runtime | 4 | |
| omega-storage | 3 | |
| omega-terminal | 3 | |
| omega-types | 4 | |

No hosted-provider test was run. Fixture evidence must never be described as live-provider verification.

## 12. Performance observations

No benchmarks were run. Loopback tests completed in 0.03 seconds total; this is a fixture observation, not a provider latency claim.

## 13. Actual failures encountered

1. reqwest 0.13 does not have a `rustls-tls` feature; dependency resolution failed.
2. Workspace warned about an unused `omega-provider` dependency before the CLI used it.
3. Clippy reported three redundant closures, three collapsible `if` statements, one loop that should be `while let`, and two field assignments after `Default::default()`.
4. The first `ProviderAdapter` trait included an `id()` method that returned a fabricated default id for both adapters; this was a design error.
5. Loopback tests created a `watch` channel and dropped the sender, so the transport correctly interpreted the closed channel as cancellation and returned `provider.cancelled`.
6. The CLI `provider-check` blocking closure returned `std::io::Result<String>` instead of the crate's `Result<String>`.

## 14. Root causes

1-3, 6: API/version details and lint findings resolved from compiler and Clippy diagnostics.
4: provider identity belongs to registration, not to the adapter implementation; embedding it in the adapter would invite a false identity.
5: test fixture lifetime error, not a production bug — a closed cancellation channel genuinely means cancellation.

## 15. Fixes

1. Changed the TLS feature to `rustls` and documented the version difference.
2. Wired `omega-provider` into the CLI with a real `provider-check` command.
3. Replaced closures with function references, used let-chains, converted the decoder loop to `while let`, and used struct update syntax in tests. No lint suppression was used.
4. Removed `id()` from the trait; `RegisteredAdapter { provider, adapter }` is the single source of provider identity.
5. Kept the `watch` sender alive in fixtures (`_cancel_tx`).
6. Mapped the I/O error with `OmegaError::from` inside the blocking closure.

## 16. Remaining defects

- No OpenAI Responses API or Gemini adapter.
- No OS credential store; environment references only.
- Anthropic streaming is explicitly unsupported.
- No usage/cost accounting, prompt-caching integration, or provider-specific error taxonomy beyond status/code/message.
- Redirect policy and platform certificate-store behaviour are unreviewed.

## 17. Unverified functionality

All hosted-provider behaviour, live streaming under network failure, token/billing accuracy, TLS behaviour on Linux/macOS, and any provider that does not implement the two verified protocol shapes.

## 18. Blockers

Live-provider verification is blocked by the absence of user-authorized credentials. Responses/Gemini adapters are blocked on pending primary-source research. OS credential storage is blocked on pending platform research.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P3-01 | Protocol research | PARTIALLY VERIFIED (Responses/Gemini pending) |
| P3-02 | Canonical models | VERIFIED PASS |
| P3-03 | Capability provenance | VERIFIED PASS |
| P3-04 | Pre-network capability gate | VERIFIED PASS |
| P3-05 | Credential redaction | VERIFIED PASS |
| P3-06 | Bounded retries/cancellation | VERIFIED PASS |
| P3-07 | Fragmented SSE | VERIFIED PASS |
| P3-08 | OpenAI-compatible adapter | VERIFIED PASS (loopback HTTP) |
| P3-09 | Anthropic adapter | PARTIALLY VERIFIED (non-streaming only) |
| P3-10 | Explicit routing | VERIFIED PASS |
| P3-11 | Agent runtime integration | NOT IMPLEMENTED |
| P3-12 | Responses/Gemini | NOT IMPLEMENTED |
| P3-13 | OS credential storage | NOT IMPLEMENTED |
| P3-14 | Live provider verification | BLOCKED |
| P3-15 | Quality gates | VERIFIED PASS (61 tests, all gates exit 0) |

## 21. Recommended next phase

Phase 04 — Basic agent runtime. Build the task state machine, session/message services, structured action loop, tool execution coordination, checkpoints, and evidence reporting on top of the existing authorization and provider foundations. Keep provider fixture tests distinct from live tests, keep all actions behind the authorization gateway, and produce the first genuinely working vertical slice that can inspect a project and report actual outcomes.
