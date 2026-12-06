//! Synthetic workloads and measured repository-index scaling.
//!
//! Results are observations on the host that runs them; no hardware-independent
//! guarantee is made.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_repository::{IndexLimits, RepositoryIndex};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

/// Generated workload description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Workload {
    /// Requested logical lines of code.
    pub target_loc: u64,
    /// Files written.
    pub files: u32,
    /// Lines actually written.
    pub written_loc: u64,
    /// Root path.
    pub root: PathBuf,
}

/// Percentile timings in microseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Timings {
    /// Number of measured runs.
    pub iterations: usize,
    /// Median microseconds.
    pub p50_us: u128,
    /// 95th percentile microseconds.
    pub p95_us: u128,
    /// 99th percentile microseconds.
    pub p99_us: u128,
}

/// Complete scale result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScaleResult {
    /// Generated workload.
    pub workload: Workload,
    /// Index timings.
    pub index: Timings,
    /// Files indexed in the measured run.
    pub indexed_files: usize,
    /// Files skipped by limits.
    pub skipped: u32,
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "scale.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "scale workload parameters are invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

/// Generates deterministic synthetic source files up to `target_loc`.
pub fn generate(root: &Path, target_loc: u64, max_files: u32) -> Result<Workload> {
    if target_loc == 0 || max_files == 0 {
        return Err(invalid(
            "target_loc",
            "target and file limit must be positive",
        ));
    }
    std::fs::create_dir_all(root).map_err(|_| invalid("root", "root could not be created"))?;
    let per_file = target_loc.div_ceil(u64::from(max_files)).max(1);
    let mut written = 0u64;
    let mut files = 0u32;
    while written < target_loc && files < max_files {
        let lines = per_file.min(target_loc - written);
        let mut body = String::with_capacity((lines as usize) * 40);
        body.push_str(&format!("// synthetic workload {files}\n"));
        for index in 0..lines {
            body.push_str(&format!(
                "pub fn function_{files}_{index}(x: i64) -> i64 {{ x + {index} }}\n"
            ));
        }
        let path = root.join(format!("module_{files:05}.rs"));
        std::fs::write(&path, body).map_err(|_| invalid("file", "file could not be written"))?;
        written += lines;
        files += 1;
    }
    Ok(Workload {
        target_loc,
        files,
        written_loc: written,
        root: root.to_path_buf(),
    })
}

fn percentile(samples: &mut [u128], fraction: f64) -> u128 {
    samples.sort_unstable();
    let index = ((samples.len().saturating_sub(1)) as f64 * fraction).floor() as usize;
    samples[index.min(samples.len() - 1)]
}

/// Measures repository indexing over a generated workload.
pub fn benchmark(root: &Path, workload: &Workload, iterations: usize) -> Result<ScaleResult> {
    if iterations == 0 {
        return Err(invalid("iterations", "must be greater than zero"));
    }
    let limits = IndexLimits {
        max_files: 10_000,
        max_file_bytes: 4_194_304,
        max_symbols_per_file: 200,
    };
    let mut samples = Vec::new();
    let mut indexed = 0;
    let mut skipped = 0;
    for _ in 0..iterations {
        let started = Instant::now();
        let index = RepositoryIndex::build(root, limits)?;
        samples.push(started.elapsed().as_micros());
        indexed = index.files.len();
        skipped = index.skipped;
    }
    Ok(ScaleResult {
        workload: workload.clone(),
        index: Timings {
            iterations,
            p50_us: percentile(&mut samples, 0.50),
            p95_us: percentile(&mut samples, 0.95),
            p99_us: percentile(&mut samples, 0.99),
        },
        indexed_files: indexed,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_exact_loc_and_benchmarks() {
        let root = std::env::temp_dir().join(format!("omega-scale-{}", std::process::id()));
        let workload = generate(&root, 1_000, 4).expect("generate");
        assert_eq!(workload.written_loc, 1_000);
        assert_eq!(workload.files, 4);
        let result = benchmark(&root, &workload, 2).expect("benchmark");
        assert_eq!(result.index.iterations, 2);
        assert!(result.indexed_files >= 4);
        std::fs::remove_dir_all(&root).expect("cleanup");
    }
}
