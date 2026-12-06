# OMEGA 0.1.0 â€” Developer Preview

Not a production release. Read the limitations before use.

## Verified in this build

- `cargo test --workspace` → 186 passed, 0 failed
- `scripts/verify.ps1` → ALL GATES PASSED (fmt, check, test, clippy, release build, supply chain)
- Docker integration test passed with Docker 29.10.1
- Live NVIDIA provider check → HTTP 200, usage reported
- Live agent loop → real `file.hash` → `file.write` with conflict protection
- Live bounded parallel subagents → 2 tasks, id-bound results
- Real MCP stdio transport with environment isolation
- Live Proposeâ€“Probeâ€“Compose cycle → worsening patch correctly rejected
- `omega evaluate` → 20/20 deterministic fixture scenarios
- Repository indexing measured from 10k to 5M LOC
- 468 catalogue tools produce typed outcomes; synthetic ones are counted explicitly

## What this is

A local-first, provider-independent Rust harness with governed
self-improvement. Core is Rust, Apache-2.0, `unsafe_code = "forbid"`.
No mandatory backend, account or telemetry.

## Limitations

- Windows x86_64 only. No Linux/macOS/Android builds or installers.
- No maintainer signature, SBOM, provenance or git tag. The development signing
  key is for pipeline testing only.
- Supervisor is an in-process API boundary, not an OS-enforced sandbox.
- Not all 468 catalogue tools perform real operations; `omega tool-audit`
  reports synthetic outcomes separately.
- Graphical UI is user-owned and not yet integrated.
- Self-improvement supports one patch per step, not `k`-budget multi-patch
  recursion; failed-startup recovery is untested.
- Security completeness is not claimed.

## Installation

Build from source with Rust 1.100.1:

```
cargo build --release
```

Verify artifacts after building:

```
powershell -ExecutionPolicy Bypass -File .\scripts\release_manifest.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\release_check.ps1
```

## Privacy

Live provider checks send the prompt to the configured provider. Credentials
are read from the environment or a user-only local file and are never printed.
No source code is uploaded by the harness itself.

