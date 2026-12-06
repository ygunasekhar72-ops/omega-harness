# Phase 30 report â€” Adopting HarnessÂ² and external harness leads

Date: 2026-12-07. Status: complete for this cycle; remaining gaps listed.

## 1. Plan → check → build → verify → repair → repeat

**Plan:** adopt the most material leads from Codex/OpenCode and HarnessÂ²:
real bounded subagent execution, a real MCP stdio transport, and recursive
harness self-improvement (eight editable surfaces, Proposeâ€“Probeâ€“Compose,
persistent improvement library).

**Check:** OpenCode/Codex CLI availability verified; their capabilities read
from primary docs; HarnessÂ² repository verified (`git ls-remote`) and studied
in a temp clone (Apache-2.0, no source copied). Live NVIDIA key re-validated
(HTTP 200).

## 2. Built

- `omega-mcp::stdio::StdioMcpTransport`: real child-process JSON-RPC transport,
  env cleared and only caller-supplied variables passed, bounded reads with
  timeout, child killed on drop. Test proves environment isolation.
- `omega-recursion`: eight editable surfaces with path allowlists and byte
  caps; invariant checks; Proposeâ€“Probeâ€“Compose; append-only ledger; bounded
  improvement library. Adapted from HarnessÂ²'s architecture in original Rust.
- `HarnessOverlay` in `omega-agent`: snapshot text injected as untrusted data
  into system prompt, tool descriptions and memory. Never changes policy.
- `omega harness-recursion`: probes baseline and candidate with the same live
  model, composes only improving patches, persists ledger and lessons.
- `omega subagents-run`: real bounded parallel subagents with mode-scoped tools,
  task-id-bound results and per-profile deadlines. `SubagentRunner` trait
  changed to receive the full task so results bind to exact ids.

## 3. Problems found by real testing and repaired

1. MCP test could not spawn `python`: `env_clear()` removed PATH and bare-name
   resolution hit a WindowsApps stub. Fixed with executable resolution using
   PATHEXT, WindowsApps exclusion, and an absolute path in the test.
2. `harness-recursion` baseline denied `file.hash` with `auth.denied`: the probe
   policy lacked `allowed_workspace_roots`. Fixed.
3. Scoring rewarded raw step/evidence counts, so a noisier run could beat a
   cleaner one. Fixed: completion dominates, extra turns are penalised.
4. `LiveSubagentRunner` called `.run()` on an unhandled `Result`. Fixed.

None of these were suppressed; each was reproduced and re-tested.

## 4. Evidence

```
cargo test --workspace -j 2 → TOTAL=186 passed, 0 failed
cargo clippy --workspace --all-targets -j 1 -- -D warnings → exit 0
cargo build --release -j 2 → exit 0
cargo test -p omega-mcp real_stdio → 1 passed (env isolation + real IPC)

omega harness-recursion (live NVIDIA, corrected scoring):
  baseline: state=Completed steps=3 evidence=7 score=110
  candidate: state=PartiallyCompleted steps=6 evidence=12 score=10
  compose: applied=0, rejected=no_measured_improvement
  → non-improving patch correctly rejected; harness file unchanged

omega subagents-run (live NVIDIA, 2 parallel tasks, max_concurrent=2):
  explorer: success=true, reported exact file content and hash
  reviewer: success=false, state=PartiallyCompleted
  → honest mixed results; both results bound to exact task ids
```

Docker Desktop was unavailable during the main run but was restored afterwards.
The full gate was re-run with the daemon up:
`docker version → 29.10.1`, `scripts/verify.ps1 → ALL GATES PASSED (exit 0)`.
A transient incremental-cache paging warning appeared once; it was not a code
failure and the gate remained green.

## 5. Remaining gaps

- OS-enforced sandbox (Codex lead) â€” still in-process supervisor only.
- Network egress proxy with domain rules/DNS-rebinding checks (Codex lead).
- Provider runtime breadth and plugin marketplace (OpenCode lead).
- Graph UI surfaces (user owns the UI).
- Multi-patch composition and `k` recursion budgets in `omega-recursion`.

