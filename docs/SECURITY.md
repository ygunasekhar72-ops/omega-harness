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

`scripts/release_check.ps1` verifies artifact hashes. Any signature made by
`scripts/dev_signing.ps1` is a **development verification key only** and is not
a maintainer release authority.
