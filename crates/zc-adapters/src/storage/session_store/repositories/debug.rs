//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/debug.ts`:
//! migration ids and row counts for debugging.

use zc_contracts::interfaces::shared::SessionId;

use super::super::errors::StorageError;
use super::super::options::SessionStoreDebugCounts;
use super::super::rows::{SqlValue, SqliteDb};

/// The applied migration ids, sorted.
pub fn debug_migration_ids(db: &SqliteDb) -> Result<Vec<String>, StorageError> {
    db.all("select id from schema_migration order by id", &[])?
        .iter()
        .map(|row| row.text("id"))
        .collect()
}

/// Row counts of the store's tables, optionally of one session.
pub fn debug_counts(
    db: &SqliteDb,
    session_id: Option<&SessionId>,
) -> Result<SessionStoreDebugCounts, StorageError> {
    let session_id = session_id.filter(|id| !id.is_empty());
    let scoped = if session_id.is_some() {
        " where session_id = ?"
    } else {
        ""
    };
    let values: Vec<SqlValue> = session_id
        .map(|id| vec![SqlValue::Text(id.clone())])
        .unwrap_or_default();
    Ok(SessionStoreDebugCounts {
        sessions: count(
            db,
            "session",
            if session_id.is_some() {
                " where id = ?"
            } else {
                ""
            },
            &values,
        )?,
        messages: count(db, "message", scoped, &values)?,
        parts: count(db, "part", scoped, &values)?,
        todos: count(db, "todo", scoped, &values)?,
        targets: count(db, "session_target", scoped, &values)?,
        session_entries: count(db, "session_entry", scoped, &values)?,
        permissions: count(db, "permission", "", &[])?,
        local_settings: count(db, "local_setting", "", &[])?,
        schema_migrations: count(db, "schema_migration", "", &[])?,
        input_history: count(db, "input_history", scoped, &values)?,
        model_usage: count(db, "model_usage", scoped, &values)?,
        tool_usage: count(db, "tool_usage", scoped, &values)?,
        turn_usage: count(db, "turn_usage", scoped, &values)?,
    })
}

fn count(
    db: &SqliteDb,
    table: &str,
    where_: &str,
    values: &[SqlValue],
) -> Result<i64, StorageError> {
    let row = db.get(
        &format!("select count(*) as count from {table}{where_}"),
        values,
    )?;
    row.map_or(Ok(0), |row| row.int("count"))
}
