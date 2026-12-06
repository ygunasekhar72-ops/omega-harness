# Phase 37 report — Supply chain, SBOM, and catalogue honesty

Date: 2026-12-06. Status: complete for the items in scope.

## 1. Objective

Continue toward a grand release by closing gaps that were previously reported as
"not installed" or "not claimed": the supply-chain gate was skipping two
security tools, there was no SBOM, and the tool audit counted synthetic handlers
without naming them.

## 2. Findings that changed the work

### 2.1 The supply-chain gate was silently skipping checks it could run

`verify.ps1` printed:

```
SKIP cargo audit: tool not installed (not a pass)
SKIP cargo deny: tool not installed (not a pass)
```

Both tools were installed at `%USERPROFILE%\.cargo\bin`. The script used
`Get-Command cargo-audit`, which only searches `PATH`, and the Rust installer
does not add that directory to the `PATH` of a shell that never ran its env
script. The skips were therefore a bug, not a missing dependency, and they hid
real results for the whole project history.

Fixed by resolving the tools at their known install path as well as `PATH`, and
invoking the resolved executable directly rather than through `cargo <sub>`.

Real results after the fix:

```
cargo-audit: Loaded 1617 security advisories
             Scanning Cargo.lock (286 crate dependencies)
             exit 0, no vulnerabilities
cargo-deny:  advisories ok, bans ok, licenses ok, sources ok
             exit 0
```

`cargo-deny` emits two `warning[duplicate]` entries for `thiserror` 1.x and 2.x
arriving through different crates. They are warnings, not gate failures.

### 2.2 The tool audit miscounted real probes as placeholders

`omega tool-audit` reported `synthetic_outcomes=10` but could not say which. The
classifier treated a negative result as proof of a stub:

```rust
|| false_flag("available")
```

That is wrong for a handler that genuinely looks something up and reports "no".
`compiler_detector` and `runtime_compatibility_probe` really do run a PATH
lookup; when `cargo` was not on `PATH` they truthfully answered `false` and were
counted as fakes. The effect was twofold: genuine work was under-reported, and
actual stubs hid inside the same number.

Two changes:

1. A handler that completed a real probe now records `probe: "ran"`. A negative
   `available` without that marker is still treated as unimplemented, so the
   check stays strict.
2. `--list-remaining` now prints `synthetic <id>` lines. A count nobody can act
   on is not an audit.

### 2.3 One handler was a canned claim

`thermal_monitor` returned a fixed `{"available": false, "reason": "no thermal
sensor adapter on this host"}` without looking. It now reads
`/sys/class/thermal/thermal_zone*/temp` on Linux and queries
`MSAcpi_ThermalZoneTemperature` through CIM on Windows, reports the zones it
found with their temperatures, and only reports unavailability after both
probes come back empty — with the reason stated. A negative is now evidence
rather than an assertion.

## 3. SBOM

Added `scripts/generate_sbom.py`, which builds a CycloneDX 1.5 document from
`cargo metadata`. Every field is taken from cargo or git; nothing is invented.

```
SBOM_COMPONENTS=286
SBOM_DEPENDENCY_ENTRIES=286
SBOM_WORKSPACE_MEMBERS=42
SBOM_WITH_PURL=286
```

Structural validation of the output:

```
bomFormat CycloneDX  specVersion 1.5
components 286        unique bom-ref 286
application components 42
with license 286      with vcs ref 244   with description 286
dangling dependency refs 0   dangling targets 0
top licenses: MIT OR Apache-2.0 (133), MIT (46), Apache-2.0 (43),
              Unicode-3.0 (18), Apache-2.0 OR MIT (12)
```

Reproducibility: the timestamp honours `SOURCE_DATE_EPOCH`. Two runs with the
same epoch produced the same SHA-256 (`5dca8e88…`), so the SBOM is reproducible
rather than a "now" stamp.

### Bundling the SBOM under the existing signature

Adding a second signature scheme was unnecessary. `release_manifest.ps1` now
accepts extra artifacts with a repo-relative `path`, so the SBOM is hashed and
listed in `manifest.json`, and the existing maintainer signature over that
manifest covers it transitively.

```
ARTIFACT_HASHES_OK=3
  omega-bench.exe   461,824
  omega-cli.exe  13,935,104
  sbom.cdx.json     213,926
```

## 4. Defects found and fixed

1. **Supply-chain gate skipped two installed tools.** Root cause was `PATH`
   lookup only. This is the most serious finding in this phase: the project had
   been reporting a green supply-chain gate that never ran the checks.
2. **`release.ps1` wrote its own manifest** with `source_commit` hard-coded to
   `not-a-git-repository`, diverging from `release_manifest.ps1` after the
   repository was initialised. It now delegates, so there is one manifest writer.
3. **The SBOM generator assumed `cargo` was on `PATH`.** Verified by removing
   the cargo directory from `PATH` and re-running: it still produced 286
   components by falling back to `%USERPROFILE%\.cargo\bin`.
4. **Three clippy lints in the new thermal code** (collapsible `if`,
   `map_or(true, ..)`, collapsible `if let`). Fixed rather than allowed, because
   the workspace gate is `-D warnings`.
5. **`cargo fmt --check` failed** on the first pass of these edits. Fixed with
   `cargo fmt --all`; the gate is not bypassed.

## 5. Evidence

```
verify.ps1
  == cargo audit (C:\Users\Y Venkatesulu\.cargo\bin\cargo-audit.exe) ==
  == cargo deny  (C:\Users\Y Venkatesulu\.cargo\bin\cargo-deny.exe)  ==
  ALL GATES PASSED
  exit 0, 186 tests

omega tool-audit --list-remaining
  total=468 typed_outcomes=319 synthetic_outcomes=7 substantive_outcomes=312
  async_wired=64 adapter_wired=53 remaining_external=0 external_dependency=113
  unauthorized=36 invalid_arguments=0
  synthetic structural_edit
  synthetic semantic_rename
  synthetic code_actions
  synthetic get_diagnostics
  synthetic repository_clone
  synthetic pull_request_manager
  synthetic issue_manager

release_check.ps1
  ARTIFACT_HASHES_OK=3
  MAINTAINER_SIGNATURE_VALID commit=d1a690f
  SIGNING_LEVEL=maintainer
  RELEASE_CHECK_PASSED
  exit 0
```

Synthetic handlers went 10 → 7 and substantive outcomes 309 → 312. No handler
was removed and no test was weakened; three were reclassified because they were
always doing real work, and one stopped pretending.

## 6. Remaining 7 synthetic handlers

These are honestly blocked, not forgotten:

| Handler | Why it is still a stub |
|---|---|
| `structural_edit`, `semantic_rename`, `code_actions`, `get_diagnostics` | need a real language server or Tree-sitter grammar; currently return symbol locations with `applied: false` |
| `repository_clone` | needs a git remote and network egress policy for clones |
| `pull_request_manager`, `issue_manager` | need a forge API and a credential store |

`get_diagnostics` is the most valuable next target: it can be made real for Rust
files using `cargo check --message-format=json` without adding a dependency or a
network path.

## 7. Still open

- Publish the signing fingerprints out of band.
- SLSA-style provenance (the SBOM is now signed, but build provenance is not).
- Linux x86_64/ARM64 and macOS build hosts.
- OS-enforced supervisor isolation; the boundary is still in-process.
- Independent security review.
- The 7 handlers above.
