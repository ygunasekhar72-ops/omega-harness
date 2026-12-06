# Phase 05 report — Capability infrastructure

Date: 2026-12-02. Status: **complete; all gates passed on Windows x86_64.**

## 1. Phase objective

Implement the unified capability registry, deterministic discovery with structured gaps, SKILL.md-compatible progressive skill loading, and a write tool with optimistic concurrency, all behind the existing authorization gateway.

## 2. Research performed

Phase 00 research R7 (Agent Skills specification) was reused and its constraints enforced in code. No new external dependency was selected.

## 3. Architectural decisions

- `omega-capabilities` (Tier 3) stores full descriptors but returns only metadata from discovery.
- Ranking is a deterministic pure function; no embeddings, model calls, or network access.
- Capability denial is classified separately from a genuine gap.
- `omega-skills` parses a documented YAML subset without a YAML dependency and validates name/description/body limits from R7.
- `file.write` uses SHA-256 base-version checks and atomic rename; conflict is a typed error.

## 4. Implemented components

- `omega-capabilities`: `CapabilityDescriptor`, `CapabilityMetadata`, `CapabilityRegistry`, `DiscoveryQuery`, `CapabilityGap`, dependency ordering, lifecycle operations.
- `omega-skills`: `SkillMetadata`, `SkillPackage`, `parse_skill`, `SkillRegistry`.
- `omega-agent::tools`: `file.write` with optimistic concurrency; scope-aware permits; four registered tools.
- CLI: `capabilities-discover`, `skills-list`; diagnostic context for serialization errors.

## 5. Files created

`crates/omega-capabilities/{Cargo.toml,src/lib.rs}`, `crates/omega-skills/{Cargo.toml,src/lib.rs}`, `docs/CAPABILITY_SYSTEM.md`, this report.

## 6. Files modified

Workspace `Cargo.toml`; `omega-agent` manifest, `tools.rs`, `lib.rs`; `omega-cli` manifest and `main.rs`; `docs/ACCEPTANCE_MATRIX.md`, `README.md`, `CHANGELOG.md`, `docs/ARCHITECTURE.md`, `docs/DEPENDENCY_DECISIONS.md`, `docs/THREAT_MODEL.md`, `docs/PLATFORM_SUPPORT.md`.

## 7. Dependency changes

No new external dependency. `omega-agent` added `sha2` for base-version hashes. Two new internal crates were registered.

## 8. Security considerations

- Discovery never grants execution rights; full schema resolution checks lifecycle and quarantine.
- Tool descriptions and skill instructions remain untrusted data; skills cannot bypass policy.
- `file.write` requires WorkspaceWrite and a permit bound to the exact absolute path.
- Stale base version produces a conflict without modifying the file.
- Serialization diagnostics expose only line/column, never secret values.

## 9. Exact build commands

```
cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

`scripts/verify.ps1` exited 0 with `ALL GATES PASSED`.

## 10. Exact test commands

```
cargo test --workspace
```

Exit 0: 80 tests passed, 0 failed. CLI smoke:

```
omega capabilities-discover --registry <caps.json> --text file
omega skills-list --root <skills-dir>
omega agent-demo --workspace <dir> --policy <write-policy.json> --fixture <write-model.json> --task "update notes.txt" --db <state.db>
```

Results: discovery returned one metadata hit with score 153; skill discovery printed metadata for `code-review` and `discovered=1`; write demo completed with `state=completed`, `steps=1`, `evidence=4`, `checkpoints=1`, and the file content changed as expected.

## 11. Test results

All 80 tests passed. Four capability tests, three skill tests, ten agent tests (including the new write/conflict test), and the remaining phase 00-04 suites.

## 12. Performance observations

No benchmarks were run. Discovery is in-memory and deterministic; no latency claim is made.

## 13. Actual failures encountered

1. Clippy rejected `iter().any(...)` where `contains(&value)` was appropriate in gap classification.
2. The first capability CLI fixture was a single JSON object instead of an array, producing `serialization.invalid`.
3. PowerShell unrolled a single-element array, so the corrected fixture still serialized as an object.
4. The generic serialization error did not show line/column, making fixture debugging slow.

## 14. Root causes

1: lint preference. 2-3: test-fixture shape mistakes. 4: diagnostics omitted the error's safe context.

## 15. Fixes

1. Used `contains`. 2-3: used `ConvertTo-Json -InputObject @(...)` to preserve the array. 4: CLI now prints line/column context for `serialization.invalid` errors (safe values only). No lint suppression was used.

## 16. Remaining defects

No plugin runtime, MCP integration, workflow language, semantic retrieval, or skill-to-tool composition beyond `allowed-tools` metadata. No capability packaging, quarantine persistence, or integrity verification yet.

## 17. Unverified functionality

Cross-platform skill path handling, large skill libraries, concurrent registry mutation, and real plugin/capability packages.

## 18. Blockers

None for Phase 06 on this host.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P5-01 | Unified capability registry with full descriptors | VERIFIED PASS (registry tests) |
| P5-02 | Deterministic discovery and ranking | VERIFIED PASS (determinism test + CLI score) |
| P5-03 | Structured capability gap classification | VERIFIED PASS (gap test) |
| P5-04 | Lifecycle control and dependency cycles | VERIFIED PASS (lifecycle/cycle tests) |
| P5-05 | SKILL.md compatibility and progressive loading | VERIFIED PASS (3 skill tests + CLI) |
| P5-06 | Write tool with optimistic concurrency | VERIFIED PASS (write/conflict test + CLI) |
| P5-07 | Capability discovery separated from permission | VERIFIED PASS (metadata-only hits, permit-required tools) |
| P5-08 | Plugin/MCP/workflow implementations | NOT IMPLEMENTED (descriptor kinds only) |
| P5-09 | All quality gates | VERIFIED PASS (80 tests, verify.ps1 exit 0) |

## 21. Recommended next phase

Phase 06 — Repository intelligence and memory: workspace services, bounded search, incremental indexing, persistent project/session memory with provenance, context construction from selected sources, and compaction. Keep the working vertical slice intact.
