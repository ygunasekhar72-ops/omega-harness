# Phase 06 report — Repository intelligence and memory

Date: 2026-12-02. Status: **complete; all gates passed on Windows x86_64.**

## 1. Phase objective

Implement workspace services, bounded repository indexing and search, stale-index detection, scope-isolated persistent memory, prioritized context assembly and structured compaction, without breaking the working agent slice.

## 2. Research performed

No new external dependency was selected. Tree-sitter and LSP remain PENDING research items; lightweight deterministic extraction was implemented instead and is explicitly not definitive.

## 3. Architectural decisions

- `omega-repository` (Tier 3) treats source files as authoritative and the index as derived data with a signature.
- `omega-memory` (Tier 2/3) enforces project isolation at query/get/update/delete boundaries.
- `omega-context` (Tier 2) sorts fragments by trust priority and labels untrusted data.
- SQLite schema 3 adds a memory table; migrations remain additive and checksummed.
- All new subsystems are exercised through the CLI without modifying the agent loop.

## 4. Implemented components

- `omega-repository`: `IndexLimits`, `Language`, `Symbol`, `FileRecord`, `RepositoryIndex`, `Inventory`, `SearchHit`.
- `omega-memory`: scopes, categories, verification classes, `MemoryRecord`, `MemoryStore`, `MemoryQuery`.
- `omega-context`: `SourcePriority`, `ContextFragment`, `ContextAssembler`, `AssembledContext`, `CompactionRecord`, `CompactionFields`.
- Storage: migration 3 and memory save/load/delete.
- CLI: `repo-inspect`, `memory-add`, `memory-query`, `context-assemble`.

## 5. Files created

`crates/omega-repository/{Cargo.toml,src/lib.rs}`, `crates/omega-memory/{Cargo.toml,src/lib.rs}`, `crates/omega-context/{Cargo.toml,src/lib.rs}`, `docs/REPOSITORY_INTELLIGENCE.md`, `docs/CONTEXT_ENGINEERING.md`, this report.

## 6. Files modified

Workspace `Cargo.toml`; `omega-storage` (migration 3, memory APIs, test); `omega-cli` manifest and `main.rs`; `docs/ACCEPTANCE_MATRIX.md`, `README.md`, `CHANGELOG.md`, `docs/ARCHITECTURE.md`, `docs/PLATFORM_SUPPORT.md`.

## 7. Dependency changes

Three new internal crates only. No new external dependency. `uuid` is reused for opaque memory record identifiers.

## 8. Security considerations

- Repository content and memory are labelled untrusted data in assembled context.
- Cross-project memory access is denied, not filtered silently.
- Verification classification keeps inferred claims from becoming verified facts.
- Index and memory operations are bounded by explicit limits.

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

Exit 0: 92 tests passed, 0 failed. CLI smoke:

```
omega repo-inspect --root <omega> --query RepositoryIndex
omega db-init --path <db>
omega memory-add --db <db> --content "prefers deterministic tools" --scope user_global --provenance "user statement" --verification verified
omega memory-query --db <db> --scope user_global --text deterministic
omega context-assemble --fragments <fragments.json> --max-tokens 4096
```

Results: repo inventory reported 85 files, 15,361 lines and five languages; search hit `RepositoryIndex` at line 113 with score 50; database schema version 3; memory record round-tripped with verification `verified`; context output placed the trusted system message first and labelled the repository fragment `[untrusted:README.md]`.

## 11. Test results

All 92 tests passed. No failures on the final run.

## 12. Performance observations

No benchmarks were run. Indexing 85 files completed within the CLI timeout; no throughput claim is made.

## 13. Actual failures encountered

1. `Language` lacked `Ord`, so it could not be stored in a `BTreeSet`.
2. An unused `PathBuf` import in the repository library.
3. `CompactionRecord::new` and `MemoryRecord::new` each exceeded Clippy's argument limit.
4. A storage test used an immutable database for `migrate`.
5. Repository symbol extraction did not strip `pub`/`async`, so `pub fn` symbols were missed.
6. A repository limits fixture set `max_file_bytes: 10`, skipping all text files.
7. CLI smoke used `--verified` and `--max_tokens` instead of the defined `--verification` and `--max-tokens`.
8. `memory-query` was run before creating the database schema.

## 14. Root causes

1-4, 7-8: API/CLI/type details. 5-6: genuine fixture/extraction gaps discovered by tests.

## 15. Fixes

1. Derived `PartialOrd, Ord` on `Language`. 2. Moved `PathBuf` into the test module. 3. Introduced `CompactionFields` and a six-argument `MemoryRecord::new` with `with_confidence`/`with_retention` builders. 4. Made the test database mutable. 5. Stripped visibility modifiers before symbol matching. 6. Raised the fixture byte limit. 7-8. Used correct flags and ran `db-init` first. No lint suppression was used.

## 16. Remaining defects

No Tree-sitter/LSP/DAP, no call/import graphs, no automatic compaction trigger, no semantic retrieval, no monorepo logic, no large-repository benchmarks.

## 17. Unverified functionality

Linux/macOS indexing, UTF-16 or binary source detection, concurrent index updates, and provider-tokenizer-based budgeting.

## 18. Blockers

None for Phase 07 on this host.

## 19. Commit identifiers

No Git repository was initialised; no commits exist. No identifiers are fabricated.

## 20. Acceptance matrix

| ID | Requirement | Classification |
|---|---|---|
| P6-01 | Bounded repository inventory | VERIFIED PASS (3 repository tests + CLI inventory) |
| P6-02 | Stale-index detection | VERIFIED PASS (`stale_index_detects_new_files`) |
| P6-03 | Deterministic retrieval | VERIFIED PASS (determinism test + CLI hit) |
| P6-04 | Scope-isolated persistent memory | VERIFIED PASS (4 memory tests + CLI round-trip) |
| P6-05 | Verified/inferred separation | VERIFIED PASS (`inferred_records_are_not_verified`) |
| P6-06 | Prioritized context assembly | VERIFIED PASS (budget and priority tests) |
| P6-07 | Untrusted source labelling | VERIFIED PASS (`untrusted_content_is_labelled` + CLI output) |
| P6-08 | Structured compaction | VERIFIED PASS (compaction preservation test) |
| P6-09 | Tree-sitter/LSP integration | NOT IMPLEMENTED (research pending) |
| P6-10 | All quality gates | VERIFIED PASS (92 tests, verify.ps1 exit 0) |

## 21. Recommended next phase

Phase 07 — Development ecosystem: build manager, test manager, artifact tracking, and editor-facing APIs on the shared execution controller. Keep all commands behind explicit authorization and record exact exit status and evidence.
