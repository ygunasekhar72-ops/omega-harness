# ADR-0009 — Maintainer signing key and commit binding

Status: accepted.

Supersedes the "Required before grand release" clause of ADR-0008.

## Context

ADR-0008 introduced a development verification key so the signature pipeline
could be tested. That key had no maintainer identity, so a signature meant
"some key signed this" and nothing more. The workspace had no Git repository, so
a signature could not even name the source it covered.

Both gaps are now closed: the repository exists, and the maintainer has a
locally-generated key bound to their Windows account.

## Decision

1. `scripts/maintainer_signing.ps1` generates an RSA-4096 key with OpenSSL and
   stores the private half as a DPAPI blob at
   `%LOCALAPPDATA%\OMEGA\signing\maintainer-key.dpapi`. DPAPI binds decryption
   to the maintainer's Windows account; an ACL additionally limits the file to
   that account, so other interactive accounts and sandbox groups cannot read
   even the ciphertext.
2. The public half is committed at `docs/maintainer-public-key.pem` and is the
   trust root.
3. Signatures are SHA-256 with PSS padding, written as detached binary
   signatures over `dist/manifest.json`. They are verifiable with plain
   `openssl dgst` and no OMEGA code.
4. Signing refuses unless `manifest.source_commit` equals `git HEAD`. A
   signature therefore covers both the artifact bytes and the source commit.
5. `scripts/release_check.ps1` prefers the maintainer key and reports
   `SIGNING_LEVEL`. The development key is a fallback that is always labelled
   weaker.
6. The agent may run these scripts and may verify signatures. It does not hold
   the key: the key is DPAPI-bound to the maintainer's account.

## Consequences

- Third parties can verify a release with one committed public key and standard
  tooling.
- Key compromise is limited to what the maintainer's Windows account can do.
  There is no passphrase, so losing the account loses the key; `-Action Init
  -Force` mints a new key and invalidates prior signatures.
- The private key exists unencrypted only briefly in `%TEMP%` while signing, and
  that file is removed in a `finally` block. A crash at that exact moment could
  leave it behind; the exposure window is one process invocation.
- Signing does not establish build-host integrity, source audit, or intent. It
  binds bytes to a key and a commit, no more.
- The fingerprint must be published out-of-band for the trust root to be
  meaningful. A public key inside the repository alone proves nothing to someone
  who cannot confirm the repository was not rewritten.

## Still required before a grand release

- A published fingerprint over a channel independent of the repository.
- SBOM and provenance attestation.
- Signed release tags and a documented key-rotation procedure.
- Independent security review.
