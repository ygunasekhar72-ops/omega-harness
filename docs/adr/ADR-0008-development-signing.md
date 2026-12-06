# ADR-0008 — Development verification signing

Status: accepted for pipeline testing only.

## Context

Release artifacts need integrity verification. No maintainer signing key or
identity has been supplied, and the workspace is not a Git repository.

## Decision

`scripts/dev_signing.ps1` generates an RSA keypair with local .NET crypto.
The private key never enters the repository and is ACL-restricted to the
current user in `%TEMP%`. The public key is committed at
`docs/release-verify-key.xml`. The manifest is regenerated from current
binaries by `scripts/release_manifest.ps1` and checked by
`scripts/release_check.ps1`.

## Consequences

The signature pipeline can be tested end to end. The key has **no maintainer
identity** and provides no trust to third parties; it is explicitly labelled
development-only in scripts, docs and release notes.

## Required before grand release

Replace with a maintainer-controlled signing key, published trust root, SBOM
and provenance attestation bound to a tagged git commit.
