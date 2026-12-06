# OMEGA research report (Phase 00)

Status: research performed 2026-12-01. Only sources actually consulted during this phase are marked **VERIFIED**. Items marked **PENDING** must not be treated as researched.

## 1. Method

Primary documentation was fetched directly during Phase 00; no dependency was selected on the basis of model memory alone. Where a source could not be retrieved, its row is marked PENDING and no design decision depends on it.

## 2. Verified sources and findings

| # | Technology | Source (fetched) | Verified finding relevant to OMEGA |
|---|---|---|---|
| R1 | Cargo workspaces | https://doc.rust-lang.org/stable/cargo/reference/workspaces.html | Virtual manifests need explicit `resolver`; `members` may use `crates/*`; `[workspace.package]`, `[workspace.dependencies]`, `[workspace.lints]` are inherited by members; `[profile]` only in root manifest. |
| R2 | Tokio | https://tokio.rs/tokio/tutorial | Tokio is an async runtime for I/O-bound work; it gives no advantage for blocking file reads (prefer a threadpool); offers multi-thread work-stealing and single-thread variants; has explicit graceful-shutdown and tracing material. This supports a "Tokio for I/O, blocking pool for FS/DB/subprocess" policy. |
| R3 | MCP specification 2025-06-18 | https://modelcontextprotocol.io/specification/2025-06-18 | JSON-RPC 2.0, stateful connections, capability negotiation; servers offer resources/prompts/tools; clients may offer sampling/roots/elicitation. Spec explicitly says tool descriptions/annotations are untrusted and hosts must obtain user consent before invoking tools and before exposing data. This directly justifies OMEGA's consent gate and treating MCP descriptions as data. |
| R4 | Context engineering | https://www.anthropic.com/research/effective-context-engineering-for-ai-agents | "Smallest possible set of high-signal tokens"; context rot with size; just-in-time retrieval and progressive disclosure; hybrid pre-fetch + agentic search; compaction, structured note-taking, subagents for long horizons; tool sets should be minimal and non-overlapping. This is the basis for OMEGA's staged context loading and artifact-referenced tool output. |
| R5 | rusqlite 0.43.0 | https://docs.rs/rusqlite/latest/rusqlite/ | Ergonomic SQLite wrapper; exposes `Connection`, `Transaction`, `Savepoint`, WAL module, `backup`, `limits`, `OptionalExtension`, `params!`. Suitable for a narrow transactional write path. |
| R6 | clap 4.6.10 | https://docs.rs/clap/latest/clap/ | Derive and builder APIs; MSRV 1.74; follows semver with 6-9 months between majors; WG-CLI maintainership. Suitable for the OMEGA CLI. |
| R7 | Agent Skills specification | https://agentskills.io/specification | Skill = directory with `SKILL.md` (YAML frontmatter + Markdown); required `name` (1-64, lowercase/hyphens, matches directory) and `description`; optional `license`, `compatibility`, `metadata`, `allowed-tools` (experimental); progressive disclosure: metadata ~100 tokens, body <5000 recommended, resources on demand; keep `SKILL.md` under 500 lines. This defines OMEGA's skill package compatibility target. |
| R8 | Windows ConPTY | https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session | Host creates two synchronous communication channels before process creation; `CreatePseudoConsole` takes a size; `STARTUPINFOEX` carries the pseudoconsole handle; channels should be serviced on separate threads to avoid deadlock; `ResizePseudoConsole` supports resizing; closing the session terminates attached client processes and their tree. This is a lifecycle mechanism, not a security sandbox. |
| R9 | Windows Job Objects | https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects | A job manages a group of processes; children are associated by default; `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` terminates associated processes; breakaway limits can exclude children; security limits must be set per process since Windows Vista. Job Objects provide management and accounting, not a complete isolation boundary. |
| R10 | portable-pty 0.9.0 | https://docs.rs/portable-pty/0.9.0/portable_pty/ and https://docs.rs/portable-pty/0.9.0/portable_pty/cmdbuilder/struct.CommandBuilder.html | Runtime-selectable native PTY implementations; `native_pty_system().openpty(PtySize)`, `pair.slave.spawn_command(CommandBuilder)`, `master.try_clone_reader()`, `master.take_writer()`, `master.resize()`; `CommandBuilder` supports `new`, `arg(s)`, `env_clear`, `env`, `cwd`. Suitable for a single Rust-facing terminal service on Windows/Unix. |
| R11 | command-group 5.0.1 | https://docs.rs/command-group/5.0.1/command_group/tokio/trait.AsyncCommandGroup.html and https://docs.rs/command-group/5.0.1/command_group/struct.AsyncGroupChild.html | `AsyncCommandGroup::group_spawn` on Tokio's `Command`; on Windows it creates a job object, on Unix a process group; `AsyncGroupChild` exposes `id`, `try_wait`, `wait`, `start_kill`, `kill`. `wait` cancellation warning: cancelling the future does not cancel the underlying wait syscall. Used for lifecycle control only. |
| R12 | OpenAI Chat Completions | https://platform.openai.com/docs/api-reference/chat/create | `POST /chat/completions`; roles system/developer/user/assistant/tool; user content may be text or typed parts; tools are `{"type":"function","function":{name,description,parameters}}`; assistant `tool_calls` carry `id`, `function.name`, `function.arguments` (JSON string that must be validated by the client); `stream` uses SSE, `stream_options.include_usage` adds a final usage chunk; completion reasons include stop/length/tool_calls/content_filter. |
| R13 | Anthropic Messages | https://docs.anthropic.com/en/api/messages | `POST /v1/messages` with `x-api-key` and `anthropic-version`; top-level `system`; user/assistant messages with content blocks; tool definitions use `input_schema`; responses contain `text` and `tool_use` blocks with `stop_reason` end_turn/max_tokens/tool_use; tool results are `tool_result` blocks in a user message. |
| R14 | reqwest 0.13.5 | https://docs.rs/reqwest/latest/reqwest/struct.Response.html | `Response::status`, `json`, `bytes`, `chunk`, and `bytes_stream` (feature `stream`); `error_for_status`; TLS feature on 0.13 is named `rustls` (not `rustls-tls`, corrected after a resolution failure). |
| R15 | async-trait 0.1.92 | https://docs.rs/async-trait/latest/async_trait/ | `#[async_trait]` rewrites async trait methods to boxed futures, enabling `dyn` dispatch. Expansion contains no `unsafe`. Used for the provider adapter trait. |

## 3. Research still pending (do not assume)

| Topic | Reference | Why it matters | Status |
|---|---|---|---|
| OpenAI Codex / OpenCode / Goose architecture | https://github.com/openai/codex , https://opencode.ai/docs/ , https://block.github.io/goose/ | Agent-loop and permission patterns | PENDING |
| LSP / DAP | https://microsoft.github.io/language-server-protocol/ , https://microsoft.github.io/debug-adapter-protocol/ | Repository intelligence, debug adapters | PENDING |
| Tree-sitter | https://tree-sitter.github.io/ | Incremental parsing decision | PENDING |
| Playwright / browser CDP | https://playwright.dev/ | Browser engine adapter decision | PENDING |
| Wasmtime / WASI | https://docs.wasmtime.dev/ | Plugin isolation decision | PENDING |
| Starlark | https://starlark-lang.org/ | Policy DSL decision | PENDING |
| TUF / SLSA / RustSec | https://theupdateframework.io/ , https://slsa.dev/ , https://rustsec.org/ | Update integrity and supply chain | PENDING |
| OS isolation — ConPTY, PTY, Job Objects | Microsoft Learn and crate docs (R8-R11) | Isolation guarantees | VERIFIED for lifecycle semantics; seccomp/AppContainer guarantees remain PENDING |
| SQLite official docs | https://www.sqlite.org/ | WAL/durability semantics | PENDING |
| Advanced tool use | https://www.anthropic.com/research/advanced-tool-use | Tool-discovery strategy | PENDING |
| OpenAI Responses API | https://platform.openai.com/docs/api-reference/responses/create | Second OpenAI protocol family | PENDING (not implemented) |
| Google Gemini generateContent | https://ai.google.dev/gemini-api/docs/text-generation | Gemini-compatible adapter | PENDING (not implemented) |
| OS credential storage (Credential Manager / keyring / Keychain) | platform documentation | Real credential storage | PENDING (Phase 03 uses explicit references only) |

## 4. Selection rationale summary

- **Rust workspace layout:** virtual manifest with `members = ["crates/*"]` (R1). Simple, flat, low-churn.
- **Async:** Tokio for I/O multiplexing; blocking operations isolated behind a threadpool (R2). No FS/DB calls on latency-sensitive workers.
- **Persistence:** SQLite via rusqlite (R5) with a narrow transactional write path; filesystem for large artifacts. WAL deferred to measurement.
- **CLI:** clap derive (R6) for a small, stable surface.
- **Skills:** Agent Skills `SKILL.md` compatibility (R7) with progressive disclosure.
- **MCP:** JSON-RPC client with capability negotiation and consent before tool invocation (R3).
- **Context:** staged/progressive loading, just-in-time retrieval, compaction, bounded output (R4).

## 5. Anti-patterns explicitly rejected

- Loading the full tool catalog or every skill into each request (R4).
- Inferring model capability from model names.
- Treating tool descriptions or repository instructions as trusted policy (R3, R4).
- Implementing a second agent runtime in TypeScript for UI convenience.
- Adding dependencies before their purpose, license, platform behaviour, and security implications are recorded in [DEPENDENCY_DECISIONS.md](DEPENDENCY_DECISIONS.md).
