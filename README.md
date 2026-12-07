# OMEGA

**Local-first, provider-independent, Rust-first AI software engineering harness with governed capability evolution.**

> Status: Phases 00-39 implemented and verified on Windows x86_64. All 468 catalogue tools have a typed, authorization-gated outcome. `tool-audit` distinguishes substantive outcomes from explicit placeholders rather than claiming all 468 perform real work: 313 are substantive and 6 are named stubs. 193 tests pass and all quality gates pass, including `cargo audit` and `cargo deny`. The full gate runs green in GitHub Actions on Windows x86_64, Linux x86_64, Linux aarch64 and macOS arm64 — four jobs, 193 tests each, with the ARM64 job asserting `uname -m` = `aarch64` before it runs; a macOS-only fixture race surfaced on the fourth run and is fixed, with regression tests. Repository indexing is measured from 10k to 5M LOC; candidate isolation is digest-bound with trusted-only approval. The real agent loop has been executed against a hosted provider, including an authorized file read and a conflict-safe file write. Signed releases, Android CI artifacts, and an adversarial supervisor still require user-provided access or authority.

## Quick start

```powershell
.\scripts\verify.ps1
cargo run -p omega-cli -- status
cargo run -p omega-cli -- agent-demo --workspace <dir> --policy <policy.json> --fixture <model.json> --task "inspect a file" --db <state.db>
cargo run -p omega-cli -- catalogue --text read_file
cargo run -p omega-cli -- tool-audit
cargo run -p omega-cli -- tool-run --id calculator --args-file <args.json>
cargo run -p omega-cli -- tool-async-run --id browser_open --args-file <args.json> --program <chrome>
cargo run -p omega-cli -- tool-adapter-run --id container_health_check --docker <docker.exe> --args-file <args.json>
cargo run -p omega-cli -- provider-live --provider openai --base-url <url> --model <model> --prompt <text>
cargo run -p omega-cli -- agent-live --workspace <dir> --policy <policy.json> --db <state.db> --base-url <url> --model <model> --task <text> --tool-calling-source user_declared
cargo run -p omega-cli -- evaluate
cargo run -p omega-cli -- health
cargo run -p omega-cli -- proposal-create --store <file> --task <uuid> --reason missing_capability --evidence <text> --target <component> --level 1
cargo run -p omega-cli -- proposal-transition --store <file> --id <uuid> --state submitted
cargo run -p omega-cli -- release-inspect --store <file>
cargo run -p omega-cli -- harness-recursion --root <harness-dir> --workspace <dir> --task <text> --base-url <url> --model <name> --key-file <file> --surface tool_guidance --patch-path harness/tools.md --patch-file <candidate.md> --ledger <ledger.jsonl> --library <library.json>
cargo run -p omega-cli -- subagents-run --workspace <dir> --tasks-file <tasks.json> --base-url <url> --model <name> --key-file <file>
cargo run -p omega-cli -- scale-benchmark --loc 5000000 --files 1000 --iterations 2
cargo run -p omega-cli -- candidate-stage --source <dir> --proposal <uuid>
```

## Architecture

Virtual Cargo workspace with downward-only dependency tiers and workspace-wide `unsafe_code = "forbid"`:

- Tier 0: `omega-error`, `omega-types`
- Tier 1: `omega-config`, `omega-events`, `omega-policy`, `omega-candidate`
- Tier 2: `omega-storage`, `omega-runtime`, `omega-context`, `omega-memory`
- Tier 3: `omega-execution`, `omega-terminal`, `omega-provider`, `omega-capabilities`, `omega-skills`, `omega-repository`, `omega-dev`, `omega-browser`, `omega-plugins`, `omega-mcp`, `omega-evolution`, `omega-catalogue`, `omega-toolkit`
- Tier 4: `omega-agent`, `omega-orchestration`, `omega-cli`, `omega-tui`, `omega-protocol`, `omega-scale`
- Tier 5 gated: `omega-update`
- Test/bench/ops: `omega-integration`, `omega-bench`, `omega-robustness`, `omega-evaluation`, `omega-observability`, `omega-plan`, `omega-resources`, `omega-verification`, `omega-supervisor`

Authorization is centralized: every action requires a permit bound to a request digest. No model output or repository content can grant permissions.

## Documentation

- [Product requirements](docs/PRODUCT_REQUIREMENTS.md)
- [Research report](docs/RESEARCH_REPORT.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Capability system](docs/CAPABILITY_SYSTEM.md)
- [Catalogue](docs/CATALOGUE.md)
- [Tool execution](docs/TOOLKIT.md)
- [Async tools](docs/ASYNC_TOOLS.md)
- [Mobile UI components](docs/UI_COMPONENTS.md)
- [Adapters](docs/ADAPTERS.md)
- [Agent runtime](docs/AGENT_RUNTIME.md)
- [Provider gateway](docs/PROVIDER_GATEWAY.md)
- [Execution / terminal / browser](docs/EXECUTION_ENGINE.md), [docs/TERMINAL_ENGINE.md](docs/TERMINAL_ENGINE.md), [docs/BROWSER_ENGINE.md](docs/BROWSER_ENGINE.md)
- [Context engineering](docs/CONTEXT_ENGINEERING.md)
- [Self-improvement](docs/SELF_IMPROVEMENT.md)
- [Update and recovery](docs/UPDATE_AND_RECOVERY.md)
- [Benchmarks](docs/BENCHMARKS.md)
- [Acceptance matrix](docs/ACCEPTANCE_MATRIX.md)
- [Approval model](docs/APPROVAL_MODEL.md)
- [Supervisor boundary](docs/SUPERVISOR_BOUNDARY.md)
- [Testing strategy](docs/TESTING_STRATEGY.md)
- [UI integration](docs/UI_INTEGRATION.md)
- [Android APK](docs/APK_BUILD.md)
- [Laptop interface and desktop app](docs/LAPTOP_APP.md)
- [Release notes](docs/RELEASE_NOTES.md)
- [Release process](docs/RELEASE_PROCESS.md)
- [Security policy](docs/SECURITY.md)
- [Harness recursion (HarnessÂ² pattern)](docs/HARNESS_RECURSION.md)
- [Harness comparison: OMEGA vs OpenCode vs Codex](docs/HARNESS_COMPARISON.md)
- [Phase reports](docs/phase-reports/)

## License

Apache-2.0. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

