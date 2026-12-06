//! Reproducible local benchmarks. Results are observations on this host only.

use omega_agent::tools::ToolRegistry;
use omega_capabilities::{
    CapabilityCategory, CapabilityDescriptor, CapabilityRegistry, DiscoveryQuery,
};
use omega_context::{ContextAssembler, ContextFragment, SourcePriority};
use omega_policy::{AuthorizationRequest, Origin, PermissionScope, Policy, PolicyFile};
use omega_repository::{IndexLimits, RepositoryIndex};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Percentile timing summary in microseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Timing {
    /// Benchmark name.
    name: &'static str,
    /// Number of measured iterations.
    iterations: usize,
    /// Median microseconds.
    p50_us: u128,
    /// 95th percentile microseconds.
    p95_us: u128,
    /// 99th percentile microseconds.
    p99_us: u128,
}

/// Host metadata accompanying results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Host {
    /// Requested profile label.
    profile: String,
    /// Operating system.
    os: &'static str,
    /// CPU architecture.
    arch: &'static str,
    /// Logical parallelism reported by Rust.
    parallelism: usize,
}

fn percentile(samples: &mut [u128], fraction: f64) -> u128 {
    samples.sort_unstable();
    let index = ((samples.len().saturating_sub(1)) as f64 * fraction).floor() as usize;
    samples[index.min(samples.len() - 1)]
}

fn measure<F: FnMut()>(name: &'static str, iterations: usize, mut work: F) -> Timing {
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let started = Instant::now();
        work();
        samples.push(started.elapsed().as_micros());
    }
    Timing {
        name,
        iterations,
        p50_us: percentile(&mut samples, 0.50),
        p95_us: percentile(&mut samples, 0.95),
        p99_us: percentile(&mut samples, 0.99),
    }
}

fn capability_benchmark() -> Timing {
    let mut registry = CapabilityRegistry::new();
    for index in 0..200 {
        let mut descriptor = CapabilityDescriptor::new(
            omega_types::CapabilityId::new(),
            format!("tool-{index}"),
            format!("tool number {index}"),
            CapabilityCategory::Tool,
        );
        descriptor.keywords = vec![format!("keyword-{index}"), "tool".to_owned()];
        registry.register(descriptor);
    }
    let query = DiscoveryQuery {
        text: Some("tool-1".to_owned()),
        limit: 10,
        ..Default::default()
    };
    measure("capability_discover", 200, || {
        let _ = registry.discover(&query);
    })
}

fn context_benchmark() -> Timing {
    let assembler = ContextAssembler::new(8_192).expect("budget");
    let fragments: Vec<ContextFragment> = (0..100)
        .map(|index| {
            ContextFragment::new(
                SourcePriority::Code,
                format!("file-{index}.rs"),
                format!("fn symbol_{index}() {{}}").repeat(8),
                true,
            )
        })
        .collect();
    measure("context_assemble", 200, || {
        let _ = assembler.assemble(fragments.clone());
    })
}

fn repository_benchmark(root: &Path) -> Timing {
    measure("repository_index", 10, || {
        let _ = RepositoryIndex::build(root, IndexLimits::default());
    })
}

fn tool_benchmark(root: &Path) -> Timing {
    let registry = ToolRegistry::new(root, 65_536).expect("registry");
    let policy = Policy::from_file(&PolicyFile {
        version: 1,
        allowed_workspace_roots: vec![root.to_string_lossy().into_owned()],
        allowed_tool_ids: vec!["file.read".to_owned()],
        allow_agent_requests: true,
        ..Default::default()
    })
    .expect("policy");
    let absolute = root.join("crates/omega-bench/Cargo.toml");
    let request = AuthorizationRequest::new(
        omega_types::OperationId::new(),
        Origin::Agent,
        PermissionScope::WorkspaceRead,
        format!("file.read\u{1f}{}", absolute.display()),
    );
    let permit = policy.issue_tool_permit(&request).expect("permit");
    measure("tool_read", 200, || {
        let _ = registry.execute(
            "file.read",
            &serde_json::json!({"path": "crates/omega-bench/Cargo.toml"}),
            &permit,
        );
    })
}

fn main() {
    let profile = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "standard".to_owned());
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let host = Host {
        profile,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        parallelism: std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1),
    };
    let results = vec![
        capability_benchmark(),
        context_benchmark(),
        repository_benchmark(&root),
        tool_benchmark(&root),
    ];
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "host": host,
            "results": results,
            "note": "Observations on this host only; not a cross-platform guarantee."
        }))
        .expect("serialize")
    );
}
