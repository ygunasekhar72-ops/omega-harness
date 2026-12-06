# Capability system (Phase 05)

Status: implemented and verified on Windows x86_64. Discovery is deterministic; no embeddings are used.

## 1. Unified registry

`omega-capabilities::CapabilityRegistry` stores `CapabilityDescriptor` records covering tools, skills, plugins, workflows, adapters, resources and subagent profiles. Each descriptor carries a stable id, name, description, version, category, origin, input/output schemas, compatibility constraints, dependencies, required permissions, resource requirements, trust status, validation status, lifecycle status, documentation references, integrity metadata, discovery keywords and a bounded success count.

Discovery is separated from permission to execute: `discover` returns only `CapabilityMetadata` (Stage B), while `resolve` loads the full descriptor/schema (Stage C) and checks that the capability is active and not quarantined.

## 2. Deterministic discovery

Scoring is explicit and reproducible: exact id 1000, exact name 200, name substring 100, 50 per matching keyword, 20 for a category filter, plus at most 10 points of recorded success evidence. Ties break by id. Results respect the caller's available permissions, lifecycle state and quarantine status. No model inference, embeddings or network access are involved.

A structured `CapabilityGap` is returned when nothing matches. It classifies `MissingCapability` versus `PermissionDenial` using the caller's granted permissions, and records the search size as evidence. A denial is never treated as a missing capability to be repaired by weakening security.

## 3. Lifecycle and dependencies

`deactivate`, `revoke`, `quarantine` and `deprecate` are explicit registry operations. `dependency_order` resolves dependencies and rejects cycles with `capability.dependency_cycle`. Disabled or incompatible capabilities are excluded from discovery and cannot be resolved.

## 4. Skills

`omega-skills` implements the Agent Skills convention: a directory containing `SKILL.md` with YAML frontmatter. Required `name` (1-64 lowercase alphanumeric/hyphens, no leading/trailing or consecutive hyphens, must match the directory) and `description` (1-1024) are validated. Optional `license`, `compatibility`, `metadata.version` and experimental `allowed-tools` are parsed. Bodies are capped at 500 lines; supporting files in `scripts/`, `references/` and `assets/` are indexed one level deep.

`SkillRegistry::discover` loads metadata only; `load` returns the full body and resource paths on demand. Skills declare procedures, never privileges: any tool a skill mentions still needs a policy permit.

## 5. Write tool with optimistic concurrency

`file.write` requires `WorkspaceWrite` scope, an exact `ToolPermit`, a `content` string and an `expected_hash` of the current file (SHA-256). A stale hash returns `tool.conflict` and performs no write. The write uses a temporary file plus atomic rename; on rename failure the original is preserved. Conflict and write outcomes are recorded as evidence.

## 6. Verification evidence

- 4 `omega-capabilities` tests: deterministic ranking, lifecycle filtering, dependency ordering/cycle rejection, gap classification.
- 3 `omega-skills` tests: valid SKILL.md parse with resources, invalid name/oversized body rejection, typed missing-skill error.
- 1 `omega-agent` test: write with correct base hash succeeds; stale hash conflicts and leaves the file unchanged.
- CLI `capabilities-discover --text file` returned a scored metadata hit (score 153).
- CLI `skills-list` discovered one skill and printed metadata only.
- CLI `agent-demo` with `file.write` completed with `steps=1`, `evidence=4`, `checkpoints=1`; `notes.txt` changed from `original content` to `updated by omega`.
- All workspace gates passed (80 tests, clippy clean).

## 7. Scope boundaries

No plugin runtime, MCP server, semantic retrieval, or workflow composition language exists yet. Those are later phases. The registry already has descriptor kinds for them so adding implementations does not require a new abstraction.
