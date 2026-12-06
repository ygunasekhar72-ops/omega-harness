# UI integration contract

Status: ready to receive externally produced UI files. The harness side is implemented and verified.

## 1. What is already built (harness side)

| Layer | Crate / artifact | Stable interface |
|---|---|---|
| CLI | `omega-cli` | `target/release/omega-cli.exe` (see `--help` for current subcommands) |
| Agent runtime | `omega-agent` | `AgentRuntime::run`, `AgentTask`, `AgentReport`, checkpoints |
| Authorization | `omega-policy` | `Policy::decide`, `ToolPermit`, `ExecutionPermit`, `ApprovalId` |
| Provider gateway | `omega-provider` | canonical requests, adapters, capability provenance |
| Tools | `omega-toolkit`, `omega-toolkit-async`, `omega-adapters` | 468 catalogue ids with typed, authorization-gated outcomes; synthetic ones reported by `tool-audit` |
| Persistence | `omega-storage` | schema v3: tasks, checkpoints, memory, events |
| Local client protocol | `omega-protocol` | versioned JSON envelopes, token access control |
| Events | `omega-events` | typed envelopes with correlation ids |

Verified state (current): `cargo test --workspace` → 186 passed; `scripts/verify.ps1` → ALL GATES PASSED; `scripts/release_check.ps1` → RELEASE_CHECK_PASSED. `omega tool-audit` reports typed vs synthetic outcomes separately.

## 2. Integration points for an external UI

### Option A — CLI subprocess (simplest, already proven)

The UI calls the release binary with structured arguments. Existing examples in `scripts/local_ui_server.py`:

```
omega status
omega tool-audit
omega catalogue --text <query> --limit <n>
omega policy-decide --tool <id> --decision allow|deny
omega agent-demo --workspace <dir> --policy <file> --fixture <file> --task <text> --db <file>
omega repo-inspect --root <dir> --query <term>
omega memory-query --db <file> --scope <scope>
omega tui-render --session <id> --objective <text>
omega agent-live --workspace <dir> --policy <file> --db <file> --base-url <url> --model <name> --task <text>
omega evaluate [--scenario <id>]
omega health [--credential-env <name>]
omega subagents-run --workspace <dir> --tasks-file <file> --base-url <url> --model <name> --key-file <file>
omega harness-recursion --root <dir> --workspace <dir> --task <text> --base-url <url> --model <name> --key-file <file> --surface <name> --patch-path <path> --patch-file <file> --ledger <file> --library <file>
omega proposal-create / proposal-inspect / proposal-transition --store <file> ...
omega release-verify / release-validate / release-approve / release-activate / release-rollback / release-inspect --store <file> ...
```

Return values are JSON on stdout where structured output is expected; errors are stable codes on stderr with safe context only.

### Option B — local protocol crate

`omega-protocol` defines `RequestEnvelope { version, request_id, method, params, token }` and `ResponseEnvelope`, plus `LocalProtocolServer::serve_loopback`. It binds only to a caller-supplied address and requires a shared token.

## 3. What I need from you

1. UI files and their absolute/relative paths.
2. Framework and build commands (React / Vue / Svelte / static HTML / other).
3. Which harness capabilities the UI must call, mapped to the commands or protocol methods above.
4. Any new endpoint or data shape the UI expects.
5. License/attribution for any third-party UI components.
6. Which files I may replace (currently `docs/mobile.html`, `docs/preview.html`, `scripts/local_ui_server.py` are provisional harness-owned previews).

## 4. What I will do after receiving the files

- Read every file before editing; preserve your work.
- Wire UI actions to the real harness commands through an adapter layer; no UI-side agent logic.
- Add or extend tests for the integration boundary.
- Re-run `cargo fmt --all --check`, `cargo check --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release`.
- Record exact commands and results in a phase report; never claim a UI works without evidence.
- Keep credentials out of the UI, protocol, logs, and errors.
