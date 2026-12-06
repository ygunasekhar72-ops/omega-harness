# Context engineering (Phase 06)

Status: implemented and verified on Windows x86_64. Context is treated as a finite, prioritized budget.

## 1. Prioritized assembly

`ContextFragment` values carry a `SourcePriority`: System, UserRequest, Requirements, TaskState, RepoFacts, Code, ToolOutput, Documentation, Memory. `ContextAssembler` sorts by priority then label, keeps trusted System and UserRequest messages unconditionally, and admits lower-priority fragments only while the estimated budget allows. Dropped labels are reported explicitly.

Estimation is characters/4 and is **not** provider-reported usage. The provider gateway reports actual usage separately.

## 2. Trust labelling

Repository files, tool output, documentation and memory are marked `untrusted`. Their text is wrapped as `[untrusted:<label>]` so downstream consumers can distinguish data from trusted instructions. No retrieved source can redefine policy or grant permissions.

## 3. Compaction

`CompactionRecord` is a typed structure preserving requirements, task state, decisions, defects, file/symbol references, outstanding approvals, verification evidence and source references. `to_context_text` renders a bounded summary; original source files remain retrievable through `source_refs`. Model-generated summaries never replace authoritative files.

## 4. Memory

`omega-memory` stores records with scope (session, project, user-global, temporary), category, content, provenance, verification class (`Verified` vs `Inferred`), bounded confidence, retention policy and source references. Project-scoped queries require a matching `ProjectId`; a mismatch is denied. `Verified` is never produced by repeating an inference. Credentials must never be stored as memories.

SQLite schema version 3 adds `memory_records`; the CLI `memory-add`/`memory-query` commands persist and retrieve records.

## 5. Verification evidence

- 4 `omega-context` tests: trusted-first budget enforcement, untrusted labelling, zero-budget rejection, compaction field preservation and round-trip.
- 4 project-scoped memory tests: isolation, project-id requirement, export/import, inferred/verified separation.
- 1 storage test: memory persistence and deletion.
- CLI `context-assemble` printed `System: trusted rules` then a labelled untrusted fragment; `memory-add` + `memory-query` round-tripped a record through SQLite schema 3.
- All workspace gates passed after the phase.

## 6. Limits

No semantic retrieval, token counting from a provider tokenizer, automatic compaction triggering, or subagent result budgeting yet. Deterministic retrieval and explicit budgets are the measured baseline.
