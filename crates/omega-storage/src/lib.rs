//! Versioned SQLite persistence foundation.
//!
//! Only schemas with a current requirement are created. Large output is stored
//! as files and referenced by artifact id; database rows never hold unbounded
//! process output.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use omega_events::{EventContext, EventEnvelope, EventKind};
use omega_types::{CorrelationId, EventId, ProjectId, TaskId};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Highest schema version understood by this crate.
pub const CURRENT_SCHEMA_VERSION: i64 = 3;

const MIGRATION_3: &str = "
CREATE TABLE IF NOT EXISTS memory_records (
    id            TEXT PRIMARY KEY,
    scope         TEXT NOT NULL,
    project_id    TEXT,
    payload_json  TEXT NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS memory_scope_idx ON memory_records(scope, project_id);
";

const MIGRATION_2: &str = "
CREATE TABLE IF NOT EXISTS agent_tasks (
    id            TEXT PRIMARY KEY,
    project_id    TEXT,
    state         TEXT NOT NULL,
    payload_json  TEXT NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS agent_checkpoints (
    id            TEXT PRIMARY KEY,
    task_id       TEXT NOT NULL,
    payload_json  TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS checkpoints_task_idx ON agent_checkpoints(task_id);
";

const MIGRATION_1: &str = "
CREATE TABLE IF NOT EXISTS events (
    id              TEXT PRIMARY KEY,
    event_type      TEXT NOT NULL,
    schema_version  INTEGER NOT NULL,
    timestamp_ms    INTEGER NOT NULL,
    origin          TEXT NOT NULL,
    project_id      TEXT,
    task_id         TEXT,
    correlation_id  TEXT,
    payload_json    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_timestamp_idx ON events(timestamp_ms);
";

fn storage_error() -> OmegaError {
    // Deliberately generic: SQLite messages can contain user data.
    OmegaError::new(
        "storage.sqlite_failed",
        ErrorCategory::Storage,
        Retryability::Transient,
        "local database operation failed",
    )
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// A local SQLite database with a checked migration ledger.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Opens an in-memory database. Intended for tests.
    pub fn open_in_memory() -> Result<Self> {
        Connection::open_in_memory()
            .map(|conn| Self { conn })
            .map_err(|_| storage_error())
    }

    /// Opens a database file at the supplied path.
    pub fn open(path: &Path) -> Result<Self> {
        Connection::open(path)
            .map(|conn| Self { conn })
            .map_err(|_| storage_error())
    }

    /// Applies pending migrations atomically, or rejects an unknown newer schema.
    pub fn migrate(&mut self) -> Result<()> {
        let tx = self.conn.transaction().map_err(|_| storage_error())?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version     INTEGER PRIMARY KEY,
                name        TEXT NOT NULL,
                applied_at  INTEGER NOT NULL,
                checksum    TEXT NOT NULL
            );",
        )
        .map_err(|_| storage_error())?;

        let version: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .map_err(|_| storage_error())?;

        if version > CURRENT_SCHEMA_VERSION {
            return Err(OmegaError::new(
                "storage.schema_too_new",
                ErrorCategory::Storage,
                Retryability::AfterUserAction,
                "database schema is newer than this build supports",
            )
            .with_context("found", SafeValue::Count(version as u64))
            .with_context("supported", SafeValue::Count(CURRENT_SCHEMA_VERSION as u64)));
        }

        for pending in (version + 1)..=CURRENT_SCHEMA_VERSION {
            let (name, sql) = match pending {
                1 => ("events", MIGRATION_1),
                2 => ("agent_state", MIGRATION_2),
                3 => ("memory", MIGRATION_3),
                _ => unreachable!("checked against CURRENT_SCHEMA_VERSION"),
            };
            tx.execute_batch(sql).map_err(|_| storage_error())?;
            let digest = format!("{:x}", Sha256::digest(sql.as_bytes()));
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at, checksum) VALUES (?1, ?2, ?3, ?4)",
                params![pending, name, now_ms() as i64, digest],
            )
            .map_err(|_| storage_error())?;
        }

        tx.commit().map_err(|_| storage_error())
    }

    /// Returns the applied schema version.
    pub fn schema_version(&self) -> Result<i64> {
        let ledger_exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| storage_error())?;
        if ledger_exists.is_none() {
            return Ok(0);
        }
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(0))
            .map_err(|_| storage_error())
    }

    /// Inserts an event idempotently. Duplicate identifiers are ignored.
    pub fn insert_event(&self, event: &EventEnvelope) -> Result<()> {
        let event_type = serde_json::to_string(&event.event_type())?;
        let payload = serde_json::to_string(event.payload())?;
        self.conn
            .execute(
                "INSERT OR IGNORE INTO events
                 (id, event_type, schema_version, timestamp_ms, origin, project_id, task_id, correlation_id, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    event.id().to_string(),
                    event_type,
                    event.schema_version(),
                    event.timestamp_ms() as i64,
                    event.origin(),
                    event.project().map(|v| v.to_string()),
                    event.task().map(|v| v.to_string()),
                    event.correlation().map(|v| v.to_string()),
                    payload,
                ],
            )
            .map_err(|_| storage_error())?;
        Ok(())
    }

    /// Lists stored events, oldest first, up to `limit`.
    pub fn list_events(&self, limit: u64) -> Result<Vec<EventEnvelope>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, event_type, schema_version, timestamp_ms, origin,
                        project_id, task_id, correlation_id, payload_json
                 FROM events ORDER BY timestamp_ms, id LIMIT ?1",
            )
            .map_err(|_| storage_error())?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, i64>(3)? as u64,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                ))
            })
            .map_err(|_| storage_error())?;

        let mut result = Vec::new();
        for row in rows {
            let (id, event_type, version, timestamp, origin, project, task, correlation, payload) =
                row.map_err(|_| storage_error())?;
            if version != omega_events::EVENT_SCHEMA_VERSION {
                return Err(OmegaError::new(
                    "storage.event_version_mismatch",
                    ErrorCategory::Storage,
                    Retryability::Never,
                    "stored event has an unsupported schema version",
                ));
            }
            let context = EventContext {
                project: parse_optional(project, |s| s.parse::<ProjectId>())?,
                task: parse_optional(task, |s| s.parse::<TaskId>())?,
                correlation: parse_optional(correlation, |s| s.parse::<CorrelationId>())?,
            };
            result.push(EventEnvelope::new(
                parse_id::<EventId>(&id)?,
                serde_json::from_str::<EventKind>(&event_type)?,
                timestamp,
                origin,
                context,
                serde_json::from_str(&payload)?,
            ));
        }
        Ok(result)
    }

    /// Returns the number of stored events.
    pub fn count_events(&self) -> Result<u64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM events", [], |row| {
                row.get::<_, i64>(0).map(|v| v as u64)
            })
            .map_err(|_| storage_error())
    }

    /// Persists a serialized agent task, replacing any prior revision.
    pub fn save_task(
        &self,
        id: TaskId,
        project: Option<ProjectId>,
        state: &str,
        payload_json: &str,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO agent_tasks (id, project_id, state, payload_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET
                   project_id = excluded.project_id,
                   state = excluded.state,
                   payload_json = excluded.payload_json,
                   updated_at = excluded.updated_at",
                params![
                    id.to_string(),
                    project.map(|value| value.to_string()),
                    state,
                    payload_json,
                    now_ms() as i64,
                ],
            )
            .map_err(|_| storage_error())?;
        Ok(())
    }

    /// Loads a serialized agent task.
    pub fn load_task(&self, id: TaskId) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT payload_json FROM agent_tasks WHERE id = ?1",
                params![id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| storage_error())
    }

    /// Persists an immutable checkpoint for a task.
    pub fn save_checkpoint(
        &self,
        id: omega_types::CheckpointId,
        task: TaskId,
        payload_json: &str,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO agent_checkpoints (id, task_id, payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id.to_string(),
                    task.to_string(),
                    payload_json,
                    now_ms() as i64
                ],
            )
            .map_err(|_| storage_error())?;
        Ok(())
    }

    /// Persists one serialized memory record.
    pub fn save_memory(
        &self,
        id: &str,
        scope: &str,
        project: Option<ProjectId>,
        payload_json: &str,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO memory_records (id, scope, project_id, payload_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET scope = excluded.scope,
                   project_id = excluded.project_id, payload_json = excluded.payload_json,
                   updated_at = excluded.updated_at",
                params![
                    id,
                    scope,
                    project.map(|value| value.to_string()),
                    payload_json,
                    now_ms() as i64,
                ],
            )
            .map_err(|_| storage_error())?;
        Ok(())
    }

    /// Loads all serialized memory records in identifier order.
    pub fn load_memories(&self) -> Result<Vec<String>> {
        let mut statement = self
            .conn
            .prepare("SELECT payload_json FROM memory_records ORDER BY id")
            .map_err(|_| storage_error())?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| storage_error())?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|_| storage_error())?);
        }
        Ok(result)
    }

    /// Deletes one memory record.
    pub fn delete_memory(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM memory_records WHERE id = ?1", params![id])
            .map_err(|_| storage_error())?;
        Ok(())
    }

    /// Lists checkpoint identifiers for a task in creation order.
    pub fn list_checkpoints(&self, task: TaskId) -> Result<Vec<omega_types::CheckpointId>> {
        let mut statement = self
            .conn
            .prepare("SELECT id FROM agent_checkpoints WHERE task_id = ?1 ORDER BY created_at, id")
            .map_err(|_| storage_error())?;
        let rows = statement
            .query_map(params![task.to_string()], |row| row.get::<_, String>(0))
            .map_err(|_| storage_error())?;
        let mut result = Vec::new();
        for row in rows {
            let raw = row.map_err(|_| storage_error())?;
            result.push(parse_id::<omega_types::CheckpointId>(&raw)?);
        }
        Ok(result)
    }
}

fn parse_id<T: std::str::FromStr<Err = OmegaError>>(value: &str) -> Result<T> {
    value.parse::<T>()
}

fn parse_optional<T, F>(value: Option<String>, parser: F) -> Result<Option<T>>
where
    F: Fn(&str) -> std::result::Result<T, OmegaError>,
{
    match value {
        None => Ok(None),
        Some(raw) => parser(&raw).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: EventId, timestamp: u64) -> EventEnvelope {
        EventEnvelope::new(
            id,
            EventKind::ApprovalDecided,
            timestamp,
            "test",
            EventContext::default(),
            serde_json::json!({"decision": "granted"}),
        )
    }

    #[test]
    fn migration_is_idempotent_and_versioned() {
        let mut db = Database::open_in_memory().expect("open");
        assert_eq!(db.schema_version().expect("version before"), 0);
        db.migrate().expect("first migration");
        assert_eq!(
            db.schema_version().expect("version after"),
            CURRENT_SCHEMA_VERSION
        );
        db.migrate().expect("second migration must be safe");
        assert_eq!(
            db.schema_version().expect("version still"),
            CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn events_round_trip_and_duplicates_are_ignored() {
        let mut db = Database::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        let id = EventId::new();
        let first = event(id, 100);
        db.insert_event(&first).expect("insert");
        db.insert_event(&first).expect("duplicate ignored");
        db.insert_event(&event(EventId::new(), 200))
            .expect("insert second");
        assert_eq!(db.count_events().expect("count"), 2);
        let listed = db.list_events(10).expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id(), id);
        assert_eq!(listed[0].event_type(), EventKind::ApprovalDecided);
        assert_eq!(listed[0].payload(), first.payload());
    }

    #[test]
    fn list_limit_is_respected() {
        let mut db = Database::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        for i in 0..3 {
            db.insert_event(&event(EventId::new(), i)).expect("insert");
        }
        assert_eq!(db.list_events(2).expect("list").len(), 2);
    }

    #[test]
    fn agent_tasks_and_checkpoints_round_trip() {
        let mut db = Database::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        let task = TaskId::new();
        let checkpoint = omega_types::CheckpointId::new();
        db.save_task(task, None, "running", r#"{"objective":"test"}"#)
            .expect("save task");
        assert_eq!(
            db.load_task(task).expect("load").as_deref(),
            Some(r#"{"objective":"test"}"#)
        );
        db.save_checkpoint(checkpoint, task, r#"{"state":"running"}"#)
            .expect("checkpoint");
        db.save_checkpoint(checkpoint, task, r#"{"state":"changed"}"#)
            .expect("duplicate checkpoint ignored");
        assert_eq!(db.list_checkpoints(task).expect("list").len(), 1);
        assert_eq!(db.list_checkpoints(task).expect("list")[0], checkpoint);
    }

    #[test]
    fn memory_records_persist_and_delete() {
        let mut db = Database::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        db.save_memory("m-1", "user_global", None, r#"{"content":"preference"}"#)
            .expect("save");
        assert_eq!(db.load_memories().expect("load").len(), 1);
        db.delete_memory("m-1").expect("delete");
        assert!(db.load_memories().expect("load").is_empty());
    }
}
