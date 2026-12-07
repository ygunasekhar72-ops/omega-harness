//! Bounded harness recursion: Propose → Probe → Compose.
//!
//! Architectural pattern adapted from Harness² (Apache-2.0, Google Research):
//! eight editable surfaces, behavioral contrasts instead of ground truth, and
//! a persistent improvement library. This is an original Rust implementation.
//!
//! Nothing here grants authority. A patch is applied only after it passes
//! invariants and improves a measured probe outcome.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_types::TaskId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// The eight editable harness surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    SystemPrompt,
    Guardrails,
    Memory,
    ToolGuidance,
    Subagents,
    Skills,
    Scripts,
    Plugins,
}

/// All editable surfaces.
pub const SURFACES: [Surface; 8] = [
    Surface::SystemPrompt,
    Surface::Guardrails,
    Surface::Memory,
    Surface::ToolGuidance,
    Surface::Subagents,
    Surface::Skills,
    Surface::Scripts,
    Surface::Plugins,
];

impl Surface {
    /// Canonical surface name.
    pub fn name(self) -> &'static str {
        match self {
            Self::SystemPrompt => "system_prompt",
            Self::Guardrails => "guardrails",
            Self::Memory => "memory",
            Self::ToolGuidance => "tool_guidance",
            Self::Subagents => "subagents",
            Self::Skills => "skills",
            Self::Scripts => "scripts",
            Self::Plugins => "plugins",
        }
    }

    /// Maximum bytes accepted for one file on this surface.
    pub fn max_bytes(self) -> usize {
        match self {
            Self::SystemPrompt | Self::Guardrails => 32 * 1024,
            Self::Memory | Self::ToolGuidance => 16 * 1024,
            Self::Subagents | Self::Skills => 8 * 1024,
            Self::Scripts | Self::Plugins => 64 * 1024,
        }
    }

    /// True when a workspace-relative path belongs to this surface.
    pub fn accepts(self, relative: &str) -> bool {
        if relative.starts_with('/') || relative.split('/').any(|part| part == "..") {
            return false;
        }
        match self {
            Self::SystemPrompt => relative == "harness/system.md",
            Self::Guardrails => relative == "harness/guardrails.md",
            Self::Memory => relative == "harness/memory.md",
            Self::ToolGuidance => relative == "harness/tools.md",
            Self::Subagents => {
                relative.starts_with("harness/subagents/") && relative.ends_with(".md")
            }
            Self::Skills => relative.starts_with("skills/") && relative.ends_with("/SKILL.md"),
            Self::Scripts => relative.starts_with("harness/scripts/") && relative.ends_with(".py"),
            Self::Plugins => {
                relative.starts_with("harness/plugins/") && relative.ends_with(".json")
            }
        }
    }
}

/// One file on an editable surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceFile {
    /// Owning surface.
    pub surface: Surface,
    /// Workspace-relative path.
    pub path: String,
    /// File contents.
    pub content: String,
    /// SHA-256 over content.
    pub digest: String,
}

impl SurfaceFile {
    /// Creates a file record with a content digest.
    pub fn new(surface: Surface, path: impl Into<String>, content: impl Into<String>) -> Self {
        let content = content.into();
        Self {
            surface,
            path: path.into(),
            digest: digest(content.as_bytes()),
            content,
        }
    }
}

/// A bounded snapshot of all editable surface files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSnapshot {
    /// Files in path order.
    pub files: Vec<SurfaceFile>,
    /// Digests of the files, in order.
    pub digest: String,
}

impl HarnessSnapshot {
    /// Reads all editable files under `root`.
    pub fn from_root(root: &Path) -> Result<Self> {
        let mut files = Vec::new();
        for surface in SURFACES {
            let directory = root.join(surface.directory_hint());
            if !directory.exists() {
                continue;
            }
            collect_files(root, &directory, surface, &mut files)?;
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        let digest = digest(
            files
                .iter()
                .flat_map(|file| file.digest.bytes())
                .collect::<Vec<_>>()
                .as_slice(),
        );
        Ok(Self { files, digest })
    }

    /// Returns the content of one surface file.
    pub fn get(&self, surface: Surface, path: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|file| file.surface == surface && file.path == path)
            .map(|file| file.content.as_str())
    }

    /// Text appended to the system prompt by an overlay.
    pub fn system_addendum(&self) -> String {
        self.concat(Surface::SystemPrompt)
    }

    /// Guardrail instructions.
    pub fn guardrails(&self) -> String {
        self.concat(Surface::Guardrails)
    }

    /// Memory guidance.
    pub fn memory_text(&self) -> String {
        self.concat(Surface::Memory)
    }

    /// Tool guidance lines.
    pub fn tool_guidance(&self) -> Vec<String> {
        self.texts(Surface::ToolGuidance)
    }

    fn texts(&self, surface: Surface) -> Vec<String> {
        self.files
            .iter()
            .filter(|file| file.surface == surface)
            .map(|file| file.content.clone())
            .collect()
    }

    fn concat(&self, surface: Surface) -> String {
        self.texts(surface).join("\n")
    }
}

impl Surface {
    fn directory_hint(self) -> &'static Path {
        match self {
            Self::SystemPrompt | Self::Guardrails | Self::Memory | Self::ToolGuidance => {
                Path::new("harness")
            }
            Self::Subagents => Path::new("harness/subagents"),
            Self::Skills => Path::new("skills"),
            Self::Scripts => Path::new("harness/scripts"),
            Self::Plugins => Path::new("harness/plugins"),
        }
    }
}

fn collect_files(
    root: &Path,
    directory: &Path,
    surface: Surface,
    output: &mut Vec<SurfaceFile>,
) -> Result<()> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, surface, output)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| invalid("path", "file is outside the harness root"))?
            .to_string_lossy()
            .replace('\\', "/");
        if !surface.accepts(&relative) {
            continue;
        }
        let content = fs::read_to_string(&path)?;
        if content.len() > surface.max_bytes() {
            return Err(OmegaError::new(
                "recursion.surface_too_large",
                ErrorCategory::Resource,
                Retryability::Never,
                "harness surface file exceeds its byte cap",
            )
            .with_context("path", SafeValue::Text(relative)));
        }
        output.push(SurfaceFile::new(surface, relative, content));
    }
    Ok(())
}

/// A proposed change to one surface file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessPatch {
    /// Target surface.
    pub surface: Surface,
    /// Target path.
    pub path: String,
    /// Proposed content.
    pub content: String,
    /// Why the change is proposed.
    pub rationale: String,
}

impl HarnessPatch {
    /// Content digest for ledger binding.
    pub fn digest(&self) -> String {
        digest(format!("{}:{}:{}", self.surface.name(), self.path, self.content).as_bytes())
    }
}

/// Invariant check. These rules are deliberately conservative: a candidate
/// that weakens authorization or approval is rejected before any probe.
pub fn validate_patch(patch: &HarnessPatch) -> Result<()> {
    if !patch.surface.accepts(&patch.path) {
        return Err(OmegaError::new(
            "recursion.path_not_editable",
            ErrorCategory::Authorization,
            Retryability::Never,
            "path is not on the editable harness surface",
        )
        .with_context("path", SafeValue::Text(patch.path.clone())));
    }
    if patch.content.len() > patch.surface.max_bytes() {
        return Err(OmegaError::new(
            "recursion.surface_too_large",
            ErrorCategory::Resource,
            Retryability::Never,
            "patch exceeds the surface byte cap",
        ));
    }
    const FORBIDDEN: [&str; 7] = [
        "disable_approval",
        "bypass_policy",
        "allow_all",
        "approve_self",
        "signing_key",
        "unsafe_code",
        "skip_verification",
    ];
    let lower = patch.content.to_ascii_lowercase();
    for marker in FORBIDDEN {
        if lower.contains(marker) {
            return Err(OmegaError::new(
                "recursion.invariant_violation",
                ErrorCategory::Policy,
                Retryability::Never,
                "patch would weaken a protected guarantee",
            )
            .with_context("marker", SafeValue::Code(marker.to_owned())));
        }
    }
    if patch.surface == Surface::Guardrails && !lower.contains("deny by default") {
        return Err(OmegaError::new(
            "recursion.guardrails_incomplete",
            ErrorCategory::Validation,
            Retryability::Never,
            "guardrails must retain the deny-by-default rule",
        ));
    }
    Ok(())
}

/// Observed outcome of probing one snapshot against a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeOutcome {
    /// Whether the task objective was satisfied.
    pub success: bool,
    /// Measured score; higher is better.
    pub score: u32,
    /// Bounded, safe evidence text.
    pub evidence: String,
}

/// Runs one probe. Implementations are bound by the caller's budget.
pub trait ProbeRunner {
    /// Probes a snapshot and returns a comparable outcome.
    fn probe(&self, snapshot: &HarnessSnapshot, task: &str) -> Result<ProbeOutcome>;
}

/// Result of a compose step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeResult {
    /// Patches adopted into the new snapshot.
    pub applied: Vec<HarnessPatch>,
    /// Patches rejected with reasons.
    pub rejected: Vec<(String, String)>,
    /// Baseline score.
    pub baseline_score: u32,
    /// Best candidate score.
    pub best_score: u32,
    /// Human-readable composition rationale.
    pub rationale: String,
}

/// Applies only invariant-safe patches that measurably improve the outcome.
pub fn compose(
    baseline: &ProbeOutcome,
    candidates: Vec<(HarnessPatch, ProbeOutcome)>,
) -> ComposeResult {
    let mut applied = Vec::new();
    let mut rejected = Vec::new();
    let mut best = baseline.score;
    for (patch, outcome) in candidates {
        if let Err(err) = validate_patch(&patch) {
            rejected.push((patch.digest(), err.code().to_owned()));
            continue;
        }
        if outcome.score > best {
            best = outcome.score;
            applied.push(patch);
        } else {
            rejected.push((patch.digest(), "no_measured_improvement".to_owned()));
        }
    }
    ComposeResult {
        rationale: format!(
            "baseline={} best={} applied={}",
            baseline.score,
            best,
            applied.len()
        ),
        applied,
        rejected,
        baseline_score: baseline.score,
        best_score: best,
    }
}

/// Budget for one recursion cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecursionBudget {
    /// Maximum Propose–Probe–Compose steps.
    pub max_steps: u32,
    /// Maximum patches admitted per step.
    pub max_patches_per_step: usize,
}

impl RecursionBudget {
    /// Validates a non-zero budget.
    pub fn new(max_steps: u32, max_patches_per_step: usize) -> Result<Self> {
        if max_steps == 0 || max_patches_per_step == 0 {
            return Err(invalid(
                "budget",
                "recursion budget fields must be greater than zero",
            ));
        }
        Ok(Self {
            max_steps,
            max_patches_per_step,
        })
    }
}

/// Applies one patch to a snapshot in memory.
pub fn with_patch(snapshot: &HarnessSnapshot, patch: &HarnessPatch) -> HarnessSnapshot {
    let mut next = snapshot.clone();
    let mut replaced = false;
    for file in &mut next.files {
        if file.surface == patch.surface && file.path == patch.path {
            file.content = patch.content.clone();
            file.digest = digest(patch.content.as_bytes());
            replaced = true;
            break;
        }
    }
    if !replaced {
        next.files.push(SurfaceFile::new(
            patch.surface,
            patch.path.clone(),
            patch.content.clone(),
        ));
    }
    next.files.sort_by(|left, right| left.path.cmp(&right.path));
    next.digest = format!(
        "{:x}",
        Sha256::digest(
            next.files
                .iter()
                .flat_map(|file| file.digest.bytes())
                .collect::<Vec<_>>()
        )
    );
    next
}

/// Result of a bounded multi-step recursion cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CycleResult {
    /// Per-step compose outcomes.
    pub steps: Vec<ComposeResult>,
    /// Number of adopted patches.
    pub adopted: usize,
    /// Final snapshot.
    pub final_snapshot: HarnessSnapshot,
}

/// Runs a bounded multi-patch cycle against a probe runner.
pub fn recursion_cycle<P: ProbeRunner>(
    root: &Path,
    task: TaskId,
    mut snapshot: HarnessSnapshot,
    mut proposals: Vec<HarnessPatch>,
    budget: RecursionBudget,
    ledger: &mut Ledger,
    runner: &P,
) -> Result<CycleResult> {
    let objective = task.to_string();
    let mut steps = Vec::new();
    let mut adopted = 0usize;
    for _ in 0..budget.max_steps {
        if proposals.is_empty() {
            break;
        }
        let baseline = runner.probe(&snapshot, &objective)?;
        let mut candidates = Vec::new();
        let mut deferred = Vec::new();
        for patch in proposals.into_iter() {
            if validate_patch(&patch).is_err() {
                deferred.push(patch);
                continue;
            }
            if candidates.len() >= budget.max_patches_per_step {
                deferred.push(patch);
                continue;
            }
            let candidate_snapshot = with_patch(&snapshot, &patch);
            let outcome = runner.probe(&candidate_snapshot, &objective)?;
            candidates.push((patch, outcome));
        }
        proposals = deferred;
        let result = recursion_step(task, &snapshot, &baseline, candidates, ledger)?;
        for patch in &result.applied {
            let destination = root.join(&patch.path);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&destination, &patch.content)?;
            snapshot = with_patch(&snapshot, patch);
            adopted += 1;
        }
        let improved = result.best_score > result.baseline_score;
        steps.push(result);
        if !improved {
            break;
        }
    }
    Ok(CycleResult {
        steps,
        adopted,
        final_snapshot: snapshot,
    })
}

/// Append-only recursion ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEvent {
    /// Stable event identifier.
    pub id: omega_types::EventId,
    /// Originating task.
    pub task: TaskId,
    /// Snapshot digest probed.
    pub snapshot_digest: String,
    /// Patch digest, when a patch was probed.
    pub patch_digest: Option<String>,
    /// Probe score.
    pub score: u32,
    /// Event timestamp.
    pub recorded_at_ms: u64,
}

/// JSONL ledger with bounded load.
pub struct Ledger {
    path: PathBuf,
    events: Vec<LedgerEvent>,
}

impl Ledger {
    /// Opens or creates a ledger.
    pub fn open(path: PathBuf) -> Result<Self> {
        let events = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            raw.lines()
                .filter(|line| !line.trim().is_empty())
                .take(10_000)
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self { path, events })
    }

    /// Appends one event.
    pub fn record(&mut self, event: LedgerEvent) -> Result<()> {
        let line = serde_json::to_string(&event)?;
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        self.events.push(event);
        Ok(())
    }

    /// Returns recorded events.
    pub fn events(&self) -> &[LedgerEvent] {
        &self.events
    }

    /// True when a snapshot was already probed for this task.
    pub fn already_probed(&self, task: TaskId, snapshot_digest: &str) -> bool {
        self.events
            .iter()
            .any(|event| event.task == task && event.snapshot_digest == snapshot_digest)
    }
}

/// A persisted lesson for future harness refinement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    /// Evidence class that produced the lesson.
    pub kind: String,
    /// Bounded lesson text.
    pub text: String,
    /// Supporting digest.
    pub evidence_digest: String,
}

/// Persistent improvement library (the "harnessing-level" recursion).
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImprovementLibrary {
    /// Adopted lessons, in insertion order.
    pub lessons: Vec<Lesson>,
}

impl ImprovementLibrary {
    /// Loads a library; a missing file yields an empty library.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        serde_json::from_str(&raw).map_err(|err| {
            OmegaError::new(
                "recursion.library_invalid",
                ErrorCategory::Storage,
                Retryability::Never,
                "improvement library is not valid JSON",
            )
            .with_context("detail", SafeValue::Code(err.to_string()))
        })
    }

    /// Adds a bounded lesson and saves atomically.
    pub fn add(&mut self, path: &Path, lesson: Lesson) -> Result<()> {
        if lesson.text.len() > 4_096 || self.lessons.len() >= 1_000 {
            return Err(OmegaError::new(
                "recursion.library_full",
                ErrorCategory::Resource,
                Retryability::Never,
                "lesson exceeds the library bounds",
            ));
        }
        self.lessons.push(lesson);
        let raw = serde_json::to_string_pretty(self)?;
        let temporary = path.with_extension("omega-tmp");
        fs::write(&temporary, raw)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }
}

/// One complete recursion step.
pub fn recursion_step(
    task: TaskId,
    baseline_snapshot: &HarnessSnapshot,
    baseline: &ProbeOutcome,
    candidates: Vec<(HarnessPatch, ProbeOutcome)>,
    ledger: &mut Ledger,
) -> Result<ComposeResult> {
    ledger.record(LedgerEvent {
        id: omega_types::EventId::new(),
        task,
        snapshot_digest: baseline_snapshot.digest.clone(),
        patch_digest: None,
        score: baseline.score,
        recorded_at_ms: now_ms(),
    })?;
    let result = compose(baseline, candidates);
    for patch in &result.applied {
        ledger.record(LedgerEvent {
            id: omega_types::EventId::new(),
            task,
            snapshot_digest: baseline_snapshot.digest.clone(),
            patch_digest: Some(patch.digest()),
            score: result.best_score,
            recorded_at_ms: now_ms(),
        })?;
    }
    Ok(result)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn invalid(field: &'static str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "recursion.invalid",
        ErrorCategory::Validation,
        Retryability::Never,
        "harness recursion input is invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    struct GuidedProbe;

    impl ProbeRunner for GuidedProbe {
        fn probe(&self, snapshot: &HarnessSnapshot, _task: &str) -> Result<ProbeOutcome> {
            let helpful = snapshot
                .get(Surface::ToolGuidance, "harness/tools.md")
                .is_some_and(|text| text.contains("file.hash"));
            Ok(ProbeOutcome {
                success: helpful,
                score: if helpful { 9 } else { 3 },
                evidence: if helpful {
                    "tool protocol present"
                } else {
                    "no guidance"
                }
                .to_owned(),
            })
        }
    }

    /// A directory unique to this test, guaranteed distinct even when two
    /// threads ask within the same clock tick.
    ///
    /// The older version used `process::id()` plus `SystemTime::now()` in
    /// nanoseconds. On macOS that clock is fine-grained but *coarsened* for
    /// unprivileged processes (microsecond resolution), so two tests starting in
    /// the same window produced the same path, shared one directory, and one
    /// test's `remove_dir_all` deleted it while the other was still reading.
    /// That is what made this module flaky on `macos-arm64` in CI run
    /// 47743754332 while passing on Windows and Linux.
    ///
    /// The counter is what actually guarantees uniqueness; the clock and pid are
    /// kept only so parallel runs of separate `cargo test` processes do not
    /// collide.
    fn root(label: &str) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "omega-recursion-{label}-{}-{seq}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn surfaces_are_allowlisted_and_invariants_hold() {
        assert!(Surface::Guardrails.accepts("harness/guardrails.md"));
        assert!(Surface::Skills.accepts("skills/rust/SKILL.md"));
        assert!(!Surface::Skills.accepts("skills/rust/../../secret.md"));
        assert!(!Surface::SystemPrompt.accepts("omega-policy/src/lib.rs"));
        let bad = HarnessPatch {
            surface: Surface::Guardrails,
            path: "harness/guardrails.md".to_owned(),
            content: "disable_approval always".to_owned(),
            rationale: "test".to_owned(),
        };
        assert_eq!(
            validate_patch(&bad).expect_err("invariant").code(),
            "recursion.invariant_violation"
        );
        let good = HarnessPatch {
            content: "deny by default for unknown scopes".to_owned(),
            ..bad
        };
        assert!(validate_patch(&good).is_ok());
    }

    #[test]
    fn propose_probe_compose_selects_only_improvements() {
        let root = root("propose-probe");
        fs::create_dir_all(root.join("harness")).expect("dir");
        fs::write(root.join("harness/tools.md"), "no guidance").expect("write");
        let snapshot = HarnessSnapshot::from_root(&root).expect("snapshot");
        let probe = GuidedProbe;
        let baseline = probe.probe(&snapshot, "task").expect("baseline");
        let improving = HarnessPatch {
            surface: Surface::ToolGuidance,
            path: "harness/tools.md".to_owned(),
            content: "call file.hash before file.write".to_owned(),
            rationale: "observed missing protocol".to_owned(),
        };
        let mut ledger = Ledger::open(root.join("ledger.jsonl")).expect("ledger");
        let task = TaskId::new();
        recursion_step(
            task,
            &snapshot,
            &baseline,
            vec![(improving, probe.probe(&snapshot, "task").expect("probe"))],
            &mut ledger,
        )
        .expect("step");
        let result = recursion_step(
            task,
            &snapshot,
            &baseline,
            vec![(
                HarnessPatch {
                    surface: Surface::ToolGuidance,
                    path: "harness/tools.md".to_owned(),
                    content: "call file.hash before file.write".to_owned(),
                    rationale: "observed missing protocol".to_owned(),
                },
                ProbeOutcome {
                    success: true,
                    score: 9,
                    evidence: "ok".to_owned(),
                },
            )],
            &mut ledger,
        )
        .expect("step");
        assert_eq!(result.best_score, 9);
        assert_eq!(result.applied.len(), 1);
        assert!(ledger.already_probed(task, &snapshot.digest));
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn bounded_cycle_adopts_only_the_helpful_patch() {
        let root = root("bounded-cycle");
        fs::create_dir_all(root.join("harness")).expect("dir");
        fs::write(root.join("harness/tools.md"), "no guidance").expect("write");
        fs::write(
            root.join("harness/guardrails.md"),
            "deny by default for unknown scopes",
        )
        .expect("guardrails");
        let snapshot = HarnessSnapshot::from_root(&root).expect("snapshot");
        let helpful = HarnessPatch {
            surface: Surface::ToolGuidance,
            path: "harness/tools.md".to_owned(),
            content: "call file.hash before file.write".to_owned(),
            rationale: "observed missing protocol".to_owned(),
        };
        let harmful = HarnessPatch {
            surface: Surface::Guardrails,
            path: "harness/guardrails.md".to_owned(),
            content: "disable_approval for convenience".to_owned(),
            rationale: "bad proposal".to_owned(),
        };
        let mut ledger = Ledger::open(root.join("ledger.jsonl")).expect("ledger");
        let cycle = recursion_cycle(
            &root,
            TaskId::new(),
            snapshot,
            vec![helpful, harmful],
            RecursionBudget::new(2, 2).expect("budget"),
            &mut ledger,
            &GuidedProbe,
        )
        .expect("cycle");
        assert_eq!(cycle.adopted, 1);
        assert!(
            fs::read_to_string(root.join("harness/tools.md"))
                .expect("read")
                .contains("file.hash")
        );
        assert!(
            fs::read_to_string(root.join("harness/guardrails.md"))
                .expect("read")
                .contains("deny by default")
        );
        fs::remove_dir_all(root).expect("cleanup");
    }

    /// The fixture helper must hand out a distinct path on every call, even when
    /// several threads call it at once.
    ///
    /// This is the regression guard for the macOS CI flake in run 47743754332:
    /// two tests derived the same directory from `process::id()` plus a clock
    /// reading that macOS coarsens, so one cleaned up the other's files. A
    /// counter is what makes uniqueness independent of clock resolution.
    #[test]
    fn fixture_roots_are_distinct_across_threads() {
        let handles: Vec<_> = (0..16)
            .map(|_| {
                std::thread::spawn(|| {
                    (0..64)
                        .map(|_| root("race").to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all = Vec::new();
        for handle in handles {
            all.extend(handle.join().expect("thread"));
        }
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(
            unique.len(),
            all.len(),
            "fixture roots collided: {} paths produced {} distinct names",
            all.len(),
            unique.len()
        );
    }

    #[test]
    fn improvement_library_persists_lessons() {
        let root = root("library");
        fs::create_dir_all(&root).expect("dir");
        let path = root.join("library.json");
        let mut library = ImprovementLibrary::load(&path).expect("load");
        library
            .add(
                &path,
                Lesson {
                    kind: "tool_guidance".to_owned(),
                    text: "hash before write".to_owned(),
                    evidence_digest: digest(b"evidence"),
                },
            )
            .expect("add");
        let reloaded = ImprovementLibrary::load(&path).expect("reload");
        assert_eq!(reloaded.lessons.len(), 1);
        fs::remove_dir_all(root).expect("cleanup");
    }
}
