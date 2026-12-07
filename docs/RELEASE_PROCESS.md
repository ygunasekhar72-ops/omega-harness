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

Regenerate the SBOM and manifest **after** the release build:

```
powershell -ExecutionPolicy Bypass -File .\scripts\release.ps1
```

That runs the gate, builds release, writes `dist/sbom.cdx.json`, then delegates
to `release_manifest.ps1`. To regenerate the pieces individually:

```
python scripts\generate_sbom.py --output dist\sbom.cdx.json
powershell -ExecutionPolicy Bypass -File .\scripts\release_manifest.ps1
```

The SBOM is CycloneDX 1.5 built from `cargo metadata`: 286 components with
PURLs, licenses and a dependency graph. It honours `SOURCE_DATE_EPOCH`, so the
same input produces the same bytes. `release.ps1` sets that variable from the
commit timestamp.

`dist/manifest.json` records current `.exe` names, byte sizes and SHA-256
digests, plus the SBOM, plus `source_commit`, which is the real
`git rev-parse HEAD` when the workspace is a Git repository and
`not-a-git-repository` when it is not. No commit id is ever fabricated. The
single maintainer signature over the manifest therefore covers the SBOM too.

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

- No published fingerprint and no SLSA-style build provenance. The SBOM is
  signed and reproducible; the build itself is not attested.
- No ARM64 Linux artifacts. CI now *verifies* ARM64 Linux on a native
  `ubuntu-24.04-arm` runner (`linux-arm64` job, 193 tests, green in run
  `47821311457`), but the tag build still uploads nothing, so no ARM64 binary is
  distributed. The gap has moved from "unverified platform" to "no published
  artifact".
- No OS-enforced supervisor isolation; security completeness is not claimed.
- 6 catalogue handlers are stubs and are named by `omega tool-audit
  --list-remaining`; 113 more require external integrations.
- No multi-patch/`k` recursion budgets; no tested failed-startup recovery.

These limitations are disclosed rather than hidden, per the evidence-based
completion requirement.

## 5a. Continuous integration

`.github/workflows/gates.yml` runs the same gates on Windows, Linux and macOS.
See `docs/CI.md`. It runs on every push to `main`, every pull request and every
`omega-*` tag; the first two runs (`47738259526` on `main`, `47738259937` on the
release tag) both succeeded on all three hosts. The Windows job calls
`scripts/verify.ps1` verbatim rather than reimplementing it, so CI cannot drift
from the laptop.

## 6. Supply-chain gate

```
powershell -ExecutionPolicy Bypass -File .\scripts\supply_chain.ps1
```

Checks the lockfile, license notices, then `cargo audit` and `cargo deny`. Both
tools are resolved at `%USERPROFILE%\.cargo\bin` as well as `PATH`, because a
shell that never ran the Rust env script cannot see them and the gate used to
report them as "not installed" while they were present. A genuine absence is
still reported as `SKIP ... (not a pass)` rather than a pass.

