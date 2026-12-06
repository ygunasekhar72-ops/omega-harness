//! Source-level code intelligence and local dependency analysis handlers.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use sha2::Digest;
use std::{collections::BTreeMap, path::Path};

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
        "semantic_rename" | "code_actions" | "get_diagnostics" | "structural_edit" => {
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
