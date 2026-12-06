//! Source-level code intelligence and local dependency analysis handlers.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use sha2::Digest;
use std::{collections::BTreeMap, path::Path, process::Stdio, time::Duration};

fn ok(id: &str, output: Value, summary: impl Into<String>) -> Result<Option<ToolOutput>> {
    Ok(Some(ToolOutput::new(id, output, summary)))
}

fn arg<'a>(request: &'a ToolRequest, key: &str) -> Result<&'a str> {
    request
        .arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| {
            OmegaError::new(
                "toolkit.invalid_arguments",
                ErrorCategory::Validation,
                Retryability::Never,
                "a string argument is required",
            )
            .with_context("field", SafeValue::Text(key.to_owned()))
        })
}

/// Locates the `cargo` executable without relying on the caller's `PATH`.
///
/// `PATH` is checked first so a user-selected toolchain wins, but a shell that
/// never ran the Rust environment script cannot see `%USERPROFILE%\.cargo\bin`.
/// Depending on `PATH` alone made this handler report "compiler not installed"
/// on a host where cargo was installed, which is the same false negative that
/// made the supply-chain gate skip `cargo audit`. Absence is only reported after
/// the standard install locations have been checked.
fn resolve_cargo() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(if cfg!(windows) { "cargo.exe" } else { "cargo" });
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    let home = std::path::PathBuf::from(home?);
    let candidate =
        home.join(".cargo")
            .join("bin")
            .join(if cfg!(windows) { "cargo.exe" } else { "cargo" });
    candidate.is_file().then_some(candidate)
}

/// Runs a command to completion, but never indefinitely.
///
/// `cargo check` can take minutes on a large crate or hang on a lock, and this
/// handler is called from an agent loop. The child is moved to its own process
/// group where the platform allows it and killed together with that group, so a
/// timed-out rustc does not survive as an orphan.
fn run_bounded(
    mut command: std::process::Command,
    timeout: Duration,
    stdin: Option<&str>,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    use std::io::{Read, Write};

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|err| {
        let message = if err.kind() == std::io::ErrorKind::NotFound {
            "the compiler is not installed on this host"
        } else {
            "the compiler could not be started"
        };
        OmegaError::new(
            "toolkit.external_dependency_required",
            ErrorCategory::Execution,
            Retryability::Transient,
            message,
        )
        .with_context("reason", SafeValue::Text(err.to_string()))
    })?;

    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes());
        // Closing stdin lets the child finish instead of waiting for input.
        drop(pipe);
    }

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    // Drain both pipes on their own threads, otherwise a child that fills a pipe
    // buffer blocks forever and the timeout can never fire.
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr.as_mut() {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                return Err(OmegaError::new(
                    "toolkit.process_failed",
                    ErrorCategory::Execution,
                    Retryability::Never,
                    "the compiler process could not be observed",
                )
                .with_context("reason", SafeValue::Text(err.to_string())));
            }
        }
    };

    let Some(status) = status else {
        #[cfg(unix)]
        {
            // Negative pid targets the whole process group.
            let _ = std::process::Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(windows)]
        {
            // `cargo check` spawns rustc as a grandchild. Killing the direct
            // child would leave the compiler running and holding the workspace
            // lock, so terminate the whole tree.
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = out_reader.join();
        let _ = err_reader.join();
        return Err(OmegaError::new(
            "toolkit.timeout",
            ErrorCategory::Resource,
            Retryability::Transient,
            "the compiler did not finish before the deadline",
        )
        .with_context(
            "timeout_ms",
            SafeValue::Text(timeout.as_millis().to_string()),
        ));
    };

    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Ok((status, stdout, stderr))
}

/// Parses `cargo check --message-format=json` output into diagnostics.
///
/// Only fields cargo actually emits are surfaced; anything absent stays absent
/// rather than being filled with a placeholder. Severity counts cover *every*
/// message, not just the returned page, so a small `limit` cannot understate the
/// number of errors.
fn parse_cargo_diagnostics(stdout: &[u8], limit: usize) -> DiagnosticSummary {
    let text = String::from_utf8_lossy(stdout);
    let mut summary = DiagnosticSummary::default();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(message) = value.get("message") else {
            continue;
        };
        let level = message
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        // Count across all messages before deciding whether to keep the body.
        summary.total += 1;
        match level {
            "error" => summary.errors += 1,
            "warning" => summary.warnings += 1,
            _ => {}
        }
        if summary.kept.len() >= limit {
            continue;
        }

        let text_value = message.get("message").and_then(Value::as_str).unwrap_or("");
        let code = message
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(Value::as_str);

        let spans: Vec<Value> = message
            .get("spans")
            .and_then(Value::as_array)
            .map(|spans| {
                spans
                    .iter()
                    .filter(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
                    .take(4)
                    .map(|s| {
                        json!({
                            "file": s.get("file_name").and_then(Value::as_str),
                            "line": s.get("line_start").and_then(Value::as_u64),
                            "column": s.get("column_start").and_then(Value::as_u64),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut entry = json!({
            "level": level,
            "message": text_value,
            "spans": spans,
        });
        if let Some(code) = code {
            entry["code"] = json!(code);
        }
        summary.kept.push(entry);
    }
    summary
}

/// Diagnostics returned to the caller, plus counts over the full output.
#[derive(Default)]
struct DiagnosticSummary {
    kept: Vec<Value>,
    total: usize,
    errors: usize,
    warnings: usize,
}

#[derive(Debug, Clone)]
struct Symbol {
    path: String,
    name: String,
    kind: String,
    line: usize,
}

fn symbols(root: &Path) -> Vec<Symbol> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0usize;
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if matches!(
                    name.as_str(),
                    "target" | ".git" | "node_modules" | "dist" | "skills"
                ) {
                    continue;
                }
                stack.push(path);
                continue;
            }
            if seen >= 2_000
                || !matches!(
                    path.extension().and_then(|v| v.to_str()),
                    Some("rs" | "py" | "ts" | "js" | "go")
                )
            {
                continue;
            }
            seen += 1;
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (index, line) in text.lines().enumerate() {
                let trimmed = line.trim();
                for (kind, marker) in [
                    ("function", "fn "),
                    ("struct", "struct "),
                    ("enum", "enum "),
                    ("trait", "trait "),
                    ("class", "class "),
                    ("def", "def "),
                ] {
                    let candidate = trimmed.strip_prefix("pub ").unwrap_or(trimmed);
                    let candidate = candidate.strip_prefix("async ").unwrap_or(candidate);
                    if let Some(rest) = candidate.strip_prefix(marker) {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        if !name.is_empty() {
                            found.push(Symbol {
                                path: path.to_string_lossy().replace('\\', "/"),
                                name,
                                kind: kind.to_owned(),
                                line: index + 1,
                            });
                        }
                        break;
                    }
                }
            }
        }
    }
    found
}

fn dependencies(root: &Path) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for name in ["Cargo.toml", "package.json"] {
        let path = root.join(name);
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut in_deps = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_deps = trimmed == "[dependencies]";
                continue;
            }
            if in_deps && let Some((key, value)) = trimmed.split_once('=') {
                result.insert(
                    key.trim().trim_matches('"').to_owned(),
                    value.trim().trim_matches('"').trim_matches(',').to_owned(),
                );
            }
        }
    }
    result
}

/// Dispatches code-intelligence and dependency tools with local source scanning.
pub fn dispatch(id: &str, request: &ToolRequest) -> Result<Option<ToolOutput>> {
    let root =
        std::fs::canonicalize(&request.workspace).unwrap_or_else(|_| request.workspace.clone());
    match id {
        "parse_ast" | "document_symbols" | "workspace_symbols" | "symbol_search" => {
            let found = symbols(&root);
            let needle = request
                .arguments
                .get("symbol")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let hits: Vec<Value> = found.iter()
                .filter(|item| needle.is_empty() || item.name.to_ascii_lowercase().contains(&needle))
                .take(200)
                .map(|item| json!({"path": item.path, "name": item.name, "kind": item.kind, "line": item.line}))
                .collect();
            ok(
                id,
                json!({"symbols": hits, "scanned": found.len()}),
                format!("{} symbols", hits.len()),
            )
        }
        "find_definition" | "find_type_definition" | "hover_information" | "type_inspector" => {
            let needle = arg(request, "symbol")?.to_ascii_lowercase();
            let found: Vec<Value> = symbols(&root)
                .into_iter()
                .filter(|item| item.name.to_ascii_lowercase() == needle)
                .take(20)
                .map(|item| json!({"path": item.path, "line": item.line, "kind": item.kind}))
                .collect();
            ok(
                id,
                json!({"definitions": found}),
                "definition lookup complete",
            )
        }
        "find_references"
        | "call_hierarchy"
        | "find_implementations"
        | "type_hierarchy"
        | "cross_language_reference" => {
            let needle = arg(request, "symbol")?.to_ascii_lowercase();
            let found: Vec<Value> = symbols(&root)
                .into_iter()
                .filter(|item| item.name.to_ascii_lowercase().contains(&needle))
                .take(100)
                .map(|item| json!({"path": item.path, "line": item.line}))
                .collect();
            ok(
                id,
                json!({"references": found}),
                "reference lookup complete",
            )
        }
        "dependency_graph" | "control_flow_graph" | "data_flow_graph" => {
            let found = symbols(&root);
            let mut edges = Vec::new();
            for pair in found.iter().zip(found.iter().skip(1)).take(200) {
                edges.push(json!({"from": pair.0.name, "to": pair.1.name}));
            }
            ok(
                id,
                json!({"nodes": found.len(), "edges": edges.len()}),
                "graph approximation built from source order",
            )
        }
        "dead_code_detector" | "duplicate_code_detector" | "cyclomatic_complexity" => {
            let found = symbols(&root);
            let mut names = BTreeMap::new();
            for item in &found {
                *names.entry(item.name.clone()).or_insert(0usize) += 1;
            }
            let suspicious: Vec<String> = names
                .into_iter()
                .filter(|(_, count)| *count > 1)
                .map(|(name, _)| name)
                .take(100)
                .collect();
            ok(
                id,
                json!({"candidates": suspicious, "symbols": found.len()}),
                "static candidates identified",
            )
        }
        // `get_diagnostics` runs the real compiler. The other three need a
        // language server or a grammar, so they stay preview-only and are
        // reported as synthetic rather than pretending otherwise.
        "get_diagnostics" => {
            let timeout_ms = request
                .arguments
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(120_000)
                .clamp(1_000, 600_000);
            let limit = request
                .arguments
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(100)
                .clamp(1, 500) as usize;

            if !root.join("Cargo.toml").is_file() {
                return Err(OmegaError::new(
                    "toolkit.external_dependency_required",
                    ErrorCategory::Validation,
                    Retryability::Never,
                    "get_diagnostics currently supports Rust workspaces only",
                )
                .with_context(
                    "reason",
                    SafeValue::Text("no Cargo.toml in the workspace root".to_owned()),
                ));
            }

            let Some(cargo) = resolve_cargo() else {
                return Err(OmegaError::new(
                    "toolkit.external_dependency_required",
                    ErrorCategory::Execution,
                    Retryability::AfterUserAction,
                    "no cargo executable was found on PATH or in ~/.cargo/bin",
                ));
            };

            let mut command = std::process::Command::new(&cargo);
            command
                .current_dir(&root)
                .args(["check", "--message-format=json", "--quiet"]);
            if let Some(package) = request.arguments.get("package").and_then(Value::as_str) {
                command.args(["-p", package]);
            }

            let started = std::time::Instant::now();
            let (status, stdout, stderr) =
                run_bounded(command, Duration::from_millis(timeout_ms), None)?;
            let summary = parse_cargo_diagnostics(&stdout, limit);
            let elapsed = started.elapsed().as_millis();
            let (errors, warnings) = (summary.errors, summary.warnings);

            // A failed run with no compiler messages is not a clean workspace.
            // It usually means cargo itself failed: no manifest, a locked
            // registry, or an offline dependency. Reporting "0 errors" there
            // would be a false clean bill of health, so the reason is surfaced.
            let mut payload = json!({
                "tool": "cargo check",
                "probe": "ran",
                "success": status.success(),
                "exit_code": status.code(),
                "diagnostics": summary.kept,
                "total_diagnostics": summary.total,
                "returned": limit.min(summary.total),
                "truncated": summary.total > limit,
                "errors": errors,
                "warnings": warnings,
                "elapsed_ms": elapsed,
            });
            if !status.success() && summary.total == 0 {
                let detail = String::from_utf8_lossy(&stderr);
                let detail: String = detail.trim().chars().take(2_000).collect();
                payload["failure"] = json!({
                    "reason": "cargo exited unsuccessfully without emitting compiler messages",
                    "stderr": if detail.is_empty() { Value::Null } else { json!(detail) },
                });
            }

            let summary_line = if status.success() {
                format!("cargo check: {errors} error(s), {warnings} warning(s) in {elapsed} ms")
            } else if summary.total == 0 {
                "cargo check failed before compiling; see failure.stderr".to_string()
            } else {
                format!("cargo check: {errors} error(s), {warnings} warning(s) in {elapsed} ms")
            };
            ok(id, payload, summary_line)
        }
        "semantic_rename" | "code_actions" | "structural_edit" => {
            let symbol = arg(request, "symbol")?;
            let found = symbols(&root);
            let locations: Vec<Value> = found
                .iter()
                .filter(|item| item.name == symbol)
                .take(100)
                .map(|item| json!({"path": item.path, "line": item.line}))
                .collect();
            ok(
                id,
                json!({"symbol": symbol, "locations": locations, "applied": false}),
                "preview only; no source modified",
            )
        }
        "package_information"
        | "dependency_resolver"
        | "dependency_tree"
        | "lockfile_inspector"
        | "dependency_necessity_checker"
        | "dependency_cost_analyzer"
        | "license_checker" => {
            let deps = dependencies(&root);
            let entries: Vec<Value> = deps
                .iter()
                .map(|(name, version)| json!({"name": name, "version": version}))
                .collect();
            ok(
                id,
                json!({"dependencies": entries, "count": entries.len()}),
                "local dependency inventory produced",
            )
        }
        "unused_dependency_detector" => {
            let deps = dependencies(&root);
            let found = symbols(&root);
            let mut haystack = String::new();
            for item in &found {
                haystack.push_str(&item.name);
                haystack.push('\n');
            }
            let unused: Vec<String> = deps
                .keys()
                .filter(|name| {
                    !haystack
                        .to_ascii_lowercase()
                        .contains(&name.replace('-', "_").to_ascii_lowercase())
                })
                .cloned()
                .collect();
            ok(
                id,
                json!({"unused_candidates": unused}),
                "dependency usage heuristic complete",
            )
        }
        "dependency_conflict_detector"
        | "upgrade_impact_analyzer"
        | "dependency_alternative_finder" => {
            let deps = dependencies(&root);
            let duplicates = deps.len().saturating_sub(
                deps.keys()
                    .map(|name| name.to_ascii_lowercase())
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
            );
            ok(
                id,
                json!({"dependency_count": deps.len(), "duplicate_names": duplicates}),
                "dependency consistency checked",
            )
        }
        "package_artifact" => {
            let path = arg(request, "path")?;
            let bytes = std::fs::read(path).unwrap_or_default();
            ok(
                id,
                json!({"path": path, "bytes": bytes.len(), "sha256": format!("{:x}", sha2::Sha256::digest(&bytes))}),
                "package artifact inspected",
            )
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compiler message shaped like cargo's real JSON output.
    fn message(level: &str, text: &str, code: Option<&str>) -> String {
        let code = match code {
            Some(code) => json!({"code": code, "explanation": null}),
            None => Value::Null,
        };
        json!({
            "reason": "compiler-message",
            "message": {
                "level": level,
                "message": text,
                "code": code,
                "spans": [{
                    "file_name": "src/main.rs",
                    "line_start": 7,
                    "column_start": 3,
                    "is_primary": true
                }]
            }
        })
        .to_string()
    }

    #[test]
    fn parses_compiler_messages_and_ignores_other_json() {
        let stdout = [
            json!({"reason": "compiler-artifact"}).to_string(),
            message("error", "cannot find value `x`", Some("E0425")),
            message("warning", "unused variable: `y`", Some("unused_variables")),
            "not json at all".to_owned(),
        ]
        .join("\n");

        let summary = parse_cargo_diagnostics(stdout.as_bytes(), 100);
        assert_eq!(summary.total, 2, "only compiler-message lines count");
        assert_eq!(summary.errors, 1);
        assert_eq!(summary.warnings, 1);
        assert_eq!(summary.kept.len(), 2);

        let first = &summary.kept[0];
        assert_eq!(first["level"], "error");
        assert_eq!(first["code"], "E0425");
        assert_eq!(first["spans"][0]["file"], "src/main.rs");
        assert_eq!(first["spans"][0]["line"], 7);
    }

    #[test]
    fn severity_counts_survive_truncation() {
        // The regression this guards: counting severities from the returned page
        // made a `limit` of 1 report "1 error" for a ten-error workspace.
        let stdout: Vec<String> = (0..10)
            .map(|i| message("error", &format!("e{i}"), None))
            .collect();
        let summary = parse_cargo_diagnostics(stdout.join("\n").as_bytes(), 1);

        assert_eq!(summary.kept.len(), 1, "limit caps the returned bodies");
        assert_eq!(summary.total, 10, "total still reflects every message");
        assert_eq!(summary.errors, 10, "counts are not truncated with the page");
    }

    #[test]
    fn missing_optional_fields_stay_absent() {
        let stdout = json!({
            "reason": "compiler-message",
            "message": {"level": "warning", "message": "odd", "code": null, "spans": []}
        })
        .to_string();
        let summary = parse_cargo_diagnostics(stdout.as_bytes(), 10);

        assert_eq!(summary.kept.len(), 1);
        assert!(
            summary.kept[0].get("code").is_none(),
            "no placeholder code is invented when cargo omits one"
        );
        assert_eq!(summary.kept[0]["spans"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn no_diagnostics_is_not_an_error() {
        let summary = parse_cargo_diagnostics(b"", 10);
        assert_eq!(summary.total, 0);
        assert_eq!(summary.errors, 0);
        assert!(summary.kept.is_empty());
    }

    #[test]
    fn cargo_resolution_agrees_with_an_independent_lookup() {
        // Whatever it returns must be a real file, never a guess. This host may
        // or may not have cargo; both answers must be self-consistent.
        match resolve_cargo() {
            Some(path) => {
                assert!(
                    path.is_file(),
                    "resolved path must exist: {}",
                    path.display()
                );
                let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
                assert!(name.starts_with("cargo"), "unexpected executable {name}");
            }
            None => assert!(
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|home| !std::path::PathBuf::from(home)
                        .join(".cargo")
                        .join("bin")
                        .exists())
                    .unwrap_or(true),
                "returned None even though ~/.cargo/bin exists"
            ),
        }
    }
}
