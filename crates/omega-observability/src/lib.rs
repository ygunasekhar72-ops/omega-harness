//! Bounded, evidence-bearing health checks. Never logs or returns secrets.

use omega_catalogue::Catalogue;
use omega_storage::Database;
use serde::Serialize;
use std::{
    fs,
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Severity of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// The checked subsystem worked.
    Healthy,
    /// The subsystem works with a disclosed limitation.
    Degraded,
    /// The check failed; the reason is safe diagnostic text.
    Unhealthy,
}

/// One bounded health observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthCheck {
    /// Stable check name.
    pub name: &'static str,
    /// Observed status.
    pub status: HealthStatus,
    /// Safe detail; never contains a credential value.
    pub detail: String,
}

/// A complete status snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthSnapshot {
    /// Wall-clock timestamp in milliseconds.
    pub checked_at_ms: u128,
    /// Worst status across all checks.
    pub overall: HealthStatus,
    /// Individual checks.
    pub checks: Vec<HealthCheck>,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn check(name: &'static str, status: HealthStatus, detail: impl Into<String>) -> HealthCheck {
    HealthCheck {
        name,
        status,
        detail: detail.into(),
    }
}

/// Runs all health checks against a project root.
///
/// `credential_env` is only checked for presence; its value is never read
/// into a snapshot, log, or error.
pub fn check_health(root: &Path, credential_env: &str) -> HealthSnapshot {
    let mut checks = Vec::new();

    checks.push(match fs::metadata(root) {
        Ok(_) => check(
            "workspace",
            HealthStatus::Healthy,
            "project root is accessible",
        ),
        Err(_) => check(
            "workspace",
            HealthStatus::Unhealthy,
            "project root is not accessible",
        ),
    });

    checks.push(
        match Catalogue::load(&root.join("config").join("catalogue")) {
            Ok(catalogue) => {
                let tools = catalogue.tools().len();
                let skills = catalogue.skills().len();
                if tools > 0 && skills > 0 {
                    check(
                        "catalogue",
                        HealthStatus::Healthy,
                        format!("tools={tools} skills={skills}"),
                    )
                } else {
                    check(
                        "catalogue",
                        HealthStatus::Unhealthy,
                        "catalogue loaded but empty",
                    )
                }
            }
            Err(err) => check(
                "catalogue",
                HealthStatus::Unhealthy,
                format!("catalogue load failed: {}", err.code()),
            ),
        },
    );

    let temp_db = std::env::temp_dir().join(format!(
        "omega-health-{}-{}.db",
        std::process::id(),
        now_ms()
    ));
    checks.push(
        match Database::open(&temp_db).and_then(|mut db| db.migrate()) {
            Ok(()) => {
                let _ = fs::remove_file(&temp_db);
                check(
                    "storage",
                    HealthStatus::Healthy,
                    "schema migrated in scratch db",
                )
            }
            Err(err) => {
                let _ = fs::remove_file(&temp_db);
                check(
                    "storage",
                    HealthStatus::Unhealthy,
                    format!("migration failed: {}", err.code()),
                )
            }
        },
    );

    checks.push(if std::env::var_os(credential_env).is_some() {
        check(
            "credential",
            HealthStatus::Healthy,
            format!("{credential_env} is set (value not read)"),
        )
    } else {
        check(
            "credential",
            HealthStatus::Degraded,
            format!("{credential_env} is not set; live checks unavailable"),
        )
    });

    let overall = if checks
        .iter()
        .any(|item| item.status == HealthStatus::Unhealthy)
    {
        HealthStatus::Unhealthy
    } else if checks
        .iter()
        .any(|item| item.status == HealthStatus::Degraded)
    {
        HealthStatus::Degraded
    } else {
        HealthStatus::Healthy
    };

    HealthSnapshot {
        checked_at_ms: now_ms(),
        overall,
        checks,
    }
}

/// Bounded history of recent snapshots.
pub struct HealthLog {
    snapshots: Mutex<Vec<HealthSnapshot>>,
    limit: usize,
}

impl HealthLog {
    /// Creates a log retaining at most `limit` snapshots.
    pub fn new(limit: usize) -> Self {
        Self {
            snapshots: Mutex::new(Vec::new()),
            limit: limit.max(1),
        }
    }

    /// Appends a snapshot and evicts the oldest entry when full.
    pub fn record(&self, snapshot: HealthSnapshot) -> Result<(), &'static str> {
        let mut history = self.snapshots.lock().map_err(|_| "health log poisoned")?;
        if history.len() == self.limit {
            history.remove(0);
        }
        history.push(snapshot);
        Ok(())
    }

    /// Returns the most recent snapshots, oldest first.
    pub fn recent(&self) -> Result<Vec<HealthSnapshot>, &'static str> {
        Ok(self
            .snapshots
            .lock()
            .map_err(|_| "health log poisoned")?
            .clone())
    }
}

/// Bounded, privacy-preserving diagnostic export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticExport {
    /// Exporter schema version.
    pub version: u32,
    /// Whether source or conversation contents are included. Always false.
    pub include_user_content: bool,
    /// Recent health snapshots.
    pub snapshots: Vec<HealthSnapshot>,
    /// Explicit omissions, so the export cannot be mistaken for complete logs.
    pub omissions: Vec<String>,
}

impl DiagnosticExport {
    /// Builds an export from bounded recent history.
    pub fn from_log(log: &HealthLog) -> std::result::Result<Self, &'static str> {
        Ok(Self {
            version: 1,
            include_user_content: false,
            snapshots: log.recent()?,
            omissions: vec![
                "source_code".to_owned(),
                "conversation_content".to_owned(),
                "credential_values".to_owned(),
                "tool_stdout".to_owned(),
            ],
        })
    }

    /// Serializes the export. No raw environment values are present.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
    }

    #[test]
    fn snapshot_is_bounded_and_secret_free() {
        let snapshot = check_health(root(), "OMEGA_TEST_ABSENT_CREDENTIAL_9F3A");
        assert_eq!(snapshot.checks.len(), 4);
        assert_eq!(snapshot.overall, HealthStatus::Degraded);
        let encoded = serde_json::to_string(&snapshot).expect("serialize");
        assert!(!encoded.to_lowercase().contains("secret"));
    }

    #[test]
    fn health_log_evicts_oldest() {
        let log = HealthLog::new(2);
        let snapshot = check_health(root(), "OMEGA_TEST_ABSENT_CREDENTIAL_9F3A");
        log.record(snapshot.clone()).expect("record");
        log.record(snapshot.clone()).expect("record");
        log.record(snapshot).expect("record");
        assert_eq!(log.recent().expect("recent").len(), 2);
    }

    #[test]
    fn diagnostic_export_omits_user_content() {
        let log = HealthLog::new(4);
        log.record(check_health(root(), "OMEGA_TEST_ABSENT_CREDENTIAL_9F3A"))
            .expect("record");
        let export = DiagnosticExport::from_log(&log).expect("export");
        let encoded = export.to_json().expect("serialize");
        assert!(!export.include_user_content);
        assert!(encoded.contains("source_code"));
        assert!(!encoded.contains("super-secret-value"));
    }
}
