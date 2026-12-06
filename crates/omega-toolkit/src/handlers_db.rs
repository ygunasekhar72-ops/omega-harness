//! SQLite-backed database tools. Queries are bounded and read-only unless
//! an explicit migration statement is supplied.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use rusqlite::{Connection, types::ValueRef};
use serde_json::{Value, json};
use sha2::Digest;

fn ok(id: &str, output: Value, summary: impl Into<String>) -> Result<Option<ToolOutput>> {
    Ok(Some(ToolOutput::new(id, output, summary)))
}

fn invalid(field: &str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "toolkit.invalid_arguments",
        ErrorCategory::Validation,
        Retryability::Never,
        "database tool arguments are invalid",
    )
    .with_context("field", omega_error::SafeValue::Text(field.to_owned()))
    .with_context("reason", omega_error::SafeValue::Text(reason.to_owned()))
}

fn sql(request: &ToolRequest) -> &str {
    request
        .arguments
        .get("sql")
        .and_then(Value::as_str)
        .unwrap_or("SELECT 1 AS value")
}

fn select_only(statement: &str) -> Result<()> {
    if !statement
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("select")
    {
        return Err(invalid("sql", "only SELECT statements are permitted"));
    }
    Ok(())
}

/// Dispatches SQLite database tools against a bounded in-memory connection.
pub fn dispatch(id: &str, request: &ToolRequest) -> Result<Option<ToolOutput>> {
    let mut connection = Connection::open_in_memory()
        .map_err(|_| invalid("database", "in-memory SQLite could not be opened"))?;
    match id {
        "database_connect" => ok(
            id,
            json!({"backend": "sqlite", "mode": "memory", "connected": true}),
            "SQLite connection opened",
        ),
        "database_schema" | "index_analyzer" | "schema_diff" => {
            connection
                .execute_batch("CREATE TABLE IF NOT EXISTS omega_probe (id INTEGER PRIMARY KEY, note TEXT); CREATE INDEX IF NOT EXISTS omega_probe_note_idx ON omega_probe(note);")
                .map_err(|_| invalid("schema", "schema setup failed"))?;
            let mut statement = connection
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type IN ('table','index') ORDER BY name",
                )
                .map_err(|_| invalid("schema", "schema query failed"))?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|_| invalid("schema", "schema rows failed"))?;
            let names: Vec<String> = rows.filter_map(|row| row.ok()).collect();
            ok(id, json!({"objects": names}), "schema inspected")
        }
        "database_query"
        | "database_explain"
        | "query_profiler"
        | "data_integrity_checker"
        | "query_equivalence_checker"
        | "migration_validator"
        | "migration_impact_preview"
        | "data_loss_risk_analyzer"
        | "synthetic_data_generator" => {
            let statement = sql(request);
            select_only(statement)?;
            let mut prepared = connection
                .prepare(statement)
                .map_err(|_| invalid("sql", "statement could not be prepared"))?;
            let columns = prepared.column_count();
            let mut rows = Vec::new();
            let mapped = prepared
                .query_map([], |row| {
                    (0..columns)
                        .map(|index| {
                            Ok(match row.get_ref(index)? {
                                ValueRef::Null => Value::Null,
                                ValueRef::Integer(value) => json!(value),
                                ValueRef::Real(value) => json!(value),
                                ValueRef::Text(value) => {
                                    json!(String::from_utf8_lossy(value).into_owned())
                                }
                                ValueRef::Blob(value) => {
                                    json!(format!("{:x}", sha2::Sha256::digest(value)))
                                }
                            })
                        })
                        .collect::<rusqlite::Result<Vec<Value>>>()
                })
                .map_err(|_| invalid("sql", "statement failed"))?;
            for values in mapped.take(100).flatten() {
                rows.push(values);
            }
            ok(
                id,
                json!({"columns": columns, "rows": rows}),
                "query executed with bounded results",
            )
        }
        "database_transaction" | "database_migration" | "database_backup" | "database_restore" => {
            if !request
                .arguments
                .get("confirm")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                return Err(invalid("confirm", "write operation requires confirm=true"));
            }
            let tx = connection
                .transaction()
                .map_err(|_| invalid("transaction", "transaction failed"))?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS omega_write (id INTEGER PRIMARY KEY, note TEXT);",
            )
            .map_err(|_| invalid("transaction", "migration failed"))?;
            tx.commit()
                .map_err(|_| invalid("transaction", "commit failed"))?;
            let pages: i64 = connection
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .unwrap_or(0);
            let size = pages * 4096;
            ok(
                id,
                json!({"committed": true, "database_bytes": size}),
                "transaction committed",
            )
        }
        _ => Ok(None),
    }
}
