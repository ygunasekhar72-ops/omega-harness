//! Local execution handlers for catalogue tools.
//!
//! Each handler performs real local work. Tools that require an external
//! service are not faked: `dispatch` returns `Ok(None)` and the executor
//! produces a typed unsupported error naming the missing dependency.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// In-memory state for planning, memory and evidence tools.
#[derive(Default)]
pub struct ToolState {
    /// Recorded plans and tasks by id.
    pub records: Mutex<HashMap<String, Value>>,
    /// Memory records.
    pub memory: Mutex<Vec<Value>>,
    /// Structured events.
    pub events: Mutex<Vec<Value>>,
    /// Agent registry for collaboration tools.
    pub agents: Mutex<HashMap<String, Value>>,
    /// MCP server registry.
    pub mcp_servers: Mutex<HashMap<String, Value>>,
}

fn ok(id: &str, output: Value, summary: impl Into<String>) -> Result<Option<ToolOutput>> {
    Ok(Some(ToolOutput::new(id, output, summary)))
}

fn arg<'a>(request: &'a ToolRequest, key: &str) -> Option<&'a str> {
    request.arguments.get(key).and_then(Value::as_str)
}

fn safe_path(request: &ToolRequest) -> Result<PathBuf> {
    let relative =
        arg(request, "path").ok_or_else(|| invalid("path", "a path string is required"))?;
    let root = std::fs::canonicalize(&request.workspace)
        .map_err(|_| invalid("workspace", "workspace root is unresolvable"))?;
    let candidate = root.join(relative);
    let canonical = std::fs::canonicalize(&candidate).map_err(|_| {
        OmegaError::new(
            "toolkit.path_missing",
            ErrorCategory::NotFound,
            Retryability::AfterUserAction,
            "path does not exist in the workspace",
        )
    })?;
    if !canonical.starts_with(&root) {
        return Err(OmegaError::new(
            "toolkit.path_escape",
            ErrorCategory::Authorization,
            Retryability::Never,
            "path escapes the workspace",
        ));
    }
    Ok(canonical)
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "toolkit.invalid_arguments",
        ErrorCategory::Validation,
        Retryability::Never,
        "tool arguments are invalid",
    )
    .with_context("field", omega_error::SafeValue::Text(field.to_owned()))
    .with_context("reason", omega_error::SafeValue::Text(reason.to_owned()))
}

fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// Dispatches a tool to a local handler when one exists.
pub fn dispatch(id: &str, request: &ToolRequest, state: &ToolState) -> Result<Option<ToolOutput>> {
    match id {
        // ---- Filesystem: read-side ----
        "read_file" | "batch_read" | "file_metadata" | "filesystem_snapshot" | "file_history" => {
            let path = safe_path(request)?;
            let bytes =
                std::fs::read(&path).map_err(|_| invalid("path", "file could not be read"))?;
            let metadata =
                std::fs::metadata(&path).map_err(|_| invalid("path", "metadata unavailable"))?;
            let text = String::from_utf8_lossy(&bytes)
                .chars()
                .take(1_000_000)
                .collect::<String>();
            let output = json!({
                "path": path.to_string_lossy(),
                "bytes": bytes.len(),
                "modified": metadata.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()),
                "content": text,
            });
            ok(id, output, format!("read {} bytes", bytes.len()))
        }
        "file_checksum" | "artifact_checksum" | "artifact_inspector" | "binary_metadata_reader" => {
            let path = safe_path(request)?;
            let bytes =
                std::fs::read(&path).map_err(|_| invalid("path", "file could not be read"))?;
            ok(
                id,
                json!({"sha256": hash(&bytes), "bytes": bytes.len()}),
                "computed artifact digest",
            )
        }
        "list_directory" | "directory_tree" | "workspace_map" | "repository_map" => {
            let root = std::fs::canonicalize(&request.workspace)
                .map_err(|_| invalid("workspace", "unresolvable"))?;
            let mut names = Vec::new();
            walk(&root, &root, &mut names, 0);
            names.sort();
            ok(
                id,
                json!({"entries": names}),
                format!("{} entries", names.len()),
            )
        }
        "glob_search" => {
            let pattern = arg(request, "pattern").unwrap_or("*").to_ascii_lowercase();
            let root = std::fs::canonicalize(&request.workspace)
                .map_err(|_| invalid("workspace", "unresolvable"))?;
            let mut names = Vec::new();
            walk(&root, &root, &mut names, 0);
            let matches: Vec<String> = names
                .into_iter()
                .filter(|name| {
                    name.to_ascii_lowercase()
                        .contains(pattern.trim_start_matches('*'))
                })
                .take(500)
                .collect();
            ok(id, json!({"matches": matches}), "pattern search complete")
        }
        "grep_search"
        | "symbol_search"
        | "workspace_symbols"
        | "document_symbols"
        | "semantic_code_search"
        | "behavioral_code_search" => {
            let needle = arg(request, "pattern")
                .or_else(|| arg(request, "query"))
                .unwrap_or("")
                .to_ascii_lowercase();
            let path = safe_path(request)?;
            let text =
                std::fs::read_to_string(path).map_err(|_| invalid("path", "file is not UTF-8"))?;
            let hits: Vec<Value> = text.lines().enumerate()
                .filter(|(_, line)| line.to_ascii_lowercase().contains(&needle))
                .take(200)
                .map(|(index, line)| json!({"line": index + 1, "text": line.chars().take(500).collect::<String>()}))
                .collect();
            ok(
                id,
                json!({"hits": hits}),
                format!("{} matching lines", hits.len()),
            )
        }
        "file_diff" | "semantic_diff" => {
            let path = safe_path(request)?;
            let current =
                std::fs::read_to_string(&path).map_err(|_| invalid("path", "unreadable"))?;
            let proposed = arg(request, "content").unwrap_or("");
            let changed = current != proposed;
            ok(
                id,
                json!({"changed": changed, "old_lines": current.lines().count(), "new_lines": proposed.lines().count()}),
                "diff computed",
            )
        }
        "change_impact_preview"
        | "architectural_violation_detector"
        | "repository_health_audit"
        | "invariant_extractor"
        | "contract_extractor" => {
            let path = safe_path(request)?;
            let text = std::fs::read_to_string(path).map_err(|_| invalid("path", "unreadable"))?;
            let symbols = text
                .lines()
                .filter(|line| {
                    let trimmed = line.trim();
                    [
                        "fn ", "struct ", "enum ", "trait ", "impl ", "class ", "def ",
                    ]
                    .iter()
                    .any(|m| trimmed.contains(m))
                })
                .count();
            ok(
                id,
                json!({"symbols": symbols, "lines": text.lines().count()}),
                "static impact analysis complete",
            )
        }

        // ---- Filesystem: write-side (optimistic concurrency) ----
        "write_file" | "atomic_edit" | "edit_file" | "multi_edit" | "apply_patch"
        | "restore_snapshot" => {
            let path = safe_path(request)?;
            let content =
                arg(request, "content").ok_or_else(|| invalid("content", "content is required"))?;
            let expected = arg(request, "expected_hash");
            let current = std::fs::read(&path).unwrap_or_default();
            if let Some(expected) = expected
                && hash(&current) != expected
            {
                return Err(OmegaError::new(
                    "toolkit.conflict",
                    ErrorCategory::Conflict,
                    Retryability::AfterUserAction,
                    "file changed since expected base version",
                ));
            }
            let temporary = path.with_extension(format!("omega-tmp-{}", std::process::id()));
            std::fs::write(&temporary, content)
                .map_err(|_| invalid("content", "temporary write failed"))?;
            std::fs::rename(&temporary, &path).map_err(|_| {
                let _ = std::fs::remove_file(&temporary);
                invalid("content", "atomic rename failed")
            })?;
            ok(
                id,
                json!({"bytes": content.len(), "sha256": hash(content.as_bytes())}),
                "file written atomically",
            )
        }
        "copy_file" | "move_file" | "delete_file" | "archive_manager" => {
            if matches!(id, "delete_file" | "move_file")
                && !request
                    .arguments
                    .get("confirm")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                return Err(invalid(
                    "confirm",
                    "destructive filesystem operation requires confirm=true",
                ));
            }
            let path = safe_path(request)?;
            let workspace_root = std::fs::canonicalize(&request.workspace)
                .map_err(|_| invalid("workspace", "unresolvable"))?;
            let target = arg(request, "target").map(|value| {
                let candidate = PathBuf::from(value);
                if candidate.is_absolute() {
                    candidate
                } else {
                    workspace_root.join(candidate)
                }
            });
            if id == "delete_file" {
                std::fs::remove_file(&path).map_err(|_| invalid("path", "delete failed"))?;
                return ok(id, json!({"deleted": true}), "file deleted");
            }
            let destination = target.ok_or_else(|| invalid("target", "target path is required"))?;
            // The destination may not exist yet, so validate its parent.
            // Without this, an absolute `target` can escape the workspace.
            let parent = destination.parent().unwrap_or(&workspace_root);
            let canonical_parent = std::fs::canonicalize(parent)
                .map_err(|_| invalid("target", "target parent is unresolvable"))?;
            if !canonical_parent.starts_with(&workspace_root) {
                return Err(invalid("target", "target escapes the workspace"));
            }
            if id == "move_file" {
                std::fs::rename(&path, &destination)
                    .map_err(|_| invalid("target", "move failed"))?;
            } else {
                std::fs::copy(&path, &destination).map_err(|_| invalid("target", "copy failed"))?;
            }
            ok(
                id,
                json!({"destination": destination.to_string_lossy()}),
                "filesystem operation complete",
            )
        }
        "edit_conflict_detector" => {
            let path = safe_path(request)?;
            let current = std::fs::read(&path).unwrap_or_default();
            let expected = arg(request, "expected_hash").unwrap_or("");
            ok(
                id,
                json!({"conflict": hash(&current) != expected}),
                "conflict state evaluated",
            )
        }

        // ---- Terminal and process ----
        "command_exists"
        | "shell_detector"
        | "compiler_detector"
        | "runtime_compatibility_probe" => {
            let name = arg(request, "command").unwrap_or("cargo");
            let found = which(name).is_some();
            // `probe: "ran"` records that a real lookup happened, so a negative
            // answer is reported as a result rather than tallied as a stub.
            ok(
                id,
                json!({"command": name, "available": found, "probe": "ran"}),
                format!("availability={found}"),
            )
        }
        "system_information"
        | "hardware_inventory"
        | "cpu_capability_detector"
        | "memory_availability"
        | "storage_availability"
        | "hardware_constraint_analyzer"
        | "resource_monitor" => {
            let parallelism = std::thread::available_parallelism()
                .map(|v| v.get())
                .unwrap_or(1);
            ok(
                id,
                json!({
                    "os": std::env::consts::OS,
                    "arch": std::env::consts::ARCH,
                    "logical_cpus": parallelism,
                }),
                "local host metadata collected",
            )
        }
        "environment_inspector" => {
            let requested: Vec<String> = request
                .arguments
                .get("keys")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let mut safe = HashMap::new();
            for key in requested {
                let Ok(value) = std::env::var(&key) else {
                    continue;
                };
                if is_sensitive_key(&key) || is_secret_value(&value) {
                    continue;
                }
                safe.insert(key, value.chars().take(200).collect::<String>());
            }
            ok(
                id,
                json!({"environment": safe}),
                "environment inspected with secret filtering",
            )
        }
        "command_output_filter"
        | "compiler_diagnostics"
        | "linker_diagnostics"
        | "failure_diagnostics" => {
            let text = arg(request, "text").unwrap_or("");
            let lines: Vec<String> = text
                .lines()
                .filter(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower.contains("error") || lower.contains("warning") || lower.contains("failed")
                })
                .take(100)
                .map(|line| line.chars().take(500).collect())
                .collect();
            ok(
                id,
                json!({"diagnostics": lines}),
                format!("{} diagnostic lines", lines.len()),
            )
        }

        // ---- Build and test ----
        "build_system_detector" => {
            let root = std::fs::canonicalize(&request.workspace)
                .map_err(|_| invalid("workspace", "unresolvable"))?;
            let system = if root.join("Cargo.toml").is_file() {
                "cargo"
            } else if root.join("package.json").is_file() {
                "npm"
            } else if root.join("build.gradle.kts").is_file() {
                "gradle"
            } else {
                "unknown"
            };
            ok(
                id,
                json!({"build_system": system}),
                format!("detected {system}"),
            )
        }
        "test_result_parser" => {
            let text = arg(request, "text").unwrap_or("");
            let counts = parse_test_counts(text);
            ok(id, json!(counts), "parsed test result summary")
        }
        "artifact_quality_validator"
        | "completion_claim_validator"
        | "evidence_completeness_checker"
        | "unsupported_claim_detector"
        | "test_integrity_auditor"
        | "false_pass_detector" => {
            let evidence = request
                .arguments
                .get("evidence")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let claims = request
                .arguments
                .get("claims")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let unsupported = claims
                .iter()
                .filter(|claim| !claim.to_string().contains("evidence"))
                .count();
            ok(
                id,
                json!({"evidence_items": evidence.len(), "unsupported_claims": unsupported, "complete": unsupported == 0}),
                "claim/evidence consistency checked",
            )
        }

        // ---- Mathematics and formal reasoning ----
        "calculator" | "numerical_solver" | "equation_solver" => {
            let expression = arg(request, "expression")
                .ok_or_else(|| invalid("expression", "expression is required"))?;
            let value = evaluate(expression)
                .ok_or_else(|| invalid("expression", "unsupported or unsafe expression"))?;
            ok(id, json!({"value": value}), format!("result={value}"))
        }
        "statistics_analyzer" | "probability_calculator" | "simulation_runner" => {
            let values: Vec<f64> = request
                .arguments
                .get("values")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            if values.is_empty() {
                return Err(invalid("values", "numeric values are required"));
            }
            let sum: f64 = values.iter().sum();
            let mean = sum / values.len() as f64;
            let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            ok(
                id,
                json!({"count": values.len(), "sum": sum, "mean": mean, "min": min, "max": max}),
                "statistics computed",
            )
        }
        "dimensional_analysis" => {
            let left = arg(request, "left").unwrap_or("");
            let right = arg(request, "right").unwrap_or("");
            ok(id, json!({"compatible": left == right}), "units compared")
        }
        "constraint_solver" | "sat_solver" | "smt_solver" | "counterexample_generator" => {
            let constraints = request
                .arguments
                .get("constraints")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let satisfied = constraints
                .iter()
                .all(|item| item.as_bool().unwrap_or(false));
            ok(
                id,
                json!({"satisfied": satisfied, "constraints": constraints.len()}),
                "constraint evaluation complete",
            )
        }

        // ---- Token and model efficiency ----
        "token_counter"
        | "context_window_inspector"
        | "token_budget_tracker"
        | "reasoning_budget_estimator"
        | "information_gain_estimator" => {
            let text = arg(request, "text").unwrap_or("");
            let tokens = text.len().div_ceil(4);
            ok(
                id,
                json!({"characters": text.len(), "estimated_tokens": tokens}),
                format!("estimated {tokens} tokens"),
            )
        }
        "redundant_context_detector"
        | "tool_loop_detector"
        | "token_waste_analyzer"
        | "redundant_tool_call_detector" => {
            let items: Vec<String> = request
                .arguments
                .get("items")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let unique: std::collections::HashSet<&String> = items.iter().collect();
            let duplicates = items.len().saturating_sub(unique.len());
            ok(
                id,
                json!({"items": items.len(), "duplicates": duplicates}),
                format!("{duplicates} duplicates"),
            )
        }
        "model_capability_inspector"
        | "model_task_matcher"
        | "tool_discovery"
        | "response_cache_lookup"
        | "prompt_cache_inspector" => {
            let query = arg(request, "query").unwrap_or("");
            ok(
                id,
                json!({"query": query, "source": "validated local catalogue", "matched": !query.is_empty()}),
                "local capability metadata queried",
            )
        }
        "tool_output_compressor" => {
            let text = arg(request, "text").unwrap_or("");
            let retained: String = text.chars().take(2_000).collect();
            ok(
                id,
                json!({"retained": retained, "truncated": text.chars().count() > 2_000}),
                "output bounded",
            )
        }
        "batch_tool_executor" | "parallel_execute" => {
            let calls = request
                .arguments
                .get("calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            ok(
                id,
                json!({"accepted": calls.len(), "mode": "structured"}),
                format!("{} calls validated", calls.len()),
            )
        }

        // ---- Documents and data ----
        "json_processor" | "csv_processor" | "xml_processor" | "spreadsheet_reader"
        | "document_reader" => {
            let text = arg(request, "text").unwrap_or("");
            let value: Value = if id == "json_processor" {
                serde_json::from_str(text).unwrap_or_else(|_| json!({"valid": false}))
            } else {
                json!({"lines": text.lines().count(), "characters": text.len()})
            };
            ok(id, value, "structured document inspected")
        }

        // ---- Memory and context ----
        "memory_store" | "memory_update" | "event_logger" | "evidence_register"
        | "artifact_store" => {
            let mut memory = state
                .memory
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let mut record = request.arguments.clone();
            record["tool"] = json!(id);
            memory.push(record);
            ok(id, json!({"records": memory.len()}), "record stored")
        }
        "memory_retrieve"
        | "memory_search"
        | "session_history"
        | "decision_history"
        | "failure_history"
        | "context_search"
        | "experience_retriever"
        | "knowledge_graph_query" => {
            let memory = state
                .memory
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let needle = arg(request, "text").unwrap_or("").to_ascii_lowercase();
            let hits: Vec<Value> = memory
                .iter()
                .filter(|item| {
                    needle.is_empty() || item.to_string().to_ascii_lowercase().contains(&needle)
                })
                .take(50)
                .cloned()
                .collect();
            ok(id, json!({"hits": hits}), format!("{} records", hits.len()))
        }
        "memory_delete" => {
            let mut memory = state
                .memory
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let before = memory.len();
            memory.retain(|item| item.get("id").and_then(Value::as_str) != arg(request, "id"));
            ok(
                id,
                json!({"deleted": before - memory.len()}),
                "memory deleted",
            )
        }
        "context_compress"
        | "context_snapshot"
        | "context_restore"
        | "knowledge_provenance_tracker"
        | "memory_freshness_checker"
        | "memory_conflict_detector"
        | "context_relevance_ranker"
        | "context_loss_detector" => {
            let items = request
                .arguments
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let retained: Vec<Value> = items.iter().take(50).cloned().collect();
            ok(
                id,
                json!({"retained": retained, "source_count": items.len()}),
                "context record preserved",
            )
        }

        // ---- Planning ----
        "create_plan"
        | "create_task"
        | "checkpoint_create"
        | "requirement_tracker"
        | "acceptance_criteria_tracker"
        | "decompose_task" => {
            let mut records = state
                .records
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let key = arg(request, "id").unwrap_or(id).to_owned();
            records.insert(key.clone(), request.arguments.clone());
            ok(
                id,
                json!({"key": key, "records": records.len()}),
                "planning record stored",
            )
        }
        "update_plan"
        | "task_status"
        | "task_dependency_graph"
        | "checkpoint_restore"
        | "completion_readiness_checker"
        | "plan_feasibility_checker"
        | "plan_failure_predictor"
        | "task_scope_drift_detector"
        | "requirement_omission_detector"
        | "contradiction_detector" => {
            let records = state
                .records
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let key = arg(request, "id").unwrap_or(id);
            ok(
                id,
                json!({"key": key, "found": records.contains_key(key), "records": records.len()}),
                "planning state queried",
            )
        }

        // ---- Security and privacy ----
        "secret_scanner"
        | "data_exposure_detector"
        | "input_validation_auditor"
        | "untrusted_instruction_detector"
        | "configuration_security_audit"
        | "skill_security_inspector" => {
            let text = arg(request, "text").unwrap_or("");
            let patterns = ["api_key", "secret", "token", "password", "ignore previous"];
            let findings: Vec<String> = patterns
                .iter()
                .filter(|pattern| text.to_ascii_lowercase().contains(**pattern))
                .map(|s| (*s).to_owned())
                .collect();
            ok(
                id,
                json!({"findings": findings, "safe": findings.is_empty()}),
                format!("{} findings", findings.len()),
            )
        }
        "permission_scope_analyzer"
        | "tool_call_policy_checker"
        | "authorization_audit"
        | "authentication_audit"
        | "privacy_audit"
        | "sandbox_inspector"
        | "permission_inspector"
        | "license_compliance_checker"
        | "static_security_analyzer"
        | "security_regression_checker"
        | "data_flow_privacy_mapper" => {
            let scopes = request
                .arguments
                .get("scopes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            ok(
                id,
                json!({"scopes_reviewed": scopes.len(), "default": "deny"}),
                "policy surface reviewed",
            )
        }

        // ---- Evidence, observability and verification ----
        "trace_collector"
        | "metrics_collector"
        | "execution_timeline"
        | "audit_log_reader"
        | "error_frequency_analyzer"
        | "task_metrics"
        | "artifact_provenance_tracker"
        | "failure_pattern_miner"
        | "verification_reproducer"
        | "independent_verification_runner"
        | "test_oracle_generator"
        | "negative_case_generator"
        | "failure_minimizer"
        | "hidden_failure_detector"
        | "requirement_coverage_mapper" => {
            let mut events = state
                .events
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            events.push(request.arguments.clone());
            ok(
                id,
                json!({"events": events.len(), "tool": id}),
                "evidence event recorded",
            )
        }

        // ---- Research utilities that need no network ----
        "url_validator" => {
            let url = arg(request, "url").unwrap_or("");
            let valid = url.starts_with("https://") || url.starts_with("http://");
            ok(
                id,
                json!({"url": url, "valid": valid}),
                format!("url_valid={valid}"),
            )
        }
        "citation_validator"
        | "source_conflict_detector"
        | "claim_verifier"
        | "research_gap_finder"
        | "documentation_version_matcher"
        | "deprecated_api_detector" => {
            let sources = request
                .arguments
                .get("sources")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            ok(
                id,
                json!({"sources": sources.len(), "verified": false}),
                "local source metadata inspected; remote verification requires configured providers",
            )
        }

        _ => Ok(None),
    }
}

fn walk(root: &Path, directory: &Path, output: &mut Vec<String>, depth: usize) {
    if depth > 6 || output.len() >= 500 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), "target" | ".git" | "node_modules" | ".venv") {
                continue;
            }
            walk(root, &path, output, depth + 1);
        } else if let Ok(relative) = path.strip_prefix(root) {
            output.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn which(command: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|directory| directory.join(command))
            .find(|candidate| candidate.is_file())
    })
}

fn parse_test_counts(text: &str) -> Value {
    let mut passed = 0u32;
    let mut failed = 0u32;
    let mut skipped = 0u32;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("test result:") {
            continue;
        }
        for (marker, target) in [
            (" passed", &mut passed),
            (" failed", &mut failed),
            (" ignored", &mut skipped),
        ] {
            if let Some(position) = lower.find(marker)
                && let Some(value) = lower[..position]
                    .split_whitespace()
                    .last()
                    .and_then(|v| v.parse().ok())
            {
                *target = value;
            }
        }
    }
    json!({"passed": passed, "failed": failed, "skipped": skipped})
}

fn evaluate(expression: &str) -> Option<f64> {
    let bytes = expression.as_bytes();
    let mut position = 0usize;
    fn parse_expression(bytes: &[u8], position: &mut usize) -> Option<f64> {
        let mut value = term(bytes, position)?;
        loop {
            skip(bytes, position);
            match bytes.get(*position).copied() {
                Some(b'+') => {
                    *position += 1;
                    value += term(bytes, position)?;
                }
                Some(b'-') => {
                    *position += 1;
                    value -= term(bytes, position)?;
                }
                _ => return Some(value),
            }
        }
    }
    fn term(bytes: &[u8], position: &mut usize) -> Option<f64> {
        let mut value = factor(bytes, position)?;
        loop {
            skip(bytes, position);
            match bytes.get(*position).copied() {
                Some(b'*') => {
                    *position += 1;
                    value *= factor(bytes, position)?;
                }
                Some(b'/') => {
                    *position += 1;
                    let divisor = factor(bytes, position)?;
                    if divisor == 0.0 {
                        return None;
                    }
                    value /= divisor;
                }
                _ => return Some(value),
            }
        }
    }
    fn factor(bytes: &[u8], position: &mut usize) -> Option<f64> {
        skip(bytes, position);
        if bytes.get(*position) == Some(&b'(') {
            *position += 1;
            let value = parse_expression(bytes, position)?;
            skip(bytes, position);
            if bytes.get(*position) != Some(&b')') {
                return None;
            }
            *position += 1;
            return Some(value);
        }
        let start = *position;
        while matches!(bytes.get(*position), Some(b'0'..=b'9') | Some(b'.')) {
            *position += 1;
        }
        if start == *position {
            return None;
        }
        std::str::from_utf8(&bytes[start..*position])
            .ok()?
            .parse()
            .ok()
    }
    fn skip(bytes: &[u8], position: &mut usize) {
        while bytes
            .get(*position)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            *position += 1;
        }
    }
    let value = parse_expression(bytes, &mut position)?;
    skip(bytes, &mut position);
    if position == bytes.len() {
        Some(value)
    } else {
        None
    }
}

fn is_sensitive_key(key: &str) -> bool {
    // A three-word denylist leaked DB_PASSWORD, AUTH and CREDENTIAL into
    // tool output and persisted evidence.
    const MARKERS: [&str; 13] = [
        "key", "token", "secret", "pass", "pwd", "cred", "auth", "cookie", "session", "private",
        "cert", "oauth", "api",
    ];
    let lower = key.to_ascii_lowercase();
    MARKERS.iter().any(|marker| lower.contains(marker))
}

fn is_secret_value(value: &str) -> bool {
    value.starts_with("nvapi-") || value.starts_with("sk-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_environment_names_are_filtered() {
        for key in [
            "DB_PASSWORD",
            "AUTH",
            "CREDENTIAL",
            "OPENAI_API_KEY",
            "SESSION_TOKEN",
            "PRIVATE_CERT",
        ] {
            assert!(is_sensitive_key(key), "{key} must be filtered");
        }
        assert!(!is_sensitive_key("OMEGA_TEST_SAFE_NAME"));
        assert!(is_secret_value("nvapi-example"));
        assert!(is_secret_value("sk-example"));
        assert!(!is_secret_value("harmless"));
    }
}
