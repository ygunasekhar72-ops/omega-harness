# Continuous integration

`.github/workflows/gates.yml` runs the same gates as `scripts/verify.ps1` on
hosts that are not the maintainer's laptop.

## Status: executed, green on three platforms

The repository is public at
<https://github.com/ygunasekhar72-ops/omega-harness>. Both triggering runs
completed successfully:

| Run | Trigger | Result |
|---|---|---|
| [`47738259526`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47738259526) | push to `main` | success, all 3 jobs, 191 tests |
| [`47738259937`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47738259937) | tag `omega-desktop-v0.1.0` | success, all 3 jobs, 191 tests |
| [`47741961529`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47741961529) | push to `main` (docs-only) | success, all 3 jobs, 191 tests |
| [`47743754332`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47743754332) | push to `main` (docs-only) | **failed** on `macos-arm64` — fixture race, see §6.5 |
| [`47749206002`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47749206002) | push to `main` (race fix) | success, all 3 jobs, 192 tests |
| [`47751636429`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47751636429) | push to `main` (docs) | success, all 3 jobs, 192 tests |
| [`47781337267`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47781337267) | push to `main` (self-review fix) | success, all 3 jobs, 193 tests |
| [`47786123681`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47786123681) | push to `main` (docs) | **failed** on `linux-x86_64` + `windows-x86_64` — new advisory `RUSTSEC-2026-0649`, see below |
| [`47790299574`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47790299574) | push to `main` (serde_json 1.0.157) | success, all 3 jobs, 193 tests; audit clean |
| [`47793471780`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47793471780) | push to `main` (docs) | success, all 3 jobs, 193 tests; audit clean |
| [`47796500959`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47796500959) | push to `main` (docs) | success, all 3 jobs, 193 tests; audit clean |
| [`47799310768`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47799310768) | push to `main` (docs) | **failed** on `macos-arm64` — runner not acquired, see below; passed on re-run |
| [`47821311457`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47821311457) | push to `main` (ARM64 job) | success, **4 jobs**, 193 tests on each |
| [`47826460421`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47826460421) | push to `main` (docs) | success, 4 jobs |
| [`47840103779`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47840103779) | push to `main` (P39-11/P39-12) | success, 4 jobs, **195 tests each**; all four printed byte-identical audit lines — see "The same commit disagreed with itself" |

### The same commit disagreed with itself

Recording the run above was the easy part. Checking it revealed something worse:
on run `47821311457` the four runners did not print the same audit.

```
windows-x86_64  total=468 typed_outcomes=319 ... invalid_arguments=0
linux-arm64     total=468 typed_outcomes=319 ... invalid_arguments=0
macos-arm64     total=468 typed_outcomes=319 ... invalid_arguments=0
linux-x86_64    total=468 typed_outcomes=318 ... invalid_arguments=1
```

All four jobs were green. Nothing failed. The audit had simply reported a
different answer on one runner, and the gate was written to look only at
`synthetic_outcomes`, so the disagreement passed through unnoticed.

Two defects sat behind that.

**1. A transient network failure was counted as an argument error.** The
non-matching tool was `research_paper_search`, which queries
`api.crossref.org`. That run logged
`invalid research_paper_search: toolkit.http_failed`. Every error that was not
`toolkit.external_dependency_required` fell into the `invalid_arguments` bucket,
so a DNS blip became "a tool was called wrongly" — a claim about the fixture,
when nothing about the fixture was wrong. Now an error with category
`Provider`/`Resource` or retryability `Transient` is counted as
`transport_failures` and named by `--list-remaining`. A policy denial is
deliberately *not* transport: it is a real finding.

**2. `tool-audit` made live network calls at all.** Four handlers
(`github_search`, `package_search`, `research_paper_search`, `web_search`)
synthesise their own URL from a query string. They never went through `url()`,
which is where output used to be policy-checked, so `fetch` reached the network
with no `check_egress` call at all: `OMEGA_NETWORK_DENY` had no effect on any
of them. That is both why the audit was non-deterministic and a policy bypass in
its own right. `fetch` now checks at the single choke point, so any future
URL-building handler inherits the check instead of having to remember it.

The audit is now self-validating. It asserts that its buckets sum to the
catalogue size and exits non-zero if they do not — an audit whose parts do not
sum to its whole cannot be evidence, because a lost entry looks exactly like a
changed codebase. The CI step runs it twice and fails if the `total=` lines
differ.

Both guards were proved load-bearing the way the fixture guards were: against
the pre-fix code the policy test fails with a real `HTTP 200` from
`api.crossref.org` after a 10s timeout, the classifier test fails on
`is_transport_failure(&flaky)`, and an injected off-by-one in the bucket sum
printed

```
error: [audit.buckets_do_not_sum] audit buckets sum to 469 but the catalogue has 468 tools
```

with exit code 1.

### A failure that was not a failure: runner acquisition

Run [`47799310768`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47799310768)
showed `macos-arm64` as failed in 15m1s. The log contained no test output:

```
This job was not acquired by Runner of type hosted even after multiple attempts
```

That is GitHub failing to supply a macOS runner, not a defect. Re-running only
that job (`gh run rerun --job=`) turned it green in 6m12s with the same commit
and the same tree.

Recorded because it is easy to misread: a red node in the matrix is a claim about
the code only if the job actually ran. Differentiating "the tests failed" from
"the job never started" is the first thing to check, and the giveaway here was
15 minutes of wall time with zero test output.

| Job | Duration (tag run) | Tests |
|---|---|---|
| `linux-x86_64` | 6m14s | 191 passed, 0 failed, 0 ignored |
| `macos-arm64` | 4m51s | 191 passed, 0 failed, 0 ignored |
| `windows-x86_64` | 14m01s | 191 passed, 0 failed, 0 ignored |

The fixing run `47749206002` is the one that matters for the macOS flake:
`macos-arm64` passed in 5m26s with 192 tests, including
`fixture_roots_are_distinct_across_threads ... ok` and both tests that had
panicked in run 4. `windows-x86_64` (13m27s) and `linux-x86_64` (5m21s) were
green at 192 as well.

Test counts were extracted from the run logs, not assumed:
`grep 'test result: ok. N passed'` summed over all 83 test binaries per job
yields 191 on each host — identical to the maintainer's laptop. The same holds
on all three runs. (The suite is now 193: run 4 exposed a macOS-only fixture
race, the regression guard for it was test 192, and a self-review of that fix
found one helper still clock-only and still colliding — test 193. See
`docs/phase-reports/PHASE-39.md` §6.5 and §6.7.)

## Three green runs were not proof of stability

Run 4 ([`47743754332`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47743754332))
failed on `macos-arm64` in 2m7s — on a documentation-only commit whose code was
byte-identical to the previous green run.

Two tests in `omega-recursion` panicked on file operations. Their fixture helper
derived the directory from `process::id()` plus a `SystemTime` reading, and took
no label at all, so all tests in the module shared one name pattern. macOS
coarsens that clock to microseconds for unprivileged processes, so two threads
could read the same value, share a directory, and delete each other's files.

The fix is a process-wide atomic counter, so uniqueness no longer depends on
clock resolution. The other four helpers with the same shape were fixed too.
A test now asks for 1024 paths from 16 threads and asserts all are distinct;
against the old helper it fails 5/5, against the fixed one it passes 10/10 on
Windows and 8/8 on Linux.

The lesson is recorded because it generalises: a race is sampled, not
guaranteed, and three passing runs is three samples.

## What the runners proved that the laptop could not

**The Docker adapter test actually ran.** On this host the Docker daemon is not
running, so the test takes its skip path. All three runners have a reachable
daemon, so `docker_health_check_executes_real_command` executed a real container
health check and asserted `exit_code == 0` with non-empty stdout. The skip path
was exercised locally; the execution path was exercised on CI. Both are now
evidenced.

**`cargo deny` genuinely ran on Windows.** The log shows
`advisories ok, bans ok, licenses ok, sources ok` followed by
`SUPPLY_CHAIN CHECKS COMPLETE (skips are explicitly not passes)`.

**The SBOM is byte-identical across two runs on a clean host.** The Linux job
produced matching digests twice from one `SOURCE_DATE_EPOCH`
(`0f0f9d01…61af5` on the tag run, `e369f2cd…347f` on the later commit).

The digest **changes between commits**, by design: the generator sets
`SBOM_SOURCE_COMMIT` and derives its timestamp from that commit, so the SBOM
describes exactly one revision. Determinism means "same commit, same bytes", not
"same bytes forever". The check compares the two in-run outputs for this reason.

## What runs

| Job | Host | Gates |
|---|---|---|
| `windows` | `windows-latest` | `scripts/verify.ps1` verbatim, then asserts `cargo-audit`/`cargo-deny` are on `PATH`, then `tool-audit` with a stub ceiling |
| `linux` | `ubuntu-latest` | fmt, check, test, clippy `-D warnings`, release build, `cargo audit`, `cargo deny`, `tool-audit`, SBOM reproducibility |
| `linux-arm64` | `ubuntu-24.04-arm` | asserts `uname -m` = `aarch64`, then fmt, check, test, clippy `-D warnings`, release build, `tool-audit` |
| `macos` | `macos-latest` | fmt, check, test, clippy `-D warnings`, release build, `tool-audit` |

### ARM64 Linux is verified on real hardware

`linux-arm64` runs on a native arm64 hosted runner, not under emulation and not
cross-compiled. It asserts its own architecture before doing anything:

```
$ uname -m
aarch64
$ test "$(uname -m)" = "aarch64" || { echo "expected aarch64, got $(uname -m)"; exit 1; }
```

The assertion exists because a mislabelled or silently-substituted x86_64 runner
would otherwise produce a green "arm64" job that never ran on arm64. If the
runner is wrong, the job fails loudly instead.

First run, [`47821311457`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47821311457):

```
✓ windows-x86_64 8m48s
✓ linux-arm64    2m21s    193 passed
✓ linux-x86_64   6m7s     193 passed
✓ macos-arm64    5m45s    193 passed
```

The toolchain resolved as `1.100.1-aarch64-unknown-linux-gnu` and `tool-audit`
printed `total=468 ... synthetic_outcomes=6 substantive_outcomes=313` on arm64,
identical to x86_64. Cross-compiling from Windows was the wrong approach: it
needed an `aarch64-linux-gnu` toolchain that is not installed, and it would have
proved compilation rather than behaviour.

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

**The stub ceiling.** The Windows job fails if `synthetic_outcomes` exceeds 6.
A handler that regressed to a stub would raise the count and fail the build
instead of quietly shipping.

## A new advisory turned the gate red overnight

Run [`47786123681`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47786123681)
failed on `linux-x86_64` and `windows-x86_64` — on a documentation-only commit
whose code was identical to the green run before it:

```
error: 1 vulnerability found!
Crate:    serde_json
Version:  1.0.154
Title:    Deserializing RawValue from Map skips JSON validation
Date:     2026-12-06
ID:       RUSTSEC-2026-0649
Solution: Upgrade to >=1.0.157 (patched)
```

The advisory was published the day before the run. Nothing in the repository
changed to cause this; the world did. That is the point of running `cargo audit`
in CI instead of once at release time — a dependency that was safe yesterday is
not automatically safe today.

Two things this exposed that are worth keeping:

1. **A green node is not a green audit.** `macos-arm64` passed in the same run
   because the macOS job does not run `cargo audit` or `cargo deny`; those live
   on linux and windows only. "All three green" would have been reported by a
   reader who only looked at the summary, while the audit had in fact failed.
2. **A caret range is enough to make this cheap.** `Cargo.toml` declares
   `serde_json = "1"`, so the fix was `cargo update -p serde_json`, moving one
   crate in `Cargo.lock` with no manifest edit and no code change. An `=` pin
   would have required a manifest change to take a security patch.

Fixed in `0541e88` (`1.0.154` -> `1.0.157`, the newest stable). Local
verification: `cargo audit` reports 0 vulnerabilities, `cargo deny check` prints
`advisories ok, bans ok, licenses ok, sources ok`, and `verify.ps1` exits 0 with
`ALL GATES PASSED`.

Confirmed in the environment where it failed, run
[`47790299574`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47790299574):

```
✓ linux-x86_64   7m6s    193 passed
✓ macos-arm64    2m2s    193 passed
✓ windows-x86_64 13m42s  193 passed
```

Both auditor jobs compiled `serde_json v1.0.157` and the advisory count under
"vulnerability found" is **0** on each. `windows-x86_64` printed
`SUPPLY_CHAIN CHECKS COMPLETE` and `ALL GATES PASSED`, and the linux SBOM
reproducibility check passed with identical digests on both generations. The
advisory database grew from 1618 to 1626 entries between the two runs, so the
auditor was reading a *newer* database and still found nothing.

A second run, [`47793471780`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47793471780),
repeated the result on a docs-only commit: all three hosts green at 193 tests,
`ALL GATES PASSED` on windows, `advisories ok, bans ok, licenses ok, sources ok`,
and the linux SBOM reproducibility check passing with identical digests. A third,
[`47796500959`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47796500959),
did the same. So the dependency fix holds on repeats, not just on its first run —
which is the same lesson as §"Three green runs were not proof of stability",
applied in the direction that favours the change.

## Pinned versions

| Component | Version | Why |
|---|---|---|
| Rust | 1.100.1 | `rust-toolchain.toml`, honoured by `rustup` |
| `cargo-audit` | 0.23.0 | the version the maintainer verified locally |
| `cargo-deny` | 0.22.3 | same |

A floating version would mean CI checks with a different tool than the release
used, so advisory behaviour could differ from what was reported. The Windows job
spent ~7 of its 14 minutes compiling these two tools from source; that is the
cost of pinning, and it is cached on subsequent runs.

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
- No ARM64 Linux job ~~`ubuntu-latest` is x86_64; ARM64 needs a cross toolchain or
  a native runner, neither of which has been tested.~~ **Now covered.** See
  "ARM64 Linux is verified on real hardware" above; the job runs on
  `ubuntu-24.04-arm` and has been green.
- No release publishing. Nothing is uploaded anywhere. The tag build compiles
  and tests; it does not attach binaries to a GitHub Release.

## Known warnings

Every job emits a non-fatal `Node.js 20 is deprecated` annotation for
`actions/checkout@v4` and `actions/cache@v4`. These are GitHub's own actions,
forced onto Node 24 by the runner. Upgrading to `@v5` would silence it; the
warning does not affect the gate result.
