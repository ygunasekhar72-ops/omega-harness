# Release process

Status: **developer preview packaging** on Windows x86_64. Not a production
release process. Signing, provenance and multi-platform artifacts are absent.

## 1. Quality gate

Run:

```
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

Gates: `fmt --check`, `cargo check`, `cargo test --workspace`,
`cargo clippy -D warnings`, `cargo build --release`, and `scripts/supply_chain.ps1`
(Cargo.lock, licenses, `cargo audit`, `cargo deny`). Any failed gate aborts.

Latest evidence: 186 tests passed, Docker 29.10.1, verify exit 0.

## 2. Artifacts and manifest

Regenerate the manifest **after** the release build:

```
powershell -ExecutionPolicy Bypass -File .\scripts\release_manifest.ps1
```

`dist/manifest.json` records current `.exe` names, byte sizes and SHA-256
digests, plus `source_commit`, which is the real `git rev-parse HEAD` when the
workspace is a Git repository and `not-a-git-repository` when it is not. No
commit id is ever fabricated.

Verify integrity:

```
powershell -ExecutionPolicy Bypass -File .\scripts\release_check.ps1
```

This fails on stale hashes, missing artifacts or size mismatches.

## 3. Manifest signature

Preferred path — maintainer key:

```
powershell -ExecutionPolicy Bypass -File .\scripts\maintainer_signing.ps1 -Action Init
powershell -ExecutionPolicy Bypass -File .\scripts\maintainer_signing.ps1 -Action Sign
powershell -ExecutionPolicy Bypass -File .\scripts\maintainer_signing.ps1 -Action Verify
```

`Init` creates an RSA-4096 key and stores the private half as a DPAPI blob at
`%LOCALAPPDATA%\OMEGA\signing\maintainer-key.dpapi`, ACL-restricted to the
maintainer's account. The public half is committed at
`docs/maintainer-public-key.pem`. Signatures are SHA-256/PSS over
`dist/manifest.json` and verify with plain `openssl dgst`.

`Sign` refuses unless `manifest.source_commit` matches `git HEAD`, so a
signature covers both the artifact bytes and the exact source commit.

Publish `-Action Fingerprint` out-of-band. A public key that only lives in the
repository proves nothing to someone who cannot confirm the repository was not
rewritten.

Fallback — development key (pipeline testing only):

`scripts/dev_signing.ps1 -Action Generate` creates an RSA keypair using local
.NET crypto, with the private key at `%TEMP%\omega-dev-release-key.xml` and the
public key committed at `docs/release-verify-key.xml`. This key has **no
maintainer identity**. `release_check.ps1` uses it only when no maintainer
public key is present, and reports `SIGNING_LEVEL=development` in that case.

`release_check.ps1` prints `SIGNING_LEVEL=maintainer` for the real path. See
`docs/adr/ADR-0009-maintainer-signing.md`.

## 4. Recovery

`docs/UPDATE_AND_RECOVERY.md` describes digest verification and rollback rules.
Rollback refuses known-vulnerable versions. Failed-startup, incompatible-plugin
and partial-install recovery are not implemented.

## 5. Known limitations before a grand release

- No published fingerprint, SBOM or SLSA provenance. The key exists and signs;
  what is missing is out-of-band publication of its fingerprint.
- No Linux/macOS/Android artifacts or installers.
- No OS-enforced supervisor isolation; security completeness is not claimed.
- Some catalogue tools are synthetic; `omega tool-audit` reports them.
- No multi-patch/`k` recursion budgets; no tested failed-startup recovery.

These limitations are disclosed rather than hidden, per the evidence-based
completion requirement.

