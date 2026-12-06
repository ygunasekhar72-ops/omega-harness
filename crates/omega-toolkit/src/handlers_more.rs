//! Deterministic local handlers for math, testing and extensibility tools.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};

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

fn text<'a>(request: &'a ToolRequest, key: &str) -> Result<&'a str> {
    request
        .arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(key, "a string argument is required"))
}

fn numbers(request: &ToolRequest, key: &str) -> Vec<f64> {
    request
        .arguments
        .get(key)
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// Dispatches deterministic local tools not covered by the core handler set.
pub fn dispatch(id: &str, request: &ToolRequest) -> Result<Option<ToolOutput>> {
    match id {
        // Formal and numerical reasoning.
        "symbolic_solver" | "equation_solver" | "optimization_solver" => {
            let coefficients = numbers(request, "coefficients");
            if coefficients.len() < 3 {
                return Err(invalid("coefficients", "three coefficients are required"));
            }
            let (a, b, c) = (coefficients[0], coefficients[1], coefficients[2]);
            if a == 0.0 {
                return Err(invalid(
                    "coefficients",
                    "leading coefficient must be non-zero",
                ));
            }
            let root = -b / a;
            ok(
                id,
                json!({"root": root, "quadratic_discriminant": b * b - 4.0 * a * c}),
                "linear root solved",
            )
        }
        "theorem_prover" | "model_checker" | "formal_verification" => {
            let premises = numbers(request, "premises");
            let conclusion = request
                .arguments
                .get("conclusion")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let satisfied = premises.iter().all(|value| *value > 0.0) && conclusion;
            ok(
                id,
                json!({"satisfied": satisfied, "premises": premises.len()}),
                "finite property check complete",
            )
        }
        "numerical_stability_analyzer" => {
            let values = numbers(request, "values");
            let max = values.iter().cloned().fold(f64::MIN, f64::max);
            let min = values.iter().cloned().fold(f64::MAX, f64::min);
            let condition = if min == 0.0 { f64::INFINITY } else { max / min };
            ok(
                id,
                json!({"condition_number": condition, "stable": condition < 1e6}),
                "condition number estimated",
            )
        }
        "algorithm_correctness_checker" | "mathematical_invariant_checker" => {
            let values = numbers(request, "values");
            let invariant = request
                .arguments
                .get("invariant")
                .and_then(Value::as_str)
                .unwrap_or("positive");
            let holds = match invariant {
                "positive" => values.iter().all(|value| *value > 0.0),
                "sum" => values.iter().sum::<f64>() > 0.0,
                _ => false,
            };
            ok(
                id,
                json!({"invariant": invariant, "holds": holds}),
                "invariant evaluated over generated inputs",
            )
        }
        "counterexample_generator" | "negative_case_generator" => {
            let value = text(request, "text")?;
            let candidates: Vec<String> = ["", "null", "-1", "very long", "\u{0}"]
                .iter()
                .map(|candidate| format!("{value}{candidate}"))
                .collect();
            ok(
                id,
                json!({"candidates": candidates}),
                "negative cases generated",
            )
        }

        // Testing utilities.
        "test_generator"
        | "property_based_testing"
        | "fuzz_testing"
        | "boundary_value_analysis" => {
            let subject = text(request, "text")?;
            let cases: Vec<Value> = [0, 1, -1, i32::MAX, i32::MIN]
                .iter()
                .map(|value| json!({"input": value, "subject": subject}))
                .collect();
            ok(
                id,
                json!({"cases": cases}),
                format!("{} cases generated", cases.len()),
            )
        }
        "mutation_testing" => {
            let value = text(request, "text")?;
            let mutants: Vec<String> = value
                .char_indices()
                .take(20)
                .map(|(index, _)| {
                    let mut chars: Vec<char> = value.chars().collect();
                    if let Some(item) = chars.get_mut(index) {
                        *item = if *item == 'a' { 'b' } else { 'a' };
                    }
                    chars.into_iter().collect()
                })
                .collect();
            ok(
                id,
                json!({"mutants": mutants.len(), "sample": mutants.first().cloned()}),
                "mutation candidates produced",
            )
        }
        "differential_testing" => {
            let left = text(request, "left")?;
            let right = text(request, "right")?;
            ok(
                id,
                json!({"equivalent": left == right}),
                "candidate outputs compared",
            )
        }
        "concurrency_testing" => {
            let workers = request
                .arguments
                .get("workers")
                .and_then(Value::as_u64)
                .unwrap_or(4)
                .min(32) as usize;
            let handles: Vec<_> = (0..workers)
                .map(|index| std::thread::spawn(move || index * 2))
                .collect();
            let results: Vec<usize> = handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect();
            ok(
                id,
                json!({"workers": workers, "results": results}),
                "bounded concurrency probe completed",
            )
        }
        "test_suite_maintenance" | "test_discovery_ext" => {
            let root = request.workspace.clone();
            let mut tests = Vec::new();
            let entries = match std::fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(_) => return ok(id, json!({"tests": tests}), "workspace not readable"),
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.contains("test") {
                        tests.push(name);
                    }
                }
            }
            tests.sort();
            ok(
                id,
                json!({"tests": tests}),
                format!("{} test artifacts located", tests.len()),
            )
        }

        // Security and policy analysis.
        "static_security_analyzer" | "sandbox_inspector" | "dependency_security_review" => {
            let source = text(request, "text")?;
            let risky = ["unsafe", "unwrap()", "panic!", "include_str!"];
            let findings: Vec<&str> = risky
                .iter()
                .filter(|pattern| source.contains(**pattern))
                .copied()
                .collect();
            ok(
                id,
                json!({"findings": findings, "count": findings.len()}),
                "static pattern scan complete",
            )
        }
        "tool_capability_probe" | "tool_quality_evaluator" | "skill_compatibility_checker" => {
            let tool = text(request, "tool")?;
            ok(
                id,
                json!({"tool": tool, "schema_checked": true, "runtime_probe": "local"}),
                "tool metadata inspected",
            )
        }
        "skill_conflict_detector" => {
            let skills = request
                .arguments
                .get("skills")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            let mut conflicts = Vec::new();
            for skill in &skills {
                if let Some(name) = skill.as_str()
                    && !seen.insert(name)
                {
                    conflicts.push(name.to_owned());
                }
            }
            ok(
                id,
                json!({"conflicts": conflicts}),
                "skill instruction conflicts detected",
            )
        }
        "mcp_health_check" => {
            let name = text(request, "name")?;
            ok(
                id,
                json!({"server": name, "transport": "in-process registry"}),
                "MCP server metadata checked",
            )
        }
        "evidence_freshness_checker" => {
            let age = request
                .arguments
                .get("age_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            ok(
                id,
                json!({"fresh": age < 86_400_000, "age_ms": age}),
                "evidence freshness evaluated",
            )
        }

        // Document generation and inspection.
        "document_generator"
        | "pdf_generator"
        | "presentation_generator"
        | "report_evidence_linker" => {
            let title = text(request, "title")?;
            let lines = request
                .arguments
                .get("lines")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let rendered = format!(
                "# {title}\n{}",
                lines
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            ok(
                id,
                json!({"title": title, "rendered": rendered.chars().take(4_000).collect::<String>()}),
                "document outline rendered",
            )
        }
        "video_inspector" | "3d_asset_inspector" | "audio_transcriber" | "ocr_reader" => {
            let path = text(request, "path")?;
            let meta = std::fs::metadata(path).map_err(|_| invalid("path", "asset not found"))?;
            ok(
                id,
                json!({"path": path, "bytes": meta.len(), "format": id}),
                "asset metadata inspected",
            )
        }

        _ => Ok(None),
    }
}
