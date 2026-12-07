# Phase 39 report — CI workflow, and the cross-platform defects it found

Date: 2026-12-07. Status: workflow written and locally reproduced on Linux;
not yet executed by a CI runner (no remote exists).

## 1. Objective

Phase 38's "still open" list included "no CI config exists". `verify.ps1` only
runs on the maintainer's Windows machine, so every green gate was a statement
about one host. The goal was a pipeline that runs the same gates somewhere else.

## 2. The first honest problem: there is no remote

```
git remote -v      (empty)
git branch -a      * main
```

`git init` created a local repository and nothing was ever pushed. A workflow
file in `.github/workflows/` therefore has never run and cannot run until a
remote exists. Writing the file is useful; claiming CI is "green" would not be.

So the file was written, but the real work became: **run the Linux gate by hand
and see whether the claims survive a second platform.**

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

## 7. What this does and does not prove

**Proved:** the Linux build compiles, the full test suite passes on Linux after
two genuine defects were fixed, clippy `-D warnings` is clean on Linux, and the
release binary builds there.

**Not proved:** that GitHub Actions works. No runner has run this file. The
Windows and macOS jobs have never executed at all. When a remote is added, the
first run is the first real test, and it may still surface runner-image
differences (PowerShell version, preinstalled tools, cache behaviour).

## 8. Still open

- No remote, so CI has never run. Publishing fingerprints out of band remains a
  user action for the same reason.
- SLSA-style build provenance.
- ARM64 Linux and macOS builds are configured but unexecuted.
- OS-enforced supervisor isolation; the boundary is still in-process.
- Independent security review.
- 6 catalogue handlers are stubs: `structural_edit`, `semantic_rename`,
  `code_actions`, `repository_clone`, `pull_request_manager`, `issue_manager`.
