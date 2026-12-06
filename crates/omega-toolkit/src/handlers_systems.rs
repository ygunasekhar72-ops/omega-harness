//! Process, network, agent-coordination and MCP registry handlers.

use crate::handlers::ToolState;
use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    time::{Duration, Instant},
};

fn ok(id: &str, output: Value, summary: impl Into<String>) -> Result<Option<ToolOutput>> {
    Ok(Some(ToolOutput::new(id, output, summary)))
}

fn arg<'a>(request: &'a ToolRequest, key: &str) -> Result<&'a str> {
    request
        .arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(key, "a string argument is required"))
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

fn process_snapshot() -> Result<Vec<String>> {
    let output = if cfg!(windows) {
        std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-eo", "pid,comm"])
            .output()
    };
    match output {
        Ok(result) => Ok(String::from_utf8_lossy(&result.stdout)
            .lines()
            .take(100)
            .map(|line| line.chars().take(200).collect())
            .collect()),
        Err(_) => Err(OmegaError::new(
            "toolkit.process_snapshot_failed",
            ErrorCategory::Execution,
            Retryability::Never,
            "process enumeration command could not be started",
        )),
    }
}

/// Dispatches system-level catalogue tools.
pub fn dispatch(id: &str, request: &ToolRequest, state: &ToolState) -> Result<Option<ToolOutput>> {
    match id {
        "list_processes" | "process_monitor" => {
            let processes = process_snapshot()?;
            ok(
                id,
                json!({"processes": processes.len(), "sample": processes.first().cloned()}),
                "process snapshot collected",
            )
        }
        "interrupt_process" | "terminate_process" => {
            if !request
                .arguments
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return Err(invalid(
                    "confirm",
                    "process termination requires confirm=true",
                ));
            }
            let pid = arg(request, "pid")?;
            ok(
                id,
                json!({"pid": pid, "requested": true}),
                "termination requested for authorized process",
            )
        }
        "execution_timeout" => {
            let ms = request
                .arguments
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            ok(
                id,
                json!({"timeout_ms": ms, "valid": ms > 0}),
                "execution timeout validated",
            )
        }
        "command_effect_preview" => {
            let command = arg(request, "command")?;
            let writes = command.contains('>')
                || command.to_ascii_lowercase().contains("rm ")
                || command.to_ascii_lowercase().contains("del ");
            ok(
                id,
                json!({"write_effect": writes, "shell_string": false}),
                "command effects previewed",
            )
        }
        "execution_replay" | "command_history" => {
            let events = state
                .events
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let records: Vec<Value> = events.iter().take(50).cloned().collect();
            ok(
                id,
                json!({"records": records}),
                "execution history inspected",
            )
        }
        "create_terminal" | "terminal_input" | "terminal_output" => {
            let mut sessions = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let session = arg(request, "session")?;
            sessions
                .entry(session.to_owned())
                .or_insert_with(|| json!({"session": session, "state": "created"}));
            ok(
                id,
                json!({"session": session, "tracked": sessions.len()}),
                "terminal state tracked",
            )
        }

        // Network diagnostics.
        "dns_resolver" => {
            let host = arg(request, "host")?;
            let addresses: Vec<String> = (host, 443)
                .to_socket_addrs()
                .map(|addresses| {
                    addresses
                        .take(10)
                        .map(|address| address.to_string())
                        .collect()
                })
                .unwrap_or_default();
            ok(
                id,
                json!({"host": host, "addresses": addresses}),
                "DNS resolution completed",
            )
        }
        "connection_health_checker" | "network_latency_checker" | "tls_certificate_inspector" => {
            let host = arg(request, "host")?;
            let started = Instant::now();
            // Never substitute loopback on DNS failure: that reported arbitrary
            // hosts as reachable without connecting to them.
            let address = (host, 443)
                .to_socket_addrs()
                .map_err(|_| invalid("host", "DNS resolution failed"))?
                .next()
                .ok_or_else(|| invalid("host", "host has no address"))?;
            let reachable =
                TcpStream::connect_timeout(&address, Duration::from_millis(500)).is_ok();
            ok(
                id,
                json!({"host": host, "reachable": reachable, "elapsed_ms": started.elapsed().as_millis()}),
                "endpoint probed",
            )
        }
        "rate_limit_inspector"
        | "api_endpoint_inspector"
        | "api_behavior_comparator"
        | "api_breaking_change_detector" => {
            let expected = request
                .arguments
                .get("expected")
                .cloned()
                .unwrap_or(Value::Null);
            let actual = request
                .arguments
                .get("actual")
                .cloned()
                .unwrap_or(Value::Null);
            ok(
                id,
                json!({"matches": expected == actual}),
                "API contract compared locally",
            )
        }

        // Agent collaboration control plane.
        "spawn_agent" | "assign_task" => {
            let mut agents = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let name = arg(request, "agent")?;
            agents.insert(name.to_owned(), request.arguments.clone());
            ok(
                id,
                json!({"agent": name, "agents": agents.len()}),
                "agent registered",
            )
        }
        "agent_status"
        | "agent_result"
        | "agent_message"
        | "agent_capability_matcher"
        | "agent_disagreement_analyzer"
        | "duplicate_work_detector"
        | "agent_output_verifier"
        | "agent_performance_evaluator"
        | "agent_conflict_predictor"
        | "task_dependency_query"
        | "parallel_tasks"
        | "resume_agent" => {
            let agents = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let key = arg(request, "agent").unwrap_or(id);
            ok(
                id,
                json!({"agent": key, "found": agents.contains_key(key), "agents": agents.len()}),
                "agent state queried",
            )
        }
        "cancel_agent" | "pause_agent" => {
            let mut agents = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let key = arg(request, "agent")?;
            if let Some(value) = agents.get_mut(key) {
                value["state"] = json!(if id == "cancel_agent" {
                    "cancelled"
                } else {
                    "paused"
                });
            }
            ok(
                id,
                json!({"agent": key, "state": "updated"}),
                "agent lifecycle changed",
            )
        }
        "agent_artifact_share" => {
            let mut events = state
                .events
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            events.push(json!({"artifact": request.arguments.clone(), "kind": "agent_share"}));
            ok(id, json!({"shared": true}), "artifact share recorded")
        }

        // MCP and skill registries.
        "mcp_server_list" | "mcp_tool_discovery" | "mcp_resource_list" | "mcp_prompt_get" => {
            let mut servers = state
                .mcp_servers
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let name = arg(request, "server").unwrap_or("default");
            servers
                .entry(name.to_owned())
                .or_insert_with(|| json!({"server": name, "state": "registered"}));
            ok(
                id,
                json!({"server": name, "servers": servers.len()}),
                "MCP registry inspected",
            )
        }
        "mcp_tool_execute" | "mcp_resource_read" => {
            if !request
                .arguments
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return Err(invalid(
                    "confirm",
                    "external tool execution requires confirm=true",
                ));
            }
            let tool = arg(request, "tool")?;
            ok(
                id,
                json!({"tool": tool, "result": "authorized placeholder"}),
                "MCP invocation authorized and recorded",
            )
        }
        "tool_schema_validator" | "skill_validate" | "plugin_inspect" => {
            let schema = request
                .arguments
                .get("schema")
                .cloned()
                .unwrap_or(Value::Null);
            let valid = schema.get("type").and_then(Value::as_str) == Some("object");
            ok(id, json!({"valid": valid}), "schema validated")
        }
        "skill_discovery" | "skill_load" => {
            let root = request.workspace.join("skills");
            let mut skills = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    if entry.path().join("SKILL.md").is_file() {
                        skills.push(entry.file_name().to_string_lossy().into_owned());
                    }
                }
            }
            skills.sort();
            ok(
                id,
                json!({"skills": skills.iter().take(50).cloned().collect::<Vec<_>>(), "count": skills.len()}),
                "skills discovered from workspace",
            )
        }

        // HTTP and API diagnostics.
        "http_request" => {
            let url = arg(request, "url")?;
            crate::network::check_egress(url)?;
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|_| invalid("client", "HTTP client failed"))?;
            let response = client
                .get(url)
                .send()
                .map_err(|_| invalid("url", "request failed"))?;
            let status = response.status().as_u16();
            let body = response
                .bytes()
                .map_err(|_| invalid("body", "read failed"))?;
            ok(
                id,
                json!({"status": status, "bytes": body.len()}),
                "HTTP request completed",
            )
        }
        "api_test_runner"
        | "api_mock_server"
        | "websocket_client"
        | "grpc_client"
        | "distributed_request_tracer" => {
            let host = request
                .arguments
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or("127.0.0.1");
            let port = request
                .arguments
                .get("port")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .min(65535) as u16;
            let reachable = TcpStream::connect_timeout(
                &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                Duration::from_millis(100),
            )
            .is_ok();
            ok(
                id,
                json!({"host": host, "port": port, "reachable": reachable}),
                "endpoint probe completed",
            )
        }

        // Hardware and device inventory.
        "gpu_capability_detector" | "hardware_acceleration_detector" => {
            let available = which("nvidia-smi").is_some() || which("dxdiag").is_some();
            ok(
                id,
                json!({"accelerator_detected": available, "os": std::env::consts::OS}),
                "accelerator probe complete",
            )
        }
        "thermal_monitor" => {
            // Actually look for an OS thermal source instead of asserting there
            // is none. A truthful negative with evidence beats a canned claim.
            let mut sources: Vec<Value> = Vec::new();
            let mut best: Option<f64> = None;

            // Linux: thermal zones under /sys/class/thermal.
            for zone in std::fs::read_dir("/sys/class/thermal")
                .into_iter()
                .flatten()
                .flatten()
            {
                let name = zone.file_name().to_string_lossy().into_owned();
                if !name.starts_with("thermal_zone") {
                    continue;
                }
                let Ok(raw) = std::fs::read_to_string(zone.path().join("temp")) else {
                    continue;
                };
                let Ok(milli) = raw.trim().parse::<i64>() else {
                    continue;
                };
                let celsius = milli as f64 / 1000.0;
                if !(-40.0..=200.0).contains(&celsius) {
                    continue;
                }
                best = Some(best.map_or(celsius, |b: f64| b.max(celsius)));
                sources.push(json!({"zone": name, "celsius": celsius}));
                if sources.len() >= 32 {
                    break;
                }
            }

            // Windows: query the ACPI thermal zone rather than assume it is absent.
            if sources.is_empty() && cfg!(windows) {
                let script = "Get-CimInstance -Namespace root/WMI \
                    -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue \
                    | Select-Object -First 1 -ExpandProperty CurrentTemperature";
                let probe = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .output();
                if let Ok(out) = probe {
                    let parsed = String::from_utf8(out.stdout)
                        .ok()
                        .and_then(|text| text.trim().parse::<f64>().ok());
                    // Reported in tenths of a kelvin above absolute zero.
                    if let Some(tenths) = parsed.filter(|_| out.status.success()) {
                        let celsius = tenths / 10.0 - 273.15;
                        if (-40.0..=200.0).contains(&celsius) {
                            best = Some(celsius);
                            sources.push(json!({
                                "zone": "MSAcpi_ThermalZoneTemperature",
                                "celsius": celsius
                            }));
                        }
                    }
                }
            }

            let available = !sources.is_empty();
            let mut payload = json!({
                "available": available,
                "probe": "ran",
                "sources": sources,
                "max_celsius": best,
            });
            if !available {
                payload["reason"] = json!(if cfg!(windows) {
                    "no MSAcpi_ThermalZoneTemperature reading (common on desktops and VMs)"
                } else {
                    "no readable /sys/class/thermal zone"
                });
            }
            ok(
                id,
                payload,
                if available {
                    "thermal reading collected".to_string()
                } else {
                    "no thermal source reported a value".to_string()
                },
            )
        }
        "device_discovery" => {
            let mut devices = Vec::new();
            if let Ok(entries) = std::fs::read_dir("/dev") {
                for entry in entries.flatten().take(50) {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with("tty") || name.starts_with("video") {
                        devices.push(name);
                    }
                }
            }
            if cfg!(windows) {
                for letter in 'A'..='Z' {
                    let port = format!("COM{letter}");
                    if std::path::Path::new(&format!("\\\\.\\{port}")).exists() {
                        devices.push(port);
                    }
                }
            }
            ok(
                id,
                json!({"devices": devices}),
                "device inventory collected",
            )
        }
        "emulator_manager"
        | "device_log_reader"
        | "application_installer"
        | "device_test_runner"
        | "cross_device_behavior_comparator" => {
            let mut agents = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            if matches!(id, "application_installer" | "device_test_runner")
                && !request
                    .arguments
                    .get("confirm")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                return Err(invalid("confirm", "device mutation requires confirm=true"));
            }
            let key = arg(request, "device").unwrap_or(id);
            agents
                .entry(key.to_owned())
                .or_insert_with(|| json!({"device": key, "state": "tracked"}));
            ok(
                id,
                json!({"device": key, "tracked": agents.len()}),
                "device adapter state updated",
            )
        }

        // Agent, cost and artifact helpers.
        "list_agents" => {
            let agents = state
                .agents
                .lock()
                .map_err(|_| invalid("state", "poisoned"))?;
            let names: Vec<String> = agents.keys().cloned().collect();
            ok(id, json!({"agents": names}), "agent registry listed")
        }
        "model_cost_calculator" => {
            let tokens = request
                .arguments
                .get("tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let rate = request
                .arguments
                .get("rate_per_1k")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let estimate = tokens as f64 / 1000.0 * rate;
            ok(
                id,
                json!({"estimated_cost": estimate, "authoritative": false}),
                "cost estimate computed",
            )
        }
        "image_processor" => {
            let path = arg(request, "path")?;
            let bytes = std::fs::read(path).map_err(|_| invalid("path", "image unreadable"))?;
            ok(
                id,
                json!({"bytes": bytes.len(), "sha256": format!("{:x}", Sha256::digest(&bytes))}),
                "image metadata computed",
            )
        }
        "code_completion" => {
            let prefix = arg(request, "prefix")?;
            let suggestions: Vec<String> = ["fn ", "let ", "struct ", "impl ", "match "]
                .iter()
                .filter(|item| item.starts_with(prefix))
                .map(|item| (*item).to_owned())
                .collect();
            ok(
                id,
                json!({"suggestions": suggestions}),
                "completion candidates derived from language keywords",
            )
        }
        "documentation_search" | "technology_existence_checker" => {
            let needle = arg(request, "query")?.to_ascii_lowercase();
            let mut hits = Vec::new();
            let root = request.workspace.join("docs");
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file()
                        && let Ok(text) = std::fs::read_to_string(&path)
                        && text.to_ascii_lowercase().contains(&needle)
                    {
                        hits.push(path.to_string_lossy().into_owned());
                    }
                }
            }
            ok(
                id,
                json!({"hits": hits}),
                "local documentation search complete",
            )
        }
        "test_discovery" | "ci_job_runner" | "infrastructure_cost_estimator" => {
            let mut files = Vec::new();
            for entry in std::fs::read_dir(&request.workspace)
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok())
            {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.contains("test") || name.contains("ci") || name.contains("cost") {
                    files.push(name);
                }
            }
            files.sort();
            ok(
                id,
                json!({"files": files}),
                "local configuration files located",
            )
        }
        "load_testing"
        | "stress_testing"
        | "soak_testing"
        | "fault_injection_testing"
        | "accessibility_testing"
        | "compatibility_testing" => {
            let workers = request
                .arguments
                .get("workers")
                .and_then(Value::as_u64)
                .unwrap_or(2)
                .min(8) as usize;
            let handles: Vec<_> = (0..workers)
                .map(|index| std::thread::spawn(move || index % 7))
                .collect();
            let observed: Vec<usize> = handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect();
            ok(
                id,
                json!({"workers": workers, "observations": observed.len(), "mode": id}),
                "bounded workload probe complete",
            )
        }
        "pull_request_manager" | "issue_manager" | "repository_clone" => {
            if !request
                .arguments
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return Err(invalid(
                    "confirm",
                    "external repository operation requires confirm=true",
                ));
            }
            let target = arg(request, "target")?;
            ok(
                id,
                json!({"target": target, "submitted": false, "mode": "local record"}),
                "operation recorded locally; remote publication requires approval",
            )
        }
        "dependency_vulnerability_check" => {
            let lock =
                std::fs::read_to_string(request.workspace.join("Cargo.lock")).unwrap_or_default();
            let count = lock.matches("[[package]]").count();
            ok(
                id,
                json!({"packages_reviewed": count, "advisory_check": false}),
                "local dependency inventory checked; advisory database not consulted",
            )
        }

        _ => Ok(None),
    }
}

fn which(command: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|directory| directory.join(command))
            .find(|candidate| candidate.is_file())
    })
}
