# Phase 27 report — Audit and repair of missing, weak and half-built areas

Date: 2026-12-06. Status: complete for the repaired items; remaining gaps listed explicitly.

## 1. Method

Four independent read-only audits were run in parallel over the CLI, documentation claims, security/error handling, and tool execution coverage. All findings were checked against source before changes. No failing component was disabled.

## 2. High-severity repairs

### Authorization
- **Scope bypass:** `ToolExecutor::execute` previously hardcoded `WorkspaceRead`, so a file-read permit authorized `http_request` and `environment_inspector`. It now derives scope from the catalogue's `required_permissions`, rejects permits whose scope does not satisfy them, and `permit_for` takes the catalogue. New test `declared_scope_is_required`.
- **Workspace escape:** `copy_file`/`move_file` validated only the source. The destination parent is now canonicalized and containment-checked.
- **Origin bypass:** browser subprocess requests now carry the request's real origin (`Agent` for agent-invoked tools) instead of hardcoded `User`.
- **Unauthorized subprocess:** `process_snapshot` no longer silently returns an empty list on failure; it returns a typed error. Such tools are denied without an executable-bound permit.

### Secrets and untrusted input
- `environment_inspector` used a three-word denylist and leaked `DB_PASSWORD`, `AUTH`, `CREDENTIAL`. It now filters a broad marker set plus `nvapi-`/`sk-` values. Pure helper tests added (env mutation is unsafe in this edition).
- `provider-live` and `agent-live` reject endpoint URLs with user information or non-https remote hosts, preventing credential exfiltration.
- `web_fetch` rejects URL userinfo, disables redirects, and bounds the body while reading rather than after allocation.
- `connection_health_checker` no longer substitutes `127.0.0.1` on DNS failure and reporting arbitrary hosts as reachable.
- `omega-protocol` binds only to loopback addresses, compares tokens in constant time, enforces message size, and no longer discards read errors.
- Browser CDP origins are restricted to loopback and discovered WebSocket URLs must target the expected local port.
- `TrustedReleaseGate` no longer panics on a poisoned mutex; `mark_vulnerable` and `active` return typed results.

### Silent success
- Adapters now fail with `adapter.exit_nonzero` when a process exits non-zero or has no exit status.
- Missing files in metadata adapters are errors, not empty-byte successes.
- Adapter placeholders now declare `"execution":"placeholder"` / `"metadata_only"` and `"side_effects":false`.

## 3. Fabricated CLI results repaired

- `policy-decide` now loads a real policy (explicit `--policy` or an honestly-labelled `inline` grant), validates allow/deny, resolves `file.write`→`write_file`, uses the correct catalogue scope and reports `policy_reason`, `policy_allowed` and `authorized` from the real decision.
- `evaluate --scenario <unknown>` now fails with `evaluation.scenario_unknown` instead of reporting a green empty run.
- `status` accepts `--config` and reports `config source: defaults|file` instead of silently using defaults.
- `memory-add` stores the real scope key and an inferred category, not a literal `"scope"` and always `VerifiedRepositoryFact`.
- `tui-render` accepts a real JSON `--state` file; no hardcoded `task_state="ready"`.
- `tool-audit` now reports `typed_outcomes`, `synthetic_outcomes`, `substantive_outcomes`, `external_dependency`, `unauthorized` and a correctly computed `remaining_external`. The literal `total=468` and the subtractive `saturating_sub` calculation are gone.

## 4. Half-built self-improvement completed

- `ProposalStore` and `ReleaseStore` now serialize/load/save atomically, so governance survives CLI invocations.
- New trusted lifecycle commands: `proposal-create`, `proposal-inspect`, `proposal-transition`, `release-verify`, `release-validate`, `release-approve`, `release-activate`, `release-rollback`, `release-inspect`.
- Agent-facing APIs remain read-only; approval/validation/activation stay on trusted APIs.

## 5. Evidence

```
tool-audit → total=468 typed_outcomes=319 synthetic_outcomes=10
             substantive_outcomes=309 async_wired=64 adapter_wired=53
             remaining_external=0 external_dependency=113 unauthorized=36
             invalid_arguments=0
policy-decide --tool file.write --decision allow
             → authorized=true scope=workspace_write tool=write_file policy_source=inline
policy-decide --tool file.write --decision maybe → exit 1, policy.decision_invalid
evaluate --scenario nope → exit 1, evaluation.scenario_unknown
status → config source: defaults
proposal-create → proposal=<id> state=draft; proposal-inspect in a NEW process → state=draft
proposal-transition --state submitted → state=submitted persisted=true
release-verify → state=candidate digest_verified=true persisted=true
release-validate → lifecycle=validated; release-approve → approved; release-activate → active
release-rollback → release.no_previous_version (correct: first release has no recovery target)

cargo fmt --all --check → exit 0
cargo clippy --workspace --all-targets -- -D warnings → exit 0
cargo test --workspace → 163 passed, 0 failed
cargo build --release → Finished
```

Docker Desktop stopped during the run, failing the real Docker health-check test. It was restarted and the full suite passed again; no test was disabled.

## 6. Remaining gaps (honest)

Not repaired in this phase, and not claimed:

- Most of the 468 catalogue ids still have synthetic or placeholder handlers (10 explicit markers detected; more are approximations such as consecutive-symbol "dependency graphs"). The audit now reports them instead of hiding them.
- Responses API and Gemini adapters; OS credential store.
- Agent modes, hierarchical plans/replanning, staged progressive disclosure A–E.
- Incremental repository indexing and supply-chain advisory checks.
- Adversarial supervisor process and OS-level isolation; platform builds beyond Windows x86_64; signed releases.
- UI integration awaits the user's UI files.
