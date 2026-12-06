# Repository intelligence (Phase 06)

Status: implemented and verified on Windows x86_64. Source files are authoritative; indexes are derived data.

## 1. Bounded inventory

`RepositoryIndex::build` walks a canonical root with explicit limits on file count, per-file bytes and symbols per file. Generated and tool directories (`target`, `.git`, `node_modules`, `.venv`, `dist`, `build`, `.idea`) are skipped. Binary files and oversized files are counted as skipped, not silently parsed.

Each `FileRecord` holds a workspace-relative path, detected language, line count, byte size, SHA-256 and lightweight symbols. `inventory()` reports file count, total lines and the deterministic set of detected languages.

## 2. Lightweight symbols

Symbols are extracted by line-oriented construct markers (`fn`, `struct`, `enum`, `trait`, `impl`, `mod`, `class`, `def`, `function`, `interface`) after stripping visibility modifiers such as `pub` and `async`. This is deliberately not a definitive static analysis. Tree-sitter and LSP integration remain future work.

## 3. Stale-index detection

The index stores a SHA-256 signature over workspace-relative paths plus modification times. `is_stale()` rebuilds the signature and compares it. A stale index is reported; it is never treated as authoritative.

## 4. Deterministic retrieval

`search(query, limit)` ranks path matches at 100 and symbol matches at 50, adds both when applicable, and breaks ties by path. Results are bounded and repeatable. No embeddings or network access are used.

## 5. Verification evidence

- 3 `omega-repository` tests: inventory/search determinism, stale detection after adding a file, binary/oversized skipping.
- CLI `repo-inspect --root <omega> --query RepositoryIndex` reported 85 files, 15,361 lines, five languages, and a hit for `RepositoryIndex` at line 113 with score 50.
- All workspace gates passed after the phase.

## 6. Limits

No Tree-sitter, LSP, DAP, call graphs, import graphs, monorepo-specific logic, or million-LOC benchmarks yet. Symbol extraction is intentionally approximate and must not be presented as definitive.
