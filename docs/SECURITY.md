# Security policy

Status: honest description of the current trust model. Do not read this as a
claim of complete security.

## Reporting

Report security issues privately to the maintainer before public disclosure.
Include reproduction steps, affected version and evidence. Do not paste real
credentials into reports.

## Current trust model

- Authorization is centralized in `omega-policy`. Permits bind operation,
  request digest, scope and policy version. Deny is the default.
- `omega-supervisor` is an **in-process API boundary**, not an OS-level isolated
  process. A process with local filesystem or process authority can bypass it.
- The agent cannot approve, sign or activate its own changes. Trusted APIs are
  separate from agent-facing views.
- Credentials are environment-only for live checks; a local ACL-protected file
  store exists but is not an OS credential manager.
- The local protocol binds only to loopback addresses and uses constant-time
  token comparison.
- Browser CDP is restricted to loopback origins and expected ports.

## Not guaranteed

- No complete OS sandbox is enforced. Supported isolation requirements fail
  closed at the API layer, but not against a hostile local process.
- No supply-chain advisory result proves absence of vulnerabilities.
- Many catalogue handlers are synthetic; `omega tool-audit` reports them.

## Supported versions

`0.1.0` developer preview only. No production support commitment.

## Release verification

`scripts/release_check.ps1` verifies artifact hashes and then the manifest
signature.

`scripts/maintainer_signing.ps1` is the real signing path:

- RSA-4096, SHA-256, PSS padding. Standard PEM, so any independent tool can
  verify it without the OMEGA codebase.
- The private key is stored as a DPAPI blob bound to the maintainer's Windows
  account at `%LOCALAPPDATA%\OMEGA\signing\maintainer-key.dpapi`, with an ACL
  granting access to that account only. It is never written into the repository.
- The public half is committed at `docs/maintainer-public-key.pem` and is the
  trust root third parties should use.
- Signing refuses unless the manifest's `source_commit` equals `git HEAD`, so a
  signature binds an artifact to an exact source commit.

Publish the output of `scripts/maintainer_signing.ps1 -Action Fingerprint`
over a channel you control. That fingerprint is what lets someone distinguish a
genuine release from a fabricated one.

The development key (`scripts/dev_signing.ps1`, `docs/release-verify-key.xml`)
still exists for pipeline testing. `release_check.ps1` uses it only when no
maintainer public key is present, and reports `SIGNING_LEVEL=development` so the
weaker signature cannot be mistaken for a release signature.

What a signature does not prove: that the build host was uncompromised, that the
source was audited, or that the maintainer intended to release. It proves the
manifest bytes came from the holder of that key for that commit.
