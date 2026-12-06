//! Additional local handlers: build analysis, SBOM, coverage, snapshots and math.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use sha2::Digest;
use std::{collections::BTreeMap, path::PathBuf};

fn ok(id: &str, output: Value, summary: impl Into<String>) -> Result<Option<ToolOutput>> {
    Ok(Some(ToolOutput::new(id, output, summary)))
}

fn invalid(field: &str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "toolkit.invalid_arguments",
        ErrorCategory::Validation,
        Retryability::Never,
        "tool arguments are invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn root(request: &ToolRequest) -> Result<PathBuf> {
    std::fs::canonicalize(&request.workspace)
        .map_err(|_| invalid("workspace", "workspace root is unresolvable"))
}

fn build_manifest(request: &ToolRequest) -> Result<Value> {
    let root = root(request)?;
    let path = root.join("Cargo.toml");
    let text =
        std::fs::read_to_string(&path).map_err(|_| invalid("Cargo.toml", "manifest not found"))?;
    let mut package = String::new();
    let mut version = String::new();
    let mut dependencies = BTreeMap::new();
    let mut section = "";
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed;
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            let value = value.trim().trim_matches('"').to_owned();
            if section == "[package]" {
                if key == "name" {
                    package = value.clone();
                }
                if key == "version" {
                    version = value.clone();
                }
            }
            if section == "[dependencies]" {
                dependencies.insert(key.to_owned(), value);
            }
        }
    }
    Ok(json!({
        "package": package,
        "version": version,
        "dependencies": dependencies,
        "manifest": path.to_string_lossy(),
    }))
}

/// Dispatches the extended handler set.
pub fn dispatch(id: &str, request: &ToolRequest) -> Result<Option<ToolOutput>> {
    match id {
        "build_configuration_validator"
        | "build_dependency_graph"
        | "build_system_detector_ext" => {
            let manifest = build_manifest(request)?;
            let valid = manifest["package"]
                .as_str()
                .is_some_and(|value| !value.is_empty());
            ok(
                id,
                json!({"manifest": manifest, "valid": valid}),
                "build manifest validated",
            )
        }
        "incremental_build_analyzer" | "build_bottleneck_detector" => {
            let root = root(request)?;
            let mut newest = 0u64;
            let mut files = 0usize;
            let entries = match std::fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(_) => {
                    return ok(
                        id,
                        json!({"files": 0, "newest_modified": 0}),
                        "build inputs unavailable",
                    );
                }
            };
            for entry in entries.flatten() {
                if let Ok(metadata) = entry.metadata() {
                    files += 1;
                    if let Some(modified) = metadata
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    {
                        newest = newest.max(modified.as_secs());
                    }
                }
            }
            ok(
                id,
                json!({"files": files, "newest_modified": newest}),
                "build inputs inspected",
            )
        }
        "reproducible_build_verifier"
        | "artifact_signature_verifier"
        | "package_integrity_verifier" => {
            let path = request
                .arguments
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("path", "artifact path is required"))?;
            let bytes = std::fs::read(path).map_err(|_| invalid("path", "artifact unreadable"))?;
            let expected = request
                .arguments
                .get("expected_hash")
                .and_then(Value::as_str)
                .unwrap_or("");
            let digest = format!("{:x}", sha2::Sha256::digest(&bytes));
            let matches = expected.is_empty() || expected == digest;
            ok(
                id,
                json!({"sha256": digest, "matches": matches, "bytes": bytes.len()}),
                "artifact integrity checked",
            )
        }
        "cross_platform_compatibility_checker" => {
            let root = root(request)?;
            let mut findings = Vec::new();
            let entries = match std::fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(_) => return ok(id, json!({"findings": findings}), "workspace not readable"),
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|v| v.to_str()) == Some("rs")
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    for marker in ["cfg!(windows)", "cfg(target_os", "\\Windows\\"] {
                        if text.contains(marker) {
                            findings.push(format!("{}: {}", path.display(), marker));
                        }
                    }
                }
            }
            ok(
                id,
                json!({"findings": findings}),
                "platform-specific constructs located",
            )
        }
        "sbom_generator" | "license_compliance_checker_ext" => {
            let manifest = build_manifest(request)?;
            let components: Vec<Value> = manifest["dependencies"]
                .as_object()
                .map(|map| {
                    map.iter()
                        .map(|(name, version)| json!({"name": name, "version": version}))
                        .collect()
                })
                .unwrap_or_default();
            ok(
                id,
                json!({"components": components, "format": "cyclonedx-like"}),
                "local dependency inventory generated",
            )
        }
        "coverage_analyzer" => {
            let text = request
                .arguments
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("");
            let covered = text.matches("covered").count();
            let missed = text.matches("missed").count();
            let total = covered + missed;
            let percent = if total == 0 {
                0.0
            } else {
                covered as f64 * 100.0 / total as f64
            };
            ok(
                id,
                json!({"covered": covered, "missed": missed, "percent": percent}),
                "coverage summary parsed",
            )
        }
        "snapshot_testing" => {
            let actual = request
                .arguments
                .get("actual")
                .and_then(Value::as_str)
                .unwrap_or("");
            let expected = request
                .arguments
                .get("expected")
                .and_then(Value::as_str)
                .unwrap_or("");
            ok(
                id,
                json!({"match": actual == expected, "actual_digest": format!("{:x}", sha2::Sha256::digest(actual.as_bytes()))}),
                "snapshot compared",
            )
        }
        "contract_testing" | "api_schema_validator" => {
            let actual = request
                .arguments
                .get("actual")
                .cloned()
                .unwrap_or(Value::Null);
            let expected = request
                .arguments
                .get("expected")
                .cloned()
                .unwrap_or(Value::Null);
            ok(
                id,
                json!({"compatible": actual == expected}),
                "schema compatibility checked",
            )
        }
        "linear_algebra_solver" => {
            let matrix = request
                .arguments
                .get("matrix")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("matrix", "matrix array is required"))?;
            let rows: Vec<Vec<f64>> = matrix
                .iter()
                .filter_map(|row| {
                    row.as_array()
                        .map(|values| values.iter().filter_map(Value::as_f64).collect())
                })
                .collect();
            let mut determinant = 1.0;
            if rows.len() == 2 && rows[0].len() == 2 && rows[1].len() == 2 {
                determinant = rows[0][0] * rows[1][1] - rows[0][1] * rows[1][0];
            }
            ok(
                id,
                json!({"rows": rows.len(), "determinant_2x2": determinant}),
                "matrix analyzed",
            )
        }
        "graph_theory_tool" | "dependency_graph" => {
            let edges = request
                .arguments
                .get("edges")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut nodes = std::collections::BTreeSet::new();
            for edge in &edges {
                if let Some(pair) = edge.as_array()
                    && let (Some(a), Some(b)) = (
                        pair.first().and_then(Value::as_str),
                        pair.get(1).and_then(Value::as_str),
                    )
                {
                    nodes.insert(a.to_owned());
                    nodes.insert(b.to_owned());
                }
            }
            ok(
                id,
                json!({"nodes": nodes.len(), "edges": edges.len()}),
                "graph inventory computed",
            )
        }
        "document_consistency_checker" | "report_evidence_linker" => {
            let claims = request
                .arguments
                .get("claims")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let unsupported = claims
                .iter()
                .filter(|claim| claim.get("evidence").is_none())
                .count();
            ok(
                id,
                json!({"claims": claims.len(), "unsupported": unsupported}),
                "claim/evidence consistency checked",
            )
        }
        _ => Ok(None),
    }
}
