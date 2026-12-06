# Phase 31 report — Developer Preview release package

Date: 2026-12-07. Status: complete for the locally buildable release-readiness items.

## 1. Built

- `scripts/release_manifest.ps1` — regenerates `dist/manifest.json` from the
  **current** release binaries with byte sizes and SHA-256. The previous manifest
  was stale (2026-12-03, hashes from older binaries); it is replaced.
- `scripts/release_check.ps1` — fails on stale hashes, size mismatch, missing
  artifacts or invalid signature. Verified: `ARTIFACT_HASHES_OK=2`.
- `scripts/dev_signing.ps1` — local .NET RSA keypair generation, signing and
  verification. Private key is written **only** to
  `%TEMP%\omega-dev-release-key.xml` with a user-only ACL; public key is
  committed as `docs/release-verify-key.xml`. Explicitly labelled as a
  development verification key with no maintainer authority.
- `scripts/supply_chain.ps1` added as a required gate in `scripts/verify.ps1`.
- `docs/SECURITY.md`, `docs/RELEASE_NOTES.md`, rewritten `docs/RELEASE_PROCESS.md`,
  `CHANGELOG.md` and `README.md` updated with current evidence and limitations.

## 2. Evidence

```
dev_signing Generate → DEV_KEY_GENERATED, DEV_KEY_IS_NOT_A_RELEASE_AUTHORITY
release_manifest    → MANIFEST_REGENERATED ARTIFACTS=2
dev_signing Sign     → DEV_SIGNED
dev_signing Verify   → DEV_SIGNATURE_VALID (development key only)
release_check        → ARTIFACT_HASHES_OK=2, RELEASE_CHECK_PASSED
scripts/verify.ps1   → ALL GATES PASSED (now includes supply chain)
repo private-key scan (case-sensitive) → CLEAN
```

## 3. Honest classification

This is a **Developer Preview** package, not a grand public release. The
development signature proves the verification pipeline works; it does not
establish maintainer identity, provenance or trust. No git repository, signed
release authority, SBOM, installer, multi-platform artifacts or OS-enforced
supervisor exists yet.

## 4. Remaining blockers

Maintainer signing key and git tag; CI runners for Linux/macOS; SBOM/SLSA
provenance; OS-level isolation; plugin sandbox; recovery tests; UI integration;
independent security review.
