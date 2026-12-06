# Third-party notices

OMEGA is licensed under Apache-2.0. The complete transitive dependency set and exact versions are recorded in `Cargo.lock`; this notice lists direct dependencies selected by the project.

| Crate | Version (from Cargo.lock) | License | Purpose |
|---|---|---|---|
| serde | 1.0.229 | MIT/Apache-2.0 | Versioned domain serialization |
| serde_json | 1.0.154 | MIT/Apache-2.0 | JSON protocol payloads |
| tokio | 1.54.1 | MIT | Async runtime, channels, process control |
| clap | 4.6.10 | MIT/Apache-2.0 | CLI parsing |
| tracing | 0.1.44 | MIT | Structured diagnostics |
| tracing-subscriber | 0.3.23 | MIT | Subscriber implementation |
| rusqlite | 0.43.0 | MIT | SQLite persistence |
| libsqlite3-sys | 0.40.0 | MIT | Bundled SQLite C library |
| uuid | 1.29.3 | MIT/Apache-2.0 | Opaque identifiers |
| sha2 | 0.10.9 | MIT/Apache-2.0 | Integrity digests |
| command-group | 5.0.1 | MIT/Apache-2.0 | Process-group/job-object lifecycle control |
| portable-pty | 0.9.0 | MIT/Apache-2.0 | PTY/ConPTY backend |
| reqwest | 0.13.5 | MIT/Apache-2.0 | Provider HTTP transport |
| async-trait | 0.1.92 | MIT/Apache-2.0 | Dyn-compatible async provider/runtime traits |
| futures-util | 0.3.x | MIT/Apache-2.0 | Stream combinators |
| tokio-tungstenite | 0.30.0 | MIT/Apache-2.0 | CDP WebSocket transport |
| base64 | 0.22.1 | MIT/Apache-2.0 | Screenshot decoding |
| AICSS Approval Card pattern | free component, MIT (https://www.aicss.dev/license) | MIT | Adapted as a plain HTML/CSS/JS approval card in `docs/mobile.html`; author @kvnkld. Pro components were not used or reconstructed. |
| Harness² architecture (Google Research) | https://github.com/google-research/harness2 | Apache-2.0 | Architectural pattern studied (eight editable surfaces, Propose–Probe–Compose, improvement library) and reimplemented in original Rust in `omega-recursion`. No source code copied. |

Transitive dependencies are not re-licensed by this notice. Review `Cargo.lock` and each crate's published license before redistribution. A automated license audit (`cargo-deny`) and advisory check (`cargo-audit`) are not yet wired into CI and must not be claimed as complete.
