# Phase 39 report — CI workflow, and the cross-platform defects it found

Date: 2026-12-07. Status: workflow written, reproduced by hand on Linux, then
executed by GitHub Actions on Windows, Linux and macOS. Three consecutive runs
were green; the fourth exposed a macOS-only test race, which is fixed below.

## 1. Objective

Phase 38's "still open" list included "no CI config exists". `verify.ps1` only
runs on the maintainer's Windows machine, so every green gate was a statement
about one host. The goal was a pipeline that runs the same gates somewhere else.

## 2. The first honest problem: there was no remote

```
git remote -v      (empty)
git branch -a      * main
```

`git init` created a local repository and nothing had been pushed. A workflow
file in `.github/workflows/` therefore had never run and could not run until a
remote existed. Writing the file is useful; claiming CI is "green" would not be.

So the file was written, but the real work became: **run the Linux gate by hand
and see whether the claims survive a second platform.**

### 2.1 The remote was then created, and CI ran

The repository was published as a public repository and both triggers executed:

```
gh repo create omega-harness --public --source=. --remote=origin
git push -u origin main
git push origin omega-desktop-v0.1.0
```

| Run | Trigger | Result |
|---|---|---|
| `47738259526` | push to `main` | success — 3/3 jobs |
| `47738259937` | tag `omega-desktop-v0.1.0` | success — 3/3 jobs |
| `47741961529` | push to `main` (docs-only) | success — 3/3 jobs |

| Job | Duration (tag run) | Tests |
|---|---|---|
| `linux-x86_64` | 6m14s | 191 passed, 0 failed, 0 ignored |
| `macos-arm64` | 4m51s | 191 passed, 0 failed, 0 ignored |
| `windows-x86_64` | 14m01s | 191 passed, 0 failed, 0 ignored |

Test counts were parsed out of the logs (`test result: ok. N passed`, summed over
83 test binaries per job), not assumed. All three hosts agree with the laptop at
191, and the third run reproduced the same counts, so the result is stable rather
than a one-off.

Two things the runners proved that the laptop could not:

1. **The Docker test executed rather than skipped.** On this host the daemon is
   not running, so the test prints `skipping: docker is installed but its daemon
   is not reachable`. Every runner has a reachable daemon, so
   `docker_health_check_executes_real_command` performed a real container health
   check and asserted `exit_code == 0` with non-empty stdout. The skip path is
   evidenced locally; the execution path is evidenced on CI.
2. **`cargo deny` ran on Windows**, printing
   `advisories ok, bans ok, licenses ok, sources ok`.

The first remote run also confirmed the pinned-toolchain assumption: `rustup`
honoured `rust-toolchain.toml` on all three images without extra setup.

## 3. Running the gate on Linux for real

WSL Ubuntu 26.04 x86_64 was available, so no assertion was necessary.

```
Rust installed via rustup, profile minimal
cargo 1.100.1 (3acc79c0c 2026-11-05)   <- matches rust-toolchain.toml
rustc 1.100.1 (20ddd0171 2026-11-25)
```

`scripts/verify.ps1` shells out to PowerShell, which is not on that image, so a
bash equivalent of the same five commands was run in the same order:

```
fmt check, workspace check, workspace tests, clippy -D warnings, release build
```

### First run failed

```
== workspace tests ==
test stdio::tests::real_stdio_round_trip_and_environment_isolation ... FAILED
thread panicked at crates/omega-mcp/src/stdio.rs:188:14:
real python executable
GATE_FAILED: workspace tests
```

A real cross-platform defect, found on the first honest attempt, in a test that
had passed on Windows for many phases. That is the entire justification for CI.

## 4. Defects found

### 4.1 A test hardcoded the Windows `where` command

`crates/omega-mcp/src/stdio.rs` located Python with:

```rust
std::process::Command::new("where")
    .arg("python")
    .output()
    ...
    .expect("real python executable");
```

`where` does not exist on Linux or macOS. The command fails, the `.and_then`
chain yields `None`, and `.expect` panics. The test was not testing MCP; it was
testing that the host is Windows.

It also had to filter `WindowsApps`, because the Microsoft Store alias
`python.exe` exists but launches the Store rather than an interpreter.

Fixed with `find_python()`: try the names each platform actually uses
(`python3`, `python` on Unix; `python.exe`, `python3.exe`, `py.exe` on Windows),
resolve through `PATH`, skip the `WindowsApps` alias, and **verify the candidate
runs** by asking it for `--version`. An absent interpreter now prints
`skipping: no working python interpreter found on this host` and returns.

### 4.2 A test checked that Docker was installed, not that it was running

`crates/omega-adapters/src/lib.rs` guarded on `docker.exists()`. Docker Desktop
ships the binary whether or not its engine is running, so with the daemon down
the test proceeded, hit
`npipe:////./pipe/dockerDesktopLinuxEngine`, and failed the whole gate.

On this host Docker Desktop was installed but not started. The Windows gate went
red for an environmental reason, and the failure said nothing about OMEGA.

This is the same class of error as §4.1 and as the Phase 37 supply-chain bug:
**presence was treated as capability.** A binary on disk is not a reachable
daemon; a directory on disk is not a directory on `PATH`.

Fixed with `docker_daemon_reachable()`, which runs
`docker version --format {{.Server.Version}}` and skips unless it succeeds.

### 4.3 One user's absolute paths were compiled into the CLI defaults

`crates/omega-cli/src/main.rs`:

```rust
#[arg(long, default_value = "C:\\Program Files\\Git\\cmd\\git.exe")]
git: PathBuf,
#[arg(long, default_value = "C:\\Users\\Y Venkatesulu\\.cargo\\bin\\cargo.exe")]
cargo: PathBuf,
```

The maintainer's home directory was a *default in the shipped binary*. On any
other machine those defaults are wrong, and on any other OS they are not even
valid paths. Defaults are now `git` and `cargo`, resolved from `PATH`; the flags
still allow an exact override.

The same absolute paths appeared in three places in `omega-adapters` tests. All
now resolve through a `on_path()` helper, with an `OMEGA_DOCKER` override.

### 4.4 Shell scripts would have arrived with CRLF

The manual WSL run needed `tr -d '\r'` before the script would execute; bash
reported `$'\r': command not found`. No shell script is tracked yet, but the
first one added would have broken silently on a Windows checkout.

Added `.gitattributes`: `eol=lf` for `*.sh`, `eol=crlf` for `*.ps1`/`*.bat`,
`binary` for images and keystores. Verified with `git add --renormalize .` that
it did not rewrite 600 existing files.

### 4.5 A loopback test raced its own server and failed on Linux

With the first two fixed, the Linux run advanced to `omega-protocol` and failed:

```
thread panicked at crates/omega-protocol/src/lib.rs:267:14:
connect: Os { code: 111, kind: ConnectionRefused }
```

The test bound a port, took its address, **dropped the listener**, spawned an
async task to rebind the same address, and connected once immediately:

```rust
let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
let address = listener.local_addr().expect("address");
drop(listener);
let task = tokio::spawn(async move { server.serve_loopback(&address.to_string()).await });
let mut stream = tokio::net::TcpStream::connect(address).await.expect("connect");
```

Nothing orders the client connect after the server bind. The test passed on
Windows because the spawned task usually won the race; on Linux it reliably
lost. This is a genuine flaky test, not a Linux-only bug — it could fail on
Windows under load.

Fixed by retrying the connect until a 5-second deadline, which tests
"connects once the server is ready" instead of "connects instantly". On timeout
it aborts the task and reports how long it waited, so a real server defect would
still fail rather than hang.


## 5. The workflow

`.github/workflows/gates.yml` — three jobs.

| Job | Host | Gates |
|---|---|---|
| `windows` | `windows-latest` | `scripts/verify.ps1` verbatim, then assert `cargo-audit`/`cargo-deny` on `PATH`, then `tool-audit` |
| `linux` | `ubuntu-latest` | the five commands, then `cargo audit`, `cargo deny`, `tool-audit`, SBOM determinism |
| `macos` | `macos-latest` | the five commands, then `tool-audit` |

Windows does **not** reimplement the gate; it calls `verify.ps1`, so CI and the
laptop cannot drift. Linux and macOS spell the commands out because
`verify.ps1` needs PowerShell.

Two guards exist because these were real bugs rather than hypotheticals:

1. **Supply-chain assertion.** `verify.ps1` prints
   `SKIP cargo audit: tool not installed (not a pass)` and exits 0. That printed
   for the project's whole history while both tools were installed
   (PHASE-37 §2.1). CI fails if `cargo-audit` or `cargo-deny` is missing after
   the install step, so a skip cannot pass as green.
2. **SBOM determinism.** The generator is run twice with the same
   `SOURCE_DATE_EPOCH` and the digests compared, so a "now" timestamp cannot
   creep back in.

The workflow structure was asserted by script rather than by eye:

```
job windows: runs-on=windows-latest steps=7
job linux:   runs-on=ubuntu-latest steps=13
job macos:   runs-on=macos-latest steps=8
windows: missing gates = ['check', 'test', 'build']   <- delegated to verify.ps1
linux:   missing gates = none
macos:   missing gates = none
```

Tool versions are pinned to what was actually verified here, after the first
draft guessed wrong (`^0.21`/`^0.16` instead of the installed 0.23.0/0.22.3).
A floating version would mean CI checks with a different tool than the release.

## 6. Evidence

### 6.1 Before the fixes — Linux

```
== workspace tests ==
error: test failed, to rerun pass `-p omega-mcp --lib`
GATE_FAILED: workspace tests
```

### 6.2 After fixing the MCP test — Linux

```
running 4 tests
test tests::servers_default_to_disabled_and_revoke_is_final ... ok
test tests::negotiation_and_tool_listing_treat_descriptions_as_data ... ok
test tests::tool_call_requires_matching_permit ... ok
test stdio::tests::real_stdio_round_trip_and_environment_isolation ... ok
test result: ok. 4 passed; finished in 5.22s
```

5.22 seconds, not 0.00 — the transport really spawned Python and round-tripped,
so this is a real pass rather than a silent skip.

### 6.3 The Docker test now skips honestly — Windows

```
$ cargo test -p omega-adapters --lib -- --nocapture
test tests::local_adapter_records_state ... ok
skipping: docker is installed but its daemon is not reachable
test tests::docker_health_check_executes_real_command ... ok
test result: ok. 2 passed; finished in 0.25s
```

The reason is printed. A reader can see it was skipped and why.

### 6.4 Workflow YAML

Parsed, not eyeballed; job/step/trigger structure asserted by script as shown in
§5.

### 6.5 Run 4 failed on macOS: a real test race, found only by repetition

Three green runs is not "stable" — it is three samples. The fourth run
([`47743754332`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47743754332)),
on a **documentation-only commit whose code was byte-identical**, failed:

```
X macos-arm64 in 2m7s
  ✓ fmt  ✓ check  X test   - clippy  - build  - Tool audit
  Process completed with exit code 101
```

```
thread 'tests::propose_probe_compose_selects_only_improvements'
  panicked at crates/omega-recursion/src/lib.rs:782:34
thread 'tests::bounded_cycle_adopts_only_the_helpful_patch'
  panicked at crates/omega-recursion/src/lib.rs:827:18
```

Both panics were file operations (`fs::remove_dir_all`, `fs::read_to_string`),
not assertions. The fixture helper was:

```rust
fn root() -> PathBuf {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)
        .unwrap_or_default().as_nanos();
    std::env::temp_dir().join(format!("omega-recursion-{}-{nonce}", std::process::id()))
}
```

**The helper took no label at all**, so every test in the module generated the
same name pattern, and uniqueness rested entirely on the clock. macOS coarsens
`SystemTime` for unprivileged processes to microsecond resolution, so two test
threads starting in the same window read the same value, shared one directory,
and one test's `remove_dir_all` deleted the other's files mid-read.

That is why it passed on Windows and Linux (windows-x86_64 and linux-x86_64 were
green in the same run) and on macOS for three runs: it is a genuine race, and
races are sampled, not guaranteed.

Fixed by taking a label and adding a process-wide atomic counter, so uniqueness
no longer depends on clock resolution:

```rust
static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
```

The same latent pattern existed in four more helpers — `omega-candidate`
(`unique_root`), `omega-agent` (`fixture`, `tools::temp_dir`), `omega-toolkit`
(`workspace`) and `omega-skills` (`dir`) — all `pid` + clock with no counter.
They were fixed identically rather than left to flake later.

**A new test guards it.** `fixture_roots_are_distinct_across_threads` asks for
1024 paths from 16 threads and asserts all are distinct. Its value was verified
by reverting the helper: against the old code it fails 5/5 with
`fixture roots collided: 1024 paths produced 1019 distinct names`; against the
fixed code it passes 10/10 on Windows and 8/8 on Linux.

### 6.7 Self-review found the fix was incomplete

The paragraph above originally claimed the pattern had been swept. It had not.
Reviewing the commit against every `temp_dir()` call site turned up one helper
that was still clock-only **and still colliding**:

```
crates/omega-evaluation/src/lib.rs:119   fn unique_root()          (no label)
```

It took no label argument at all — exactly the shape that made
`omega-recursion::root` flake. It has two live callers, `run_suite` and
`failure_is_detected_when_expectation_is_wrong`, and `cargo test` runs them
concurrently. Measured directly: **1024 paths from 16 threads produced 1017
distinct names.** It had not failed yet for the same reason the original one
had not failed in three runs: a race is sampled.

Fixed with the same label + counter, and given its own guard. The guard fails
5/5 against the old code (1019, 1022, 1023, 1020, 1018 distinct out of 1024)
and passes 10/10 against the fixed one. Suite goes 192 -> 193.

That fix was then confirmed in CI rather than only locally. Run
[`47781337267`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47781337267):

```
✓ macos-arm64    6m20s   193 passed
✓ linux-x86_64   7m7s    193 passed
✓ windows-x86_64 11m51s  193 passed
```

and on both macOS and Linux the log shows the new guard twice — once for
`omega-recursion`, once for `omega-evaluation`:

```
test tests::fixture_roots_are_distinct_across_threads ... ok
```

Two things this review established that the docs had overclaimed:

1. **The sweep was remembered, not enumerated.** Five helpers were fixed
   because they were noticed; the sixth was found by scanning. The claim "the
   same latent pattern existed in four more helpers" was true but incomplete,
   and the difference between the two is the whole defect.
2. **Thirteen other `temp_dir()` sites were checked and are not at risk** — six
   are labelled helpers whose labels are distinct per test
   (`omega-update`, `omega-repository`, `omega-integration`, `omega-dev`), four
   are CLI commands that run once per process, and three pass `temp_dir()`
   itself as a workspace with no name derived from a clock. That distinction is
   now written down so the next sweep does not have to re-derive it.

One production-shaped issue the review also surfaced, recorded rather than
silently fixed: `omega-cli`'s `candidate-stage` uses
`temp_dir()/omega-candidates-<pid>`, a fixed per-process path that
`CandidateManager::new` only creates, never clears. Two concurrent
`candidate-stage` runs in the same process share a root. It cannot collide in
practice — each `stage` allocates a fresh `CandidateId` subdirectory — but the
root is not private. Left unchanged pending a decision on whether staged
candidate workspaces should be discardable scratch or durable state.

This is the second time a platform-specific defect was found by a second
platform, and the first time one was found only because a run was repeated.
Three green runs had been treated as evidence of stability; they were not.

### 6.6 The fix, confirmed on the platform that failed

Run [`47749206002`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47749206002)
re-ran the same gates after the fix:

```
✓ linux-x86_64   5m21s   192 passed
✓ macos-arm64    5m26s   192 passed
✓ windows-x86_64 13m27s  192 passed
```

On the macOS runner, the three tests that matter:

```
test tests::fixture_roots_are_distinct_across_threads ... ok
test tests::bounded_cycle_adopts_only_the_helpful_patch ... ok
test tests::propose_probe_compose_selects_only_improvements ... ok
```

The two that panicked in run 4 pass, and the guard that would catch a
regression passes on the platform where the bug lived. `windows-x86_64` still
printed `ALL GATES PASSED` with `SUPPLY_CHAIN CHECKS COMPLETE`.

One caveat worth stating plainly: a single green run after a fix is also a
sample. What makes this stronger than the original three is that the mechanism
is understood and encoded — the counter removes the dependency on clock
resolution entirely, and the guard fails deterministically against the old
helper (5/5), so it is not a probabilistic assertion.

## 7. What this does and does not prove

**Proved:** the full suite passes on Windows, Linux and macOS on GitHub-hosted
runners, 191 tests each, with clippy `-D warnings` clean and the release binary
building on all three. `cargo audit` and `cargo deny` genuinely ran on Windows
and Linux. The SBOM is byte-identical across two runs on a clean Linux host. A
real Docker health check executed on all three. (Counts rose to 193 later; see
§6.7 and §9.)

**Not proved:** Android packaging on a runner (needs the keystore), and anything
about release publishing — the tag build compiles and tests but uploads nothing.
The macOS job proves the code builds and tests on arm64; it does not produce a
distributable macOS artifact. (ARM64 **Linux** was still unproved at this point
and is no longer; see §9.)

The first remote run found no new defects, which is itself evidence: the four
defects found by hand on WSL were the real cross-platform problems, and the fixes
were sufficient.

## 8. Still open

- SLSA-style build provenance.
- macOS/Android distributable artifacts from CI. (ARM64 Linux builds are now
  verified on a native runner — see §9 — but nothing is uploaded anywhere.)
- OS-enforced supervisor isolation; the boundary is still in-process.
- Independent security review.
- 6 catalogue handlers are stubs: `structural_edit`, `semantic_rename`,
  `code_actions`, `repository_clone`, `pull_request_manager`, `issue_manager`.
- Publishing the signing fingerprints out of band remains a user action.
- The four search handlers still make live network calls when egress permits
  it, so a full audit is reproducible only while the network is reachable or
  denied. They are now policy-gated and their failures are no longer miscounted,
  but the audit still depends on the network for 4 of 468 tools. A fully offline
  audit needs a deterministic fixture for those handlers; not done here.

## 9. ARM64 Linux: from unverified to verified

Every earlier version of this section listed ARM64 Linux as a blocker. It was
blocked on the belief that verifying arm64 required cross-compiling from
Windows, which needs an `aarch64-linux-gnu` toolchain that is not installed.

That was the wrong problem. GitHub offers `ubuntu-24.04-arm` as a hosted runner
for public repositories at no cost, so arm64 can be tested *natively* instead of
cross-compiled. Cross-compiling would have proved the code compiles for arm64,
not that it passes there — a weaker claim that costs more to obtain.

The `linux-arm64` job runs fmt, check, test, clippy `-D warnings`, release build
and `tool-audit` on the native runner. It asserts its own architecture first:

```
$ uname -m
aarch64
```

If a mislabelled or substituted x86_64 runner were handed to the job, that
assertion fails rather than producing a green "arm64" result that never touched
arm64.

Run [`47821311457`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47821311457),
the first with four jobs:

```
✓ windows-x86_64 8m48s
✓ linux-arm64    2m21s   193 passed
✓ linux-x86_64   6m7s    193 passed
✓ macos-arm64    5m45s   193 passed
```

The toolchain resolved as `1.100.1-aarch64-unknown-linux-gnu`, and `tool-audit`
on arm64 printed `total=468 ... synthetic_outcomes=6 substantive_outcomes=313`,
identical to x86_64.

The same run also produced a failure worth recording: `macos-arm64` was marked
red after 15m1s with zero test output, because GitHub could not acquire a hosted
runner. Re-running that one job turned it green in 6m12s on the same commit. A
red node is a claim about the code only if the job actually ran.

## 10. The audit disagreed with itself

Section 9 recorded run `47821311457` as four green jobs at 193 tests each. All
four were green, and the test counts did match. The audit numbers did not.

```
windows-x86_64  typed_outcomes=319  invalid_arguments=0
linux-arm64     typed_outcomes=319  invalid_arguments=0
macos-arm64     typed_outcomes=319  invalid_arguments=0
linux-x86_64    typed_outcomes=318  invalid_arguments=1
```

Same commit. Four nodes, two answers. Nothing in the workflow compared them, so
the disagreement passed the gate.

The odd tool out was `research_paper_search`. Run `47821311457` logged
`invalid research_paper_search: toolkit.http_failed`, and because the audit
bucket for "an error that was not `external_dependency_required`" was called
`invalid_arguments`, a transient DNS or connection failure was reported as an
argument defect. The name of the bucket was the defect: it asserted a cause
the audit had not established.

Chasing why that handler was making a request at all found the more serious
problem. `github_search`, `package_search`, `research_paper_search` and
`web_search` build their URL from the query argument rather than from a `url`
argument, so they never passed through `url()`, which is where the egress policy
was applied. `fetch` itself called no policy check. `OMEGA_NETWORK_DENY` had no
effect on any of those four handlers, and the audit dutifully exercised them
against the real internet on every CI run.

Both are fixed at the level that makes them not recur rather than at the
individual handler:

- `fetch` calls `policy.check` before building a client, so *any* future
  URL-building handler inherits the check instead of having to remember it.
- Errors carry a category and retryability already; `is_transport_failure` uses
  them, so a provider or resource failure is `transport_failures` while a
  policy denial and an argument error stay `invalid_arguments`.
- The audit asserts `typed + external + invalid + transport + unauthorized`
  equals the catalogue size and exits non-zero otherwise. An audit whose parts
  do not sum to its whole cannot be evidence: one lost entry is
  indistinguishable from one changed codebase.

Three guards now protect this, each proved against the pre-fix code:

| guard | fails against the bug because |
|---|---|
| `search_handlers_honour_the_deny_list` | calls the real `fetch_with_policy`; against the pre-fix code it received `HTTP 200` from `api.crossref.org` after a 10 s timeout |
| `transport_failures_are_not_counted_as_argument_errors` | against a classifier that returns `false`, it fails on `is_transport_failure(&flaky)` |
| bucket-sum invariant | an injected off-by-one printed `[audit.buckets_do_not_sum] ... 469 but ... 468 tools`, exit 1 |

The first guard is asserted on the fetch path, not on `EgressPolicy::check`
directly, for the same reason as the fixture guards: calling `check` in the test
passes whether or not `fetch` remembers to call it, which is precisely the
regression being guarded.

A methodological note, because it cost time. Restoring the file with
`shutil.move` preserved the backup's older mtime, so cargo reused the cached
build of the *broken* source and the guard appeared to fail after being fixed.
The test was honest both times; the binary under test was stale. Touching the
file's mtime and rebuilding resolved it.

Confirmed on CI, run [`47840103779`](https://github.com/ygunasekhar72-ops/omega-harness/actions/runs/47840103779),
all four jobs green at 195 tests, and every runner printed the same line:

```
total=468 typed_outcomes=319 synthetic_outcomes=6 substantive_outcomes=313 async_wired=64 adapter_wired=53 remaining_external=0 external_dependency=113 unauthorized=36 invalid_arguments=0 transport_failures=0
```

The Windows job also logged `synthetic_outcomes=6 ceiling=6` and
`invalid_arguments=0`, so the new assertions ran rather than being skipped.
