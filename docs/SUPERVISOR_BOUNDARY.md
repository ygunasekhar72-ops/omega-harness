# Supervisor boundary

Status: in-process API boundary implemented; OS-level isolation not implemented.

## What the supervisor protects

`omega-supervisor::Supervisor` owns:

- the current policy version;
- the set of granted operations;
- explicitly authorized releases;
- the autonomous-operations switch.

Only the trusted `Supervisor` type mutates this state. `SupervisorView` is
read-only by construction: it has no `grant`, `authorize_release` or
`disable_autonomous_operations` methods.

Grants are checked against the policy version, so an approval created under an
older policy is rejected. Autonomous operations can be disabled independently
of the agent, and verification then fails closed.

## What this is not

This is **not** an adversarial boundary. A Rust module boundary does not stop a
process that already has local filesystem or process authority. The directive
explicitly requires an OS identity, access restrictions or a separate protected
process for that claim; none of those is implemented here.

## Practical consequence

- Authorization enforcement in `omega-policy`, `omega-toolkit`,
  `omega-adapters` and `omega-browser` is real for in-process callers.
- A user who runs a hostile process under the same OS account can bypass it.
- Do not describe the harness as sandboxing or as having a hardened supervisor.

## Future work

A separate supervisor process with a narrow IPC surface, OS identity
separation, and a protected credential reference store is required before the
trust model can be strengthened. That design needs a user decision on which
OS mechanisms are acceptable per platform.
