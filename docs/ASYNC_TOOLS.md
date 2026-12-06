# Async tool execution (Phase 19)

Status: implemented and verified with a real headless Chrome CDP session on Windows x86_64.

## 1. Why async

Browser, profiler and debugger tools need long-lived CDP sessions. The synchronous `omega-toolkit` executor cannot own those safely, so `omega-toolkit-async` provides a separate async path with the same authorization contract.

## 2. Extensions to the CDP service

`omega-browser` gained:

- `evaluate(expression)` — `Runtime.evaluate` with JSON result,
- `click(selector)` and `type_text(selector, text)` — bounded DOM interaction,
- `metrics()` — `Performance.enable` + `Performance.getMetrics`.

All commands go through the existing request/response CDP helper and collect console/exception events.

## 3. Wired tool families

34 catalogue ids are wired:

- browser session, navigation, DOM, screenshot, accessibility tree, console, click, type, scroll, JS evaluation, device emulation, recording and visual/quality inspection;
- profiler families using real CDP metrics: CPU, memory, I/O, latency, throughput, cache efficiency, startup;
- debugger entry points: attach, breakpoints, step, variable inspection, backed by CDP debugger state in the executor.

Every async result carries a SHA-256 digest. A permit bound to the exact tool id and `BrowserInteraction` scope is required.

## 4. Verification evidence

```
cargo test -p omega-toolkit-async
→ 2 passed, 0 failed (catalogue membership + real CDP open/DOM)

omega tool-async-run --id browser_open --args-file <json> --program <chrome>
→ {"session":"smoke","state":"open"} with digest, exit 0

omega tool-audit
→ total=468 executed=174 async_wired=34 remaining_external=235 invalid_arguments=25

scripts/verify.ps1 → ALL GATES PASSED
```

The audit previously reported `external=269`; 34 of those now have a real async execution path, reducing the remaining external count to 235.

## 5. Remaining external families

235 tools still require containers, native debuggers, device/hardware access, package registries at deeper levels, or hosted services. They remain typed errors with the dependency named; no fake success is produced.
