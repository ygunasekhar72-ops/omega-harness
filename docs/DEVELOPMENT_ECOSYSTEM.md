# Development ecosystem (Phase 07)

Status: implemented and verified on Windows x86_64. All commands run through the shared authorized execution controller.

## 1. Build manager

`detect_build_system` recognizes Cargo, npm and Gradle manifests. `BuildManager::plan` produces a structured `CommandPlan` (exact executable path, argument vector, working directory) for the detected system. `run` requires an `ExecutionPermit` from `omega-policy`, executes with a 300-second timeout and 1 MiB output budget, reports the exact exit status, and parses up to 200 diagnostics with 500-character line bounds. A non-successful exit returns `dev.build_failed`.

## 2. Test manager

`TestManager` uses the same controller with `Origin::Test`. It parses `test result: ok. N passed; M failed; K ignored` summaries and retains bounded output. `success()` requires both a successful exit and zero parsed failures; otherwise the CLI returns `dev.test_failed`.

## 3. Artifacts

`ArtifactManager::record` hashes file bytes with SHA-256 and stores id, path, kind, digest, byte count and creation time. The ledger can be queried by kind and exported as JSON. Digests are computed from the same bytes that were read, so the record is bound to the observed artifact.

## 4. Development servers

`DevServerManager` tracks authorized server processes by `ExecutionId`, stops them by cancelling the process group, and provides a bounded TCP `health_check`. Ports are never exposed externally by this module.

## 5. Editor integration

`EditorService` reads bounded UTF-8 documents, produces bounded line-level diff previews and exposes parsed build diagnostics. It does not reimplement agent behaviour and cannot authorize anything.

## 6. Verification evidence

- 8 `omega-dev` tests: build-system detection, test-count parsing, artifact digests, bounded editor diff, authorized build execution, denied build, health-check validation, identifier distinctness.
- CLI `test-run --program hostname.exe --cwd <temp> --policy <policy.json>`: `state=Succeeded exit=Some(0)`, exit 0.
- CLI `artifact-record`: `digest=7fe761… bytes=18`, exit 0.
- CLI `editor-open`: printed the exact document content, exit 0.
- All workspace gates passed (100 tests, clippy clean).

## 7. Limits

No DAP debugger sessions, real compiler-JSON diagnostic parsing, port discovery from server output, log streaming, or external editor transport yet. These are scheduled for later work.
