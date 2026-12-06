# ADR-0007 — Network egress policy

Status: accepted.

## Context

Codex documents an allowlist-first network proxy with DNS-rebinding checks.
OMEGA's network tools previously only checked URL scheme and userinfo, allowing
a public-looking hostname to resolve to a private address.

## Decision

`omega-toolkit::network::EgressPolicy` applies allow/deny host rules (`deny`
wins), resolves hostnames before connection, and rejects hostnames that resolve
to private or loopback addresses unless the user explicitly opts in. An
explicit loopback IP literal remains allowed so local development servers can
be tested. Rules are configurable through `OMEGA_NETWORK_ALLOW`,
`OMEGA_NETWORK_DENY` and `OMEGA_NETWORK_ALLOW_PRIVATE`.

## Consequences

Local-first preview workflows keep working; DNS-rebinding style destinations
are rejected. The policy is enforced for `web_fetch`, `http_request` and other
handlers routed through `network.rs`. It is a user-space check, not a kernel
egress control; the grand release still needs a real network proxy.
