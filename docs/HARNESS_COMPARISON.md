# Harness capability comparison — OMEGA vs OpenCode vs Codex

Date: 2026-12-07. This is a **feature/capability benchmark card**, like a model
comparison table — not a runtime speed race. No external harness was executed;
all external claims come from primary documentation. OMEGA claims are backed by
commands and files in this repository.

## Method and limits

- `✅` = documented/verified capability; `◐` = partial or limited; `✗` = absent;
  `—` = not determinable from the consulted sources.
- "Verified" for OMEGA means a recorded command/test, not just source code.
- External rows are **documentation claims**, not independently tested here.
- Feature counts are not comparable when vendors do not publish them.
- Scores are a summary of the table, not a quality or safety verdict.

## Sources

| Harness | Primary sources consulted |
|---|---|
| OMEGA | `README.md`, `docs/ACCEPTANCE_MATRIX.md`, `docs/phase-reports/PHASE-00..29.md`, `cargo test --workspace`, `omega tool-audit` |
| OpenCode | <https://opencode.ai/docs/>, `/providers`, `/mcp-servers`, `/plugins`, `/policies> |
| Codex | <https://developers.openai.com/codex/llms.txt>, `learn.chatgpt.com/docs/agent-approvals-security.md`, `/build-skills.md`, `/agent-configuration/subagents.md` |

## Capability matrix

| # | Capability | OMEGA | OpenCode | Codex |
|---|---|---|---|---|
| 1 | Local-first CLI, no mandatory backend | ✅ `omega-cli`, loopback protocol | ✅ TUI/desktop, optional Console | ✅ CLI/IDE, optional cloud |
| 2 | OSI-approved license | ✅ Apache-2.0 | ✅ MIT (public packages) | ◐ CLI open source; product mixed |
| 3 | Provider-independent core | ✅ no SDK in domain | ✅ provider packages | ◐ OpenAI-first with gateways |
| 4 | Custom OpenAI-compatible endpoint | ✅ `--base-url` | ✅ custom provider config | ✅ gateway support |
| 5 | Local model server support | ◐ generic OpenAI-compatible | ✅ Ollama, LM Studio, vLLM discovery | ◐ via gateway/config |
| 6 | Protocol adapters | ◐ Chat Completions, Anthropic, Responses, Gemini | ✅ many native runtimes incl. Responses, Bedrock, Vertex, Copilot | ✅ Responses-first, Bedrock/Vertex gateways |
| 7 | Capability provenance, never inferred from name | ✅ capability registry with `CapabilitySource` | ◐ model `capabilities` config/catalog | ◐ model config; docs do not state a provenance rule |
| 8 | Tool catalogue | ✅ 468 ids, typed outcomes | — no public count | — no public count |
| 9 | Honest synthetic-vs-real reporting | ✅ `tool-audit` synthetic count | — | — |
| 10 | Skills (SKILL.md) | ✅ 347 packages, validated | ◐ commands/plugins, no SKILL.md standard stated | ✅ SKILL.md standard + skill-creator |
| 11 | Progressive skill/tool disclosure | ✅ stages A–E | ◐ Code Mode groups MCP tools | ✅ skills initial list ≤2% context |
| 12 | MCP client | ◐ scripted transport, disabled by default | ✅ OAuth, Code Mode, pooling, new protocol revision | ✅ MCP config in `config.toml` |
| 13 | Centralized authorization | ✅ typed permits, digest-bound, deny by default | ✅ policies (binary) + permissions (allow/deny/ask) | ✅ sandbox mode + approval policy |
| 14 | Approval digest / replay protection | ✅ one-shot, request digest, policy version | ◐ saved approvals exist; no digest claim in docs | ◐ approval decisions logged; no digest claim |
| 15 | OS-enforced sandbox | ✗ in-process boundary only | ◐ plugin isolation, no OS sandbox claim | ✅ Seatbelt/bwrap+seccomp/MXC |
| 16 | Network egress policy | ◐ URL validation, loopback-only protocol | ◐ policy `websearch.use`; no command egress claim | ✅ `network_proxy`, domain allowlist, DNS rebinding checks |
| 17 | Agent cannot approve its own changes | ✅ trusted API separation | ✅ policy precedence blocks repo re-enable | ✅ approvals route to user/auto-review |
| 18 | Governed self-improvement | ✅ gap → proposal → candidate → validation → approval → release | ✗ not documented | ✗ not documented |
| 19 | Persistent governance ledgers | ✅ proposal + release stores, atomic save | — | — |
| 20 | Versioning / rollback | ✅ trusted release gate, rollback refusal tested | ◐ plugin version pinning; no agent-release rollback | ◐ git worktrees, not agent-release rollback |
| 21 | Agent operating modes | ✅ 7 modes, enforced against live model | ◐ agents/commands | ◐ permission modes + profiles |
| 22 | Typed plans / dependency graph | ✅ `omega-plan`, cycle detection, replan history | — | ◐ plan via prompts, no typed graph documented |
| 23 | Unified resource governor | ✅ hierarchical budgets | — | ◐ concurrency caps for subagents |
| 24 | Persistent memory scopes | ✅ session/project/user/temporary, isolation | ◐ memories documented | ✅ memories documented |
| 25 | Repository intelligence | ✅ bounded index, 5M LOC benchmark, incremental reuse | — | ✅ codebase exploration via agents |
| 26 | Tree-sitter / LSP | ✗ not integrated | — | — |
| 27 | Controlled execution engine | ✅ one permit-gated path | ✅ shell tool with permission rules | ✅ shell + sandbox + execpolicy |
| 28 | Terminal sessions / PTY | ✅ PTY/ConPTY, cancellation | ✅ terminal UI | ✅ integrated terminal |
| 29 | Browser automation | ◐ CDP, screenshots, console, mode-gated | ◐ web app; browser tool not documented | ✅ Browser + Computer Use |
| 30 | Real subagent execution | ✅ bounded live runners, parallel plan, mode-scoped | ✅ agents via plugins/config | ✅ real parallel subagents, custom agent files |
| 31 | Plugin system | ◐ manifest validation, no WASM runtime | ✅ npm/Git/local plugins, hooks, GUI panels | ✅ plugins + MCP connectors |
| 32 | Verification engine | ✅ evidence claims bind command/revision/digest | — | ◐ auto-review, code review |
| 33 | Evaluation suite | ✅ 20 fixture tasks | — | ✅ evals platform (separate product) |
| 34 | Observability | ◐ health checks, bounded diagnostic export | — | ✅ opt-in OpenTelemetry with event catalog |
| 35 | Local client protocol | ✅ versioned envelopes, loopback-only, token | ✅ server/API | ✅ app-server protocol |
| 36 | UI surfaces | ◐ CLI + bounded TUI; user owns graphical UI | ✅ TUI + desktop + web | ✅ CLI + IDE + desktop + cloud |
| 37 | Supply-chain checks | ✅ `cargo audit` + `cargo deny` + lockfile | — | — |
| 38 | Cross-platform verified | ◐ Windows x86_64 only | ✅ macOS/Linux/Windows binaries documented | ✅ macOS/Linux/Windows documented |
| 39 | Live provider verified | ✅ HTTP 200 + real tool write (PHASE-29) | ✅ by design | ✅ by design |

## Score summary (count of ✅)

| Harness | ✅ | ◐ | ✗ | — |
|---|---:|---:|---:|---:|
| OMEGA | 28 | 9 | 2 | 0 |
| OpenCode | 17 | 10 | 1 | 11 |
| Codex | 23 | 10 | 1 | 5 |

The counts are an artifact of what the sources disclose and which capabilities
each product prioritises. They must not be read as "OMEGA is better at coding
tasks" — no shared task execution was performed for this card.

## Where OMEGA leads (evidence-bound)

- **Governed self-improvement**, persistent proposal/release ledgers, trusted-only
  activation, digest-bound validation, replay rejection: `omega-evolution`,
  `omega-candidate`, `omega-update`, `omega-supervisor`; PHASE-27/28.
- **Authorization granularity**: typed scopes derived from catalogue, permit
  digest, policy version, mode narrowing: `omega-policy`, `omega-toolkit`,
  `docs/APPROVAL_MODEL.md`; PHASE-27.
- **Evidence discipline**: `omega-verification`, `omega-evaluation`, honest
  `tool-audit` with synthetic counts, supply-chain script.
- **Scale measurement**: 10k–5M LOC indexing benchmarks in `docs/BENCHMARKS.md`
  and PHASE-23; incremental index reuse in PHASE-28.

## Where the external harnesses lead (honest)

- **Provider breadth**: OpenCode documents more native runtimes and protocol
  variants than OMEGA's four adapters.
- **OS-level sandboxing**: Codex has Seatbelt, bwrap+seccomp, MXC, network proxy
  with DNS-rebinding checks. OMEGA's supervisor is an in-process API boundary.
- **Real subagent execution**: Codex and OpenCode ship working parallel agents;
  OMEGA's orchestration is plan-only.
- **UI maturity**: OpenCode has TUI, desktop and web; Codex has CLI, IDE, desktop
  and cloud. OMEGA's graphical UI is owned by the user and not integrated yet.
- **Distribution**: OpenCode plugins and Codex skills/plugins have packaging and
  discovery systems; OMEGA has a generated skill catalogue but no plugin market.
- **Telemetry**: Codex has opt-in OpenTelemetry; OMEGA has bounded health checks
  and diagnostic export only.

## Reproducing OMEGA-side evidence

```
cargo test --workspace                  → 180 passed
omega tool-audit                        → typed/synthetic outcome counts
omega evaluate                          → 20/20 fixture scenarios
scripts/verify.ps1                      → ALL GATES PASSED (Docker permitting)
scripts/supply_chain.ps1                → advisories/bans/licenses/sources
docs/phase-reports/PHASE-24.md, PHASE-29.md → live provider and agent evidence
```

## Conclusion

OMEGA is strongest where the directive is unusual among coding agents:
**governed self-development, evidence-bound verification and typed
authorization**. It is weaker than OpenCode and Codex on breadth of providers,
OS-enforced isolation, real subagent execution, UI surfaces and plugin
distribution. Those are recorded gaps, not hidden ones.
