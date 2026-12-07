# Continuous integration

`.github/workflows/gates.yml` runs the same gates as `scripts/verify.ps1` on
hosts that are not the maintainer's laptop.

## Status: written, not yet executed by a runner

The file is committed and its structure is asserted by script. It has **never
run**, because this repository has no Git remote and no GitHub Actions runner has
ever started it. A CI badge that has never gone green is not evidence of
anything, so no badge is shown.

What *was* done instead, because it is real evidence: the Linux job was run by
hand on WSL Ubuntu 26.04 x86_64 with Rust 1.100.1, the pinned toolchain. That is
not a GitHub runner, but it is the same compiler and the same five commands.
Results are in `docs/phase-reports/PHASE-39.md`.

That exercise found a genuine cross-platform defect on its first run (see
below), which is the argument for the workflow existing at all.

## What runs

| Job | Host | Gates |
|---|---|---|
| `windows` | `windows-latest` | `scripts/verify.ps1` verbatim, then asserts `cargo-audit`/`cargo-deny` are on `PATH`, then `tool-audit` |
| `linux` | `ubuntu-latest` | fmt, check, test, clippy `-D warnings`, release build, `cargo audit`, `cargo deny`, `tool-audit`, SBOM reproducibility |
| `macos` | `macos-latest` | fmt, check, test, clippy `-D warnings`, release build, `tool-audit` |

The pipeline deliberately does **not** reimplement the gate on Windows. It calls
`verify.ps1`, so CI and the laptop cannot drift apart. Linux and macOS spell the
five commands out because `verify.ps1` shells out to PowerShell, which is not
present on those images.

## Guards that exist because of real bugs

**The supply-chain assertion.** `verify.ps1` prints
`SKIP cargo audit: tool not installed (not a pass)` and continues with exit 0.
For the whole project history that line printed while both tools *were*
installed, and the gate still reported success
(`docs/phase-reports/PHASE-37.md` §2.1). CI therefore fails loudly if
`cargo-audit` or `cargo-deny` is not on `PATH` after the install step, so a
silent skip cannot pass as green.

**The SBOM reproducibility check.** The generator honours `SOURCE_DATE_EPOCH`.
CI runs it twice with the same epoch and compares digests. A timestamp that
silently became "now" would break the comparison instead of going unnoticed.

## Pinned versions

| Component | Version | Why |
|---|---|---|
| Rust | 1.100.1 | `rust-toolchain.toml`, honoured by `rustup` |
| `cargo-audit` | 0.23.0 | the version the maintainer verified locally |
| `cargo-deny` | 0.22.3 | same |

A floating version would mean CI checks with a different tool than the release
used, so advisory behaviour could differ from what was reported.

## Line endings

`.gitattributes` forces `eol=lf` for `*.sh` and `eol=crlf` for `*.ps1`. Without
it, Windows checkout rewrites shell scripts to CRLF and bash fails with
`$'\r': command not found`. This bit the manual WSL run in
`PHASE-39.md` §4.1 and costs nothing to prevent.

## Not covered

- No Android job. The APK needs the maintainer keystore, deliberately not in the
  repository.
- No signing job. `scripts/maintainer_signing.ps1` needs the DPAPI-protected
  private key, which cannot be unsealed on a runner and must not be.
- No ARM64 Linux job. `ubuntu-latest` is x86_64; ARM64 needs a cross toolchain or
  a native runner, neither of which has been tested here.
- No release publishing. Nothing is uploaded anywhere.

## Enabling it

```bash
git remote add origin <url>
git push -u origin main
```

The workflow then runs on push and on pull requests. On a private repository,
three jobs consume Actions minutes per push.
