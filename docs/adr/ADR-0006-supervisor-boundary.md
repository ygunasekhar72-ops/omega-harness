# ADR-0006 — Supervisor boundary

Status: accepted for Developer Preview; not sufficient for grand release.

## Context

The directive requires a protected supervisor owning authorization, approvals,
policy, credential references, isolation configuration, resource ceilings,
audit integrity and release verification. An in-process Rust module boundary
is explicitly not an adversarial boundary.

## Decision

Implement `omega-supervisor` as a minimal in-process API: trusted `Supervisor`
mutates policy-versioned grants and release authorizations; `SupervisorView` is
read-only by construction. Autonomous operations can be disabled independently
of the agent. Grants are rejected when the policy version changes.

## Consequences

Positive: typed, reviewable boundary; no agent-facing mutation path; fail-closed
verification when autonomous operations are disabled.

Negative: a process with local filesystem or process authority can bypass the
boundary. This is documented in `docs/SUPERVISOR_BOUNDARY.md` and
`docs/SECURITY.md`; no sandbox claim is made.

## Required before grand release

A separate protected process or OS identity with a narrow IPC surface, plus
platform-specific isolation and tested recovery. Until then, security
completeness remains NOT CLAIMED.
