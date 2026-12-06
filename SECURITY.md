# Security policy — OMEGA

## Scope

OMEGA is local-first software. It does not require an account or a hosted backend. Remote AI inference happens only against a provider the user explicitly configures.

## Reporting a vulnerability

Please report security issues privately rather than opening a public issue. Include:

- affected version or commit,
- reproduction steps or a minimal fixture,
- expected vs. actual behaviour,
- whether a credential or user source code was involved (do not include either in the report).

Use the repository's private vulnerability reporting channel if available; otherwise contact the maintainers through the channel listed in the project metadata. Do not publish exploit details until a fix is available.

## Credential exposure

If a credential is pasted into chat, an issue tracker, or any transcript, rotate it immediately. Deferring rotation until a public launch is unsafe once the key exists outside your control.

OMEGA live provider checks read credentials only by environment-variable reference (`OMEGA_PROVIDER_KEY` by default). The `omega provider-live` command refuses to run when the variable is unset and prints only status, finish reason, token counts and latency — never the key.

## What is in scope

- Authorization bypass (agent, subagent, plugin, or MCP server exceeding granted scope).
- Credential disclosure to model context, logs, errors, or plugin output.
- Path escape from the authorized workspace.
- Release/signing authority exposure to agent-controlled code.
- Approval replay or scope substitution.
- Unsafe fallback when a platform isolation guarantee is unavailable.

## What is out of scope (currently)

- Vulnerabilities in a provider's hosted service.
- Social engineering of the user into approving an action they do not understand.
- Platform vulnerabilities below the application layer.
- Malicious code the user knowingly installs as a third-party plugin, except where OMEGA's own permission model fails to constrain it.

## Current security status

Honest status: the authorization engine, supervisor process, plugin isolation, and update integrity checks are **not yet implemented**. See [THREAT_MODEL.md](docs/THREAT_MODEL.md) and [ACCEPTANCE_MATRIX.md](docs/ACCEPTANCE_MATRIX.md). Do not rely on this build to contain untrusted code.

## Secure-development commitments

1. `unsafe_code = "forbid"` at workspace level; exceptions require an ADR and tests.
2. Dependency inventory, license check, and advisory check before each release.
3. Negative security tests run in CI for every implemented authorization boundary.
4. Fail closed when an isolation or policy guarantee cannot be enforced.
5. No secret, source code, or private conversation content in diagnostic exports by default.
