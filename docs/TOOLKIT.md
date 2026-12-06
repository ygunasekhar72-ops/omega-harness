# Unified tool execution (Phase 18)

Status: implemented and verified on Windows x86_64. All 468 catalogue ids have a typed execution path.

## 1. Execution contract

`omega-toolkit::ToolExecutor` loads the validated catalogue, requires a `ToolPermit` bound to the exact tool id, and dispatches to real handlers:

1. local filesystem/data/analysis handlers (`handlers.rs`);
2. extended build/SBOM/coverage/math handlers (`handlers_extra.rs`);
3. bounded HTTP research handlers (`network.rs`).

Every successful result carries a SHA-256 digest over the tool id and structured output. Missing handlers produce `toolkit.external_dependency_required` with the exact dependency named — never a fake success.

## 2. Safety fixes found by live execution

A first `tool-audit` implementation ran `delete_file` against the real project root and removed `README.md`. Two fixes were applied:

- `tool-audit` now uses a fresh temporary workspace by default and cleans it up.
- `delete_file` and `move_file` require explicit `confirm: true`.

A subsequent audit left `README.md` intact (verified with `Test-Path`). This is recorded as a real defect found by testing, not a hypothetical.

## 3. Measured coverage

```
omega tool-audit
→ total=468 executed=174 external=269 invalid_arguments=25
```

`invalid_arguments` means a handler was reached but the benign audit fixture did not supply required arguments (for example `content` or `target`); it is still an execution path, not a crash.

Real CLI executions:

```
tool-run --id calculator --args-file <json>
→ {"value":14.0} for "2+3*4", digest recorded

tool-run --id web_fetch --args-file <json>
→ HTTP 200 from httpbin.org with body and digest
```

## 4. Handler families

- Filesystem: read, bounded batch read, metadata, checksum, directory tree, glob, grep, diff, impact analysis, atomic write, copy, confirmed move/delete, conflict detection.
- Terminal/host: command availability, shell/compiler probing, sanitized environment, system and hardware metadata, diagnostic extraction.
- Research: bounded HTTP fetch, OpenAPI inspection, release-note/changelog heading extraction, GitHub/crates.io/Crossref search, DuckDuckGo query, URL validation.
- Analysis: safe arithmetic expression evaluator, statistics, dimensional analysis, constraint evaluation, token estimates, redundancy detection, JSON/CSV/XML inspection.
- Planning/memory/evidence: in-memory plan, memory and event stores with query/delete, claim/evidence consistency checks.
- Security: secret/instruction pattern scanning, permission-surface review, input validation.
- Build/data: manifest validation, dependency graph extraction, incremental-build input scan, artifact digest verification, SBOM-like inventory, coverage/snapshot/schema checks, matrix and graph analysis.

## 5. Remaining external dependencies

269 tools require browser CDP sessions, debuggers, profilers, containers, device/hardware access, hosted search or package services. They are honestly marked `external_dependency_required` with the dependency named. Network-backed tools execute when the URL/query is supplied, as the httpbin test demonstrates.

## 6. Tests

4 `omega-toolkit` tests passed: all 468 ids dispatch without panic, permit mismatch rejected, network URL validation, and a real local HTTP fixture for `openapi_inspector`. Full workspace gates passed.
