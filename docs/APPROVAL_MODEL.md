# Approval model

Status: implemented. This document describes what the code actually enforces.

## Trust boundary

The agent is an untrusted request origin. It cannot approve, sign, activate or
release its own changes. Approval is decided from a user-authored policy plus
an explicit user decision; model output never grants a permission.

## Permission scopes

`omega_policy::PermissionScope` covers workspace read/write, external filesystem
access, subprocess execution, network access, browser interaction, package
installation, credential-mediated provider calls, Git remote operations,
capability installation, candidate validation and release activation.

`Policy::decide` denies by default. It checks origin, scope, tool grant and
workspace-root containment before issuing a permit.

## Approval records

An approval is bound to:

- an operation identifier;
- a request digest computed from the exact canonical request;
- the permission scope;
- the policy version;
- the request origin;
- an optional expiry.

`ToolPermit::matches` compares digest, operation and scope. A modified request
produces a different digest and is rejected. One-shot approvals cannot be
replayed (`approval.replay`).

## CLI surface

`omega policy-decide --tool <id> --decision allow|deny [--policy <file>]`

- Without `--policy`, an inline single-tool grant is used and reported as
  `policy_source=inline`; it is not presented as a user-authored policy.
- The tool id is resolved against the validated catalogue (`file.write` maps to
  `write_file`) and the catalogue-declared scope is used.
- Output includes `policy_allowed`, `policy_reason`, `authorized` and the
  resolved scope, so a user denial is distinguishable from a policy denial.

## Known limitations

- The supervisor is an API boundary, not an OS-level isolated process. A
  process with local filesystem and process authority can bypass it.
- Expiry enforcement depends on callers supplying time-bound approvals; the
  CLI decision helper does not yet persist expiry to a durable ledger.
