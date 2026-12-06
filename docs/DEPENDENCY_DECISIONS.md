# Dependency decisions

## Project license decision

**Selected: Apache License 2.0.**

| Criterion | Decision |
|---|---|
| OSI approval | Yes (Apache-2.0). |
| Rationale | Explicit patent grant is valuable for a harness that will be extended by third-party plugins and skills. Permissive terms maximise adoption without forcing a copyleft boundary around integrations. |
| Alternatives considered | MIT (simpler, no explicit patent grant); GPL-3.0 (copyleft considered inappropriate for an extension host); Unlicense (no patent clarity). |
| Compatibility | Apache-2.0 is compatible with the dependency set selected so far; third-party notices are maintained in `THIRD_PARTY_NOTICES.md` before release. |

This is a licensing decision, not legal advice. Revisit before first public release.

## Selection template

For every major dependency the following are recorded: purpose, official documentation, license, platform compatibility, maintenance status, security implications, resource requirements, alternatives, selection rationale, integration/testing strategy.

## Phase 01 dependency set

| Crate | Version basis | Purpose | Docs | License | Platforms | Maintenance | Security notes | Alternatives | Rationale | Integration test |
|---|---|---|---|---|---|---|---|---|---|---|
| `serde` | 1.x | Versioned serialization of domain types | https://docs.rs/serde | MIT/Apache-2.0 | all Rust targets | active | derive macros are build-time executable code; pin and review | `rmp-serde`, manual codecs | ubiquitous, safe default, compile-time schema | round-trip + version-tagged fixture tests |
| `thiserror` | 2.x | Typed domain errors with stable codes | https://docs.rs/thiserror | MIT/Apache-2.0 | all | active | derive-only; no runtime code | `anyhow` (untyped, rejected for domain boundaries) | errors need stable codes and categories | error-code/redaction unit tests |
| `tokio` | 1.x | I/O-bound async runtime, bounded channels, cancellation | https://tokio.rs/tokio/tutorial (R2) | MIT | Windows/Linux/macOS | active | no FS/DB on runtime workers; bounded spawns only | `async-std`, `smol` | ecosystem and documented shutdown guidance | cancellation/shutdown tests |
| `clap` | 4.x | CLI parsing | https://docs.rs/clap/latest/clap/ (R6) | MIT/Apache-2.0 | all | active (WG-CLI, MSRV 1.74) | no shell execution from parsed args | `structopt` (unmaintained), `argh` | stable API and derive support | CLI help + argument validation tests |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | Structured logs and correlation ids | https://docs.rs/tracing | MIT | all | active | redaction layer required; never log credentials | `log` + `env_logger` | spans carry correlation ids across subsystems | log capture test asserting no secrets |
| `rusqlite` | 0.43.x (R5) | Local transactional persistence | https://docs.rs/rusqlite/latest/rusqlite/ | MIT | Windows/Linux/macOS | active | `bundled` feature builds SQLite from C source; review build script; avoid `load_extension` | `sqlx` (larger async surface), `redb` | narrow sync write path fits SQLite single-writer model | in-memory DB migration + transaction tests |
| `uuid` | 1.x | Opaque typed identifier backing | https://docs.rs/uuid | MIT/Apache-2.0 | all | active | v4 randomness source reviewed | ULID, `nanoid` | standard, compact, no semantics | id uniqueness/serialization tests |

### Resolved versions and deviations (Phase 01)

`Cargo.lock` pins: serde 1.0.229 (features `derive`, `rc`), serde_json 1.0.154, tokio 1.54.1, clap 4.6.10, tracing 0.1.44, tracing-subscriber 0.3.23, rusqlite 0.43.0 with `bundled`, libsqlite3-sys 0.40.0, uuid 1.29.3, sha2 0.10.9. 101 packages locked.

Deviations from the Phase 00 table, with reasons:

- `thiserror` was removed before the first build. The error type is hand-written so that code, category, retryability, and safe context are explicit and reviewable.
- serde gained the `rc` feature so `Arc<str>` can be serialized. This keeps `OmegaError` small enough for Clippy's `result_large_err` gate without suppressing the lint. A first attempt to box the context map was rejected by Clippy's `box_collection` lint and was reverted.
- Phase 01 configuration uses JSON instead of TOML. This avoids adding a parser before a requirement for human-authored config exists; the format is versioned by serde structure and validated at load time. Starlark remains deferred pending research.
- `rusqlite` uses the `bundled` feature. It compiled and passed integration-style tests on Windows x86_64; this must be re-verified on other targets.

### Phase 02 dependency set

| Crate | Version | Purpose | Docs | License | Platforms | Maintenance | Security implications | Alternatives | Rationale | Integration test |
|---|---|---|---|---|---|---|---|---|---|---|
| `command-group` | 5.0.1 (`with-tokio` feature) | Process-group/job-object lifecycle control for managed subprocesses | https://docs.rs/command-group/5.0.1/command_group/ | MIT/Apache-2.0 | Windows, Unix | active | Lifecycle only, **not** a sandbox; breakaway limits and wait-cancellation caveats are documented; no OS-level resource isolation claimed | `std::process::Command` alone (orphans children), manual Win32 FFI | Verified API and Windows/Unix semantics; single controller path | Live execution test with exit evidence, output-budget kill, denial tests |
| `portable-pty` | 0.9.0 | Cross-platform PTY/ConPTY terminal backend | https://docs.rs/portable-pty/0.9.0/portable_pty/ | MIT/Apache-2.0 | Windows, Linux, macOS | active (part of wezterm) | Raw output may contain control sequences treated as untrusted data; no personal profile import; dedicated reader task avoids ConPTY deadlock | hand-written FFI (unsafe, platform risk), external emulator (couples UI to process ownership) | Runtime-selectable native backend behind one Rust API | Live ConPTY session, bounded scrollback, resize, close |

Note: the crate's Cargo feature is named `with-tokio` (not `tokio`); this was corrected after the first compilation attempt.

### Phase 03 dependency set

| Crate | Version | Purpose | Docs | License | Platforms | Maintenance | Security implications | Alternatives | Rationale | Integration test |
|---|---|---|---|---|---|---|---|---|---|---|
| `reqwest` | 0.13.5 (`json`, `stream`, `rustls`; default features off) | HTTP transport for provider APIs | https://docs.rs/reqwest/latest/reqwest/struct.Response.html | MIT/Apache-2.0 | Windows/Linux/macOS | active | TLS verification enabled; no credential values logged; no redirect-following policy review yet | raw `hyper`, blocking `ureq` | Documented streaming and JSON APIs; async fits the gateway | Loopback HTTP fixture tests complete, streaming, Anthropic, and capability gate |
| `async-trait` | 0.1.92 | `dyn`-compatible async provider adapter trait | https://docs.rs/async-trait/latest/async_trait/ | MIT/Apache-2.0 | all | active | macro expansion contains no `unsafe`; boxed futures are bounded by request timeouts | hand-written `Pin<Box<dyn Future>>` signatures | Verified behaviour and minimal API surface | Compiles and runs under `-D warnings` |
| `futures-util` | 0.3 | Consume `reqwest` byte streams into normalized events | https://docs.rs/futures-util | MIT/Apache-2.0 | all | active | stream is bounded by channel capacity (64) and cancellation | custom stream state machine | Standard combinators reduce bespoke concurrency code | Fragmented SSE integration test |

Note: reqwest 0.13 names its TLS feature `rustls`; `rustls-tls` (used in older versions) fails dependency resolution. Corrected after the first resolution attempt.

## Toolchain / MSRV

- Installed during Phase 00: `rustc 1.100.1`, `cargo 1.100.1` (host `x86_64-pc-windows-msvc`). Verified by direct invocation.
- MSRV is recorded in `rust-toolchain.toml`. Dependencies are selected with MSRV below the pinned toolchain; clap documents MSRV 1.74 (R6).
- Host linker was verified by compiling and running a standalone Rust binary. No VS `cl.exe`/`link.exe` on PATH; the toolchain nevertheless linked successfully via the available linker. This must be re-verified on each target platform.

## Dependency policy

1. `Cargo.lock` is committed for application builds.
2. `cargo-deny` and `cargo-audit` are evaluated before release; advisory checks are never described as proof of absence of vulnerabilities.
3. Build scripts and procedural macros are treated as executable dependencies and reviewed.
4. No dependency is added solely to increase apparent capability coverage.
5. Third-party notices are generated before release and checked into `THIRD_PARTY_NOTICES.md`.

## Deferred dependencies (no decision yet)

Tree-sitter, reqwest/hyper, Wasmtime, Starlark, ratatui, playwright-driver, sqlite migration tooling, property-testing/fuzz tooling. Each requires the research rows in [RESEARCH_REPORT.md](RESEARCH_REPORT.md) to be completed first.
