# Execution engine (Phase 02)

Status: implemented and verified on Windows x86_64. Not a security sandbox.

## 1. Unified control path

Every managed non-interactive subprocess uses `omega-execution::ExecutionController`. There is no second execution path. The controller performs:

1. Boundary validation of `ExecutionRequest` (empty executable, zero timeout, zero budget, control characters in arguments are rejected).
2. Authorization verification: the caller must hold an `ExecutionPermit` whose digest and operation match the exact request.
3. Workspace/working-directory resolution from the typed request.
4. Structured dispatch: `tokio::process::Command` with `args`, no shell string construction.
5. Sanitized environment: `env_clear()` followed only by explicitly named keys copied from the parent.
6. Output collection with per-stream byte budgets.
7. State tracking in an in-memory record ledger (durable persistence is deferred).
8. Cancellation and timeout handling through process-group termination.
9. Result reporting with exact exit status, process group id, byte counts, truncation flags, and elapsed time.

## 2. Authorization contract

`omega-policy` is the only issuer of `ExecutionPermit`. Its fields are private; there is no public constructor. Policy is default-deny:

- Only `SubprocessExecution` is configured in Phase 02. All other scopes are denied with `scope.not_configured`.
- Only exact canonical executable paths listed in the user-authored policy file are granted.
- `Subagent` and `Plugin` origins are always denied.
- `Agent` origin is denied unless the user explicitly sets `allow_agent_requests: true`.
- Requests whose executable cannot be canonicalized are denied (fail closed).
- A permit binds to the digest of origin, scope, executable, and arguments. Any modification invalidates it.

Policy file (JSON):

```json
{
  "version": 1,
  "allowed_executables": ["C:\\Windows\\System32\\hostname.exe"],
  "allow_agent_requests": false
}
```

## 3. Lifecycle states

`Authorized -> Dispatching -> Running -> Succeeded | Failed | Cancelled | TimedOut | ResourceLimitExceeded`, plus `Rejected` for validation failures. States are enum variants with no boolean flags.

## 4. Output budgets

stdout and stderr are read concurrently by separate bounded tasks. Once the configured byte count is reached, a truncation flag is set and the process group is killed; the result state becomes `ResourceLimitExceeded`. Truncation is reported explicitly — output is never silently cut in a way that implies completeness. Durable artifact references are a later phase.

## 5. Cancellation and process-tree termination

`command-group`'s `AsyncCommandGroup::group_spawn` creates a Windows job object or a Unix process group. `ExecutionHandle::cancel()` signals the group and calls `start_kill()`. Timeouts use the same path.

**This is lifecycle control only.** Windows Job Objects and Unix process groups do not isolate filesystem, network, credentials, or syscalls. No claim of sandboxing is made. Arbitrary command execution remains impossible without an explicit user-authored grant. If a future operation requires a real isolation guarantee that the platform cannot enforce, it must be rejected, not downgraded.

## 6. Known limitations

- Execution records are in-memory only; no durable execution ledger yet.
- `AsyncGroupChild::wait` cancellation caveats documented by `command-group` apply; this controller uses short `try_wait` polling to keep cancellation responsive.
- No OS-level memory/CPU limits are claimed; only wall-clock timeout and output byte budgets are enforced.
- No shell execution mode is supported. Granting a shell executable is a user policy decision, not a harness capability.

## 7. Verification evidence

Phase 02 report: live authorized process, modified-request rejection, output-budget termination, untrusted-origin denial, fail-closed CLI execution with an empty policy, and all quality gates.
