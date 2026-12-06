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
digests. `source_commit` is `not-a-git-repository` because this workspace is
not a Git repository; no commit id is fabricated.

Verify integrity:

```
powershell -ExecutionPolicy Bypass -File .\scripts\release_check.ps1
```

This fails on stale hashes, missing artifacts or size mismatches.

## 3. Development signature (test only)

`scripts/dev_signing.ps1 -Action Generate` creates an RSA keypair using local
.NET crypto. The private key is written only to `%TEMP%\omega-dev-release-key.xml`
with a user-only ACL; the public key is committed at
`docs/release-verify-key.xml`.

`-Action Sign` signs the manifest; `-Action Verify` verifies it. This key has
**no maintainer identity** and is not a release authority. It exists to test the
verification pipeline. Production signing requires the maintainer's own key and
a published trust root.

## 4. Recovery

`docs/UPDATE_AND_RECOVERY.md` describes digest verification and rollback rules.
Rollback refuses known-vulnerable versions. Failed-startup, incompatible-plugin
and partial-install recovery are not implemented.

## 5. Known limitations before a grand release

- No maintainer signing key, signed manifest, SBOM or SLSA provenance.
- No Git repository or tagged release commit.
- No Linux/macOS/Android artifacts or installers.
- No OS-enforced supervisor isolation; security completeness is not claimed.
- Some catalogue tools are synthetic; `omega tool-audit` reports them.
- No multi-patch/`k` recursion budgets; no tested failed-startup recovery.
- Graphical UI integration awaits the user's UI files.

These limitations are disclosed rather than hidden, per the evidence-based
completion requirement.

