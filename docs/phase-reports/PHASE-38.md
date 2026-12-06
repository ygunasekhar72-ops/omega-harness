# Phase 38 report — `get_diagnostics` runs the real compiler

Date: 2026-12-06. Status: complete for the item in scope.

## 1. Objective

Phase 37 left 7 catalogue handlers marked synthetic, with `get_diagnostics`
named as the highest-value one to make real: it can be implemented against
`cargo check --message-format=json` with no new dependency and no network path.

## 2. What it did before

`get_diagnostics` was grouped with three preview tools in one arm:

```rust
"semantic_rename" | "code_actions" | "get_diagnostics" | "structural_edit" => {
    let symbol = arg(request, "symbol")?;
    let found = symbols(&root);
    let locations: Vec<Value> = found.iter()
        .filter(|item| item.name == symbol)
        .map(|item| json!({"path": item.path, "line": item.line}))
        .collect();
    ok(id, json!({"symbol": symbol, "locations": locations, "applied": false}),
       "preview only; no source modified")
}
```

It never compiled anything. It scanned source text for a symbol name and
returned the lines where that name appeared, then labelled the result
"diagnostics". That is a symbol search wearing a compiler's name.

## 3. What it does now

`get_diagnostics` runs `cargo check --message-format=json` in the workspace root
and parses the `compiler-message` records cargo emits.

```rust
let mut command = std::process::Command::new(&cargo);
command.current_dir(&root)
       .args(["check", "--message-format=json", "--quiet"]);
if let Some(package) = request.arguments.get("package").and_then(Value::as_str) {
    command.args(["-p", package]);
}
```

Each diagnostic reports `level`, `message`, `code` when cargo supplies one, and
the primary spans as `{file, line, column}`. Nothing is synthesised: a field
cargo omits is absent from the output rather than defaulted.

Arguments: `package` (limit to one crate), `limit` (1-500, default 100),
`timeout_ms` (1s-10min, default 120s).

The other three remain preview-only and are still reported as synthetic. They
need a language server or a Tree-sitter grammar; pretending otherwise would be
the same dishonesty in the opposite direction.

## 4. Three defects found while building it

### 4.1 It reported "compiler not installed" on a host with cargo installed

The first implementation called `Command::new("cargo")` and relied on `PATH`.
On this machine `cargo` is not on `PATH` — it lives in `%USERPROFILE%\.cargo\bin`
and is only visible to a shell that has run the Rust env script. The audit
therefore classified the handler as `external_dependency_required`, and the
count moved from synthetic to "remaining" without becoming real.

This is the *same* bug that made `verify.ps1` skip `cargo audit` and
`cargo deny` for the whole project history (Phase 37, §2.1). Both were `PATH`
lookups that mistook an environment quirk for a missing dependency.

Fixed with `resolve_cargo()`: `PATH` first so a user-selected toolchain wins,
then `~/.cargo/bin`, and only then report absence.

### 4.2 A timed-out check leaked the compiler on Windows

`Child::kill()` terminates only the direct child. `cargo check` spawns `rustc`
as a grandchild, so a timeout killed cargo and left rustc running, holding the
workspace lock — which would make every subsequent check fail or hang.

Fixed with `taskkill /T /F /PID <pid>` on Windows, matching the existing
process-group kill on Unix. Verified: after a forced 1s timeout against the
OMEGA workspace, `Get-Process rustc,cargo` returned 0.

### 4.3 Severity counts were truncated along with the bodies

The counts were derived from the returned page:

```rust
let errors = diagnostics.iter().filter(|d| d["level"] == "error").count();
```

With `limit: 1` against a ten-error crate, this reported **1 error**. A caller
tuning the page size down would silently understate the problem. Counts are now
accumulated over every message before the page is cut, and a test pins it
(`severity_counts_survive_truncation`).

### 4.4 A non-compiler failure looked like a clean bill of health

If cargo fails without emitting compiler messages — an unresolvable dependency,
a locked registry, a broken manifest — there are zero `compiler-message` lines.
The handler would return `errors: 0` with `success: false` and no explanation,
and the summary said "0 error(s)".

Now a failed run with no diagnostics carries a `failure` object with cargo's
stderr, and the summary reads
`cargo check failed before compiling; see failure.stderr`.

## 5. Evidence

### 5.1 A real compile error, caught

Fixture `src/main.rs`:

```rust
fn main() {
    let unused_marker = 41;
    let value = does_not_exist + 1;
    println!("{value}");
}
```

```
omega-cli tool-run --id get_diagnostics --workspace <fixture>

{
  "diagnostics": [{
    "code": "E0425",
    "level": "error",
    "message": "cannot find value `does_not_exist` in this scope",
    "spans": [{"column": 17, "file": "src\\main.rs", "line": 3}]
  }],
  "elapsed_ms": 1537, "errors": 1, "exit_code": 101,
  "probe": "ran", "success": false, "total_diagnostics": 2
}
```

Exact file, line and column from the real compiler.

### 5.2 A clean crate

```
"diagnostics": [], "errors": 0, "exit_code": 0, "success": true,
"total_diagnostics": 0
```

### 5.3 The timeout path

```
omega-cli tool-run --id get_diagnostics --workspace <omega> --args-file <timeout_ms:1000>

error: [toolkit.timeout] the compiler did not finish before the deadline
  timeout_ms: Text("1000")
ORPHANS=0
```

### 5.4 The non-compiler failure path

Dependency `this-crate-does-not-exist-omega-probe = "99.99.99"`:

```
"success": false, "exit_code": 101, "total_diagnostics": 0,
"failure": {
  "reason": "cargo exited unsuccessfully without emitting compiler messages",
  "stderr": "error: no matching package named `this-crate-does-not-exist-omega-probe` found\nlocation searched: crates.io index"
},
"summary": "cargo check failed before compiling; see failure.stderr"
```

### 5.5 Tests

Five new unit tests in `handlers_code.rs`:

```
parses_compiler_messages_and_ignores_other_json ... ok
severity_counts_survive_truncation ... ok
missing_optional_fields_stay_absent ... ok
no_diagnostics_is_not_an_error ... ok
cargo_resolution_agrees_with_an_independent_lookup ... ok
```

### 5.6 Gate

```
verify.ps1
  ALL GATES PASSED
  exit 0, 191 tests   (186 before this phase)
```

### 5.7 Catalogue audit

Run with `cargo` deliberately **absent** from `PATH`, which is the state that
exposed defect 4.1:

```
total=468 typed_outcomes=319 synthetic_outcomes=6 substantive_outcomes=313
async_wired=64 adapter_wired=53 remaining_external=0 external_dependency=113
unauthorized=36 invalid_arguments=0
synthetic structural_edit
synthetic semantic_rename
synthetic code_actions
synthetic repository_clone
synthetic pull_request_manager
synthetic issue_manager
```

`synthetic_outcomes` 7 → 6, `substantive_outcomes` 312 → 313, and
`remaining_external` is 0 even without cargo on `PATH`.

## 6. Remaining synthetic handlers

| Handler | Why it is still a stub |
|---|---|
| `structural_edit`, `semantic_rename`, `code_actions` | need a real language server or Tree-sitter grammar; they return symbol locations with `applied: false` and modify nothing |
| `repository_clone` | needs a git remote and a clone egress policy |
| `pull_request_manager`, `issue_manager` | need a forge API and a credential store |

`semantic_rename` is the next candidate: a rename confined to a single crate
could be done with `cargo check` plus the compiler's own span data, but the
honest version needs to refuse cross-crate renames rather than produce a
half-applied edit. That is a design decision, not a mechanical one.

## 7. Still open

- Publish the signing fingerprints out of band.
- SLSA-style build provenance.
- Linux x86_64/ARM64 and macOS build hosts.
- OS-enforced supervisor isolation; the boundary is still in-process.
- Independent security review.
- The 6 handlers above.
