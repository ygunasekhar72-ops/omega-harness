# ADR-0003: Default-deny policy grants and lifecycle-only process groups

- Status: Accepted (Phase 02)
- Date: 2026-12-01

## Context

Phase 02 needs managed subprocess execution and terminal sessions. The directive forbids an unrestricted command path that bypasses authorization, forbids treating Job Objects or process groups as security sandboxes, and requires fail-closed behaviour when an isolation guarantee cannot be enforced.

## Decision

Introduce `omega-policy` as the sole issuer of execution permits. Policy is default-deny and grants only exact canonical executable paths from a user-authored JSON file. Subagent and plugin origins are always denied; agent origin requires an explicit user flag. Permits bind to a request digest, so any argument change invalidates them.

Use `command-group` to run children in a Windows job object or Unix process group **for termination and status only**. Document explicitly that no filesystem, network, credential, or syscall isolation is provided. No shell execution path is added.

## Consequences

- No command can run without an explicit user-authored grant and a matching permit.
- Users see and control the exact executable allow-list.
- Process trees can be terminated reliably on Windows via job objects; this is verified.
- Execution is not sandboxed. High-risk operations must wait for a real isolation mechanism or be rejected.
- Adding a provider or tool does not automatically add execution rights.

## Alternatives considered

- Allow-list by executable name only: vulnerable to PATH hijacking and ambiguous resolution. Rejected in favour of canonical paths.
- Trusting model output to select commands: rejected by the directive.
- Claiming Job Objects as a sandbox: contradicted by Microsoft documentation (security limits are per-process; breakaway limits exist). Rejected.
- Skipping process groups: would leave child processes orphaned on cancellation. Rejected.

## Evidence

Phase 00 research R8 and R9; Phase 02 research R11. Verified by live execution, modified-request rejection, output-budget termination, and empty-policy CLI denial (exit 1, `auth.denied`).
