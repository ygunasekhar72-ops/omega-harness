# Container and service adapters (Phase 20)

Status: implemented and verified on Windows x86_64. The Docker CLI executes through the authorized execution controller; after the user started the daemon, `container_health_check` returned `exit_code=0` with server version `29.9.3`.

## 1. Adapter executor

`omega-adapters::AdapterExecutor` executes 22 catalogue ids through:

- real Docker CLI commands via `omega-execution` (`version`, `inspect`, `logs`, `exec`, `create`, `build`);
- local state tracking for service/deployment tools;
- bounded file metadata inspection for document/image tools.

Each result carries a SHA-256 digest. Permits use the new `AdapterInvocation` scope.

## 2. Verification evidence

Git read-only tools were added to the adapter layer: `git_status`, `git_diff`, `git_log`, `git_blame`, `git_branch`, `git_tag`, `git_worktree`, `repository_map`, `repository_compare`, `git_conflict_resolver`, `repository_archaeology`, `regression_origin_detector` and `repository_health_audit`. They execute real Git commands through the authorized controller. A live `git_status` run in a non-repository directory correctly returned `exit_code=128` with Git's error text.

The synchronous toolkit also gained deterministic local handlers for formal reasoning, test generation, mutation/differential/concurrency testing, static security scanning, tool probing, evidence freshness, document outlines and asset metadata.

```
cargo test -p omega-adapters → 2 passed, 0 failed
omega tool-adapter-run --id container_health_check --docker <docker.exe>
→ exit_code=0, state=Succeeded, stdout="29.9.3" (daemon now running; test asserts exit 0 and non-empty output)

omega tool-audit
→ total=468 executed=225 async_wired=34 adapter_wired=35 remaining_external=174 invalid_arguments=0
```

The `invalid_arguments` count was reduced from 25 to zero by adding complete benign fixtures (targets, confirmations, URLs, queries, manifest, matrix) and restoring fixture files before each mutating tool.

## 3. What remains

213 tools still require unavailable external systems: a running Docker daemon, native DAP adapters (no `gdb`/`lldb`/`adb` on this host), device access, hosted search/package APIs with credentials, and deeper document/audio/video processing. They remain typed errors naming the dependency.

## 4. Safety

A second audit defect was found and fixed: mutating tools could delete the shared fixture before later readers ran. The audit now restores fixtures per iteration and uses an isolated temporary workspace. The real project `README.md` remains present after repeated audits.
