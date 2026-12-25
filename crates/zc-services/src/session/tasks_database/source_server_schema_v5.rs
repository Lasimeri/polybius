//! Port of `packages/services/src/session/tasksDatabase/source-server-schema-v5.ts` (213 lines):
//! the step that takes over the tables of a workspace's migration, whatever age they have.
//!
//! The rules for the ages 1, 2 and 3 are frozen, the texts with their blanks included, for a
//! checksum is made of them: a new change is a step of its own.
//!
//! This file opens nothing. It is written against the trait [`SqliteConnection`], and the time is
//! handed in. It opens no transaction, as in the original: there the runner of the migrations
//! (packages/shared/src/sqlite-migrations/runner.ts, line 54) begins one before a step, unless its
//! caller holds one already. WHOEVER CALLS THIS STEP HOLDS A TRANSACTION: without one a row that
//! the new tables refuse leaves the staged tables behind, and every later run fails on them (by the
//! rows); the old tables are dropped only after both were copied.
//!
//! No type of its own.
//!
//! Proven by the row `checksum-input` and the 70 `adopt` rows of lanes/t26/group_l_probe.out
//! (node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_json::number::{parse_js_number, to_js_string};
use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};

const ADD_SESSION_GENERATION_COLUMN: &str =
    "ALTER TABLE workspace_migration_ledger ADD COLUMN session_db_generation TEXT";

const ALIAS_AND_LEGACY_VERSION_SCHEMA: &str = "
      CREATE TABLE IF NOT EXISTS workspace_alias (
        path TEXT PRIMARY KEY,
        canonical_key TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
      );
      CREATE TABLE IF NOT EXISTS workspace_migration_schema_version (
        schema_name TEXT PRIMARY KEY,
        version INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
      );
    ";

const LEDGER_STATUS_INDEX: &str = "
        CREATE INDEX IF NOT EXISTS idx_workspace_migration_ledger_status_path
        ON workspace_migration_ledger(status, path);
      ";

const STAGED_LEDGER_AND_CONFLICT_SCHEMA: &str = "
      CREATE TABLE workspace_migration_ledger_v2 (
        migration_id TEXT PRIMARY KEY,
        path TEXT NOT NULL,
        canonical_key TEXT NOT NULL,
        variant_keys_json TEXT NOT NULL,
        status TEXT NOT NULL CHECK(status IN ('running', 'completed', 'failed', 'abandoned')),
        phase TEXT CHECK(phase IN ('preflight', 'backups-created', 'task-db-merged', 'session-db-merged', 'config-dirs-merged', 'alias-published', 'completed')),
        task_backup_path TEXT NOT NULL,
        session_backup_path TEXT,
        error TEXT,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        abandoned_at INTEGER,
        abandoned_trigger TEXT,
        abandoned_activity_json TEXT,
        session_db_generation TEXT
      );
      CREATE TABLE workspace_migration_conflicts_v2 (
        migration_id TEXT NOT NULL,
        path TEXT NOT NULL,
        conflict_kind TEXT NOT NULL CHECK(conflict_kind IN ('task-identity', 'config-file')),
        conflict_key TEXT NOT NULL,
        task_id TEXT,
        relative_path TEXT,
        source_key TEXT NOT NULL,
        canonical_key TEXT NOT NULL,
        reason TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (migration_id, conflict_kind, conflict_key, source_key)
      );
    ";

const PUBLISH_LEDGER_AND_CONFLICT_SCHEMA: &str = "
      ALTER TABLE workspace_migration_ledger_v2 RENAME TO workspace_migration_ledger;
      ALTER TABLE workspace_migration_conflicts_v2 RENAME TO workspace_migration_conflicts;
      CREATE INDEX idx_workspace_migration_ledger_status_path
      ON workspace_migration_ledger(status, path);
    ";

const VERIFY_CURRENT_SCHEMA: &str = "
  SELECT path, canonical_key, created_at, updated_at FROM workspace_alias WHERE 0;
  SELECT migration_id, path, canonical_key, variant_keys_json, status, phase,
    task_backup_path, session_backup_path, error, created_at, updated_at,
    abandoned_at, abandoned_trigger, abandoned_activity_json, session_db_generation
    FROM workspace_migration_ledger WHERE 0;
  SELECT migration_id, path, conflict_kind, conflict_key, task_id, relative_path,
    source_key, canonical_key, reason, created_at FROM workspace_migration_conflicts WHERE 0;
";

/// What the checksum of this step is made of; the last text names the rules that are code.
pub const SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT: [&str; 7] = [
    VERIFY_CURRENT_SCHEMA,
    ALIAS_AND_LEGACY_VERSION_SCHEMA,
    LEDGER_STATUS_INDEX,
    STAGED_LEDGER_AND_CONFLICT_SCHEMA,
    PUBLISH_LEDGER_AND_CONFLICT_SCHEMA,
    ADD_SESSION_GENERATION_COLUMN,
    "legacy-ledger-conflicts-copy-and-v3-adoption-v1",
];

fn has_table(db: &dyn SqliteConnection, table: &str) -> Result<bool, SharedError> {
    let sql = "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?";
    Ok(db.get(sql, &[table.into()])?.is_some())
}

/// The names are compared by case, as the original does and SQLite does not.
fn has_column(db: &dyn SqliteConnection, table: &str, column: &str) -> Result<bool, SharedError> {
    if !has_table(db, table)? {
        return Ok(false);
    }
    let columns = db.all(&format!("PRAGMA table_info({table})"), &[])?;
    Ok(columns
        .iter()
        .any(|row| row_value(row, "name").and_then(SqlValue::as_text) == Some(column)))
}

/// A version as JavaScript compares it, and as a text writes it. The column can hold any type.
fn version_of(value: &SqlValue) -> Result<(f64, String), SharedError> {
    const LARGEST: u64 = (1 << 53) - 1;
    let text = match value {
        SqlValue::Null => return Ok((0.0, "null".to_owned())),
        SqlValue::Integer(number) if number.unsigned_abs() > LARGEST => {
            return Err(SharedError::message(format!(
                "Value is too large to be represented as a JavaScript number: {number}"
            )));
        }
        SqlValue::Integer(number) => number.to_string(),
        SqlValue::Real(number) => to_js_string(*number),
        SqlValue::Text(text) => text.clone(),
        SqlValue::Blob(bytes) => {
            let bytes: Vec<String> = bytes.iter().map(u8::to_string).collect();
            bytes.join(",")
        }
    };
    Ok((parse_js_number(&text), text))
}

/// Copies the rows of a ledger of any age. One that has no phase is given that of its status.
fn copy_ledger(db: &dyn SqliteConnection) -> Result<(), SharedError> {
    let or_null = |column: &'static str| -> Result<&str, SharedError> {
        let held = has_column(db, "workspace_migration_ledger", column)?;
        Ok(if held { column } else { "NULL" })
    };
    let phase = or_null("phase")?;
    db.exec(&format!(
        "INSERT INTO workspace_migration_ledger_v2 (
          migration_id, path, canonical_key, variant_keys_json, status, phase,
          task_backup_path, session_backup_path, error, created_at, updated_at,
          abandoned_at, abandoned_trigger, abandoned_activity_json,
          session_db_generation
        )
        SELECT migration_id, path, canonical_key, variant_keys_json, status,
          CASE
             WHEN status = 'completed' THEN 'completed'
             WHEN {phase} IS NOT NULL THEN {phase}
             WHEN status = 'failed' AND error IN (
               'workspace-task-identity-conflict', 'workspace-config-file-conflict'
             ) THEN NULL
             ELSE 'preflight'
           END, task_backup_path, session_backup_path, error,
          created_at, updated_at, {}, {}, {}, {}
        FROM workspace_migration_ledger",
        or_null("abandoned_at")?,
        or_null("abandoned_trigger")?,
        or_null("abandoned_activity_json")?,
        or_null("session_db_generation")?,
    ))
}

/// Copies the conflicts of any age. The oldest knew conflicts of a task alone.
fn copy_conflicts(db: &dyn SqliteConnection) -> Result<(), SharedError> {
    let or = |column: &'static str, other: &'static str| -> Result<&str, SharedError> {
        let held = has_column(db, "workspace_migration_conflicts", column)?;
        Ok(if held { column } else { other })
    };
    db.exec(&format!(
        "INSERT INTO workspace_migration_conflicts_v2 (
          migration_id, path, conflict_kind, conflict_key, task_id, relative_path,
          source_key, canonical_key, reason, created_at
        )
        SELECT migration_id, path, {}, {}, task_id, {},
          source_key, canonical_key, reason, created_at
        FROM workspace_migration_conflicts",
        or("conflict_kind", "'task-identity'")?,
        or("conflict_key", "task_id")?,
        or("relative_path", "NULL")?,
    ))
}

/// Brings the tables to the form of version 3. A base of a newer version is refused, for this
/// program would rebuild its tables in an older form.
pub fn adopt_source_server_workspace_schema(
    db: &dyn SqliteConnection,
    now_ms: i64,
) -> Result<(), SharedError> {
    db.exec(ALIAS_AND_LEGACY_VERSION_SCHEMA)?;
    let row = db.get(
        "SELECT version FROM workspace_migration_schema_version WHERE schema_name = 'workspace-migration'",
        &[],
    )?;
    let version = row.as_ref().and_then(|row| row_value(row, "version"));
    if let Some(version) = version {
        let (number, text) = version_of(version)?;
        if number > 3.0 {
            return Err(SharedError::message(format!(
                "Unsupported newer Source Server migration schema version: {text}"
            )));
        }
    }
    // A text or a blob is never the number 2 or 3: such a base is rebuilt.
    let current = match version {
        Some(SqlValue::Integer(number)) => Some(*number as f64),
        Some(SqlValue::Real(number)) => Some(*number),
        _ => None,
    };
    if current == Some(3.0) {
        db.exec(LEDGER_STATUS_INDEX)?;
        return db.exec(VERIFY_CURRENT_SCHEMA);
    }
    if current == Some(2.0) {
        if !has_column(db, "workspace_migration_ledger", "session_db_generation")? {
            db.exec(ADD_SESSION_GENERATION_COLUMN)?;
        }
        db.run(
            "UPDATE workspace_migration_schema_version SET version = 3, updated_at = ? WHERE schema_name = 'workspace-migration'",
            &[now_ms.into()],
        )?;
        db.exec(LEDGER_STATUS_INDEX)?;
        return db.exec(VERIFY_CURRENT_SCHEMA);
    }

    let ledger_exists = has_table(db, "workspace_migration_ledger")?;
    let conflicts_exist = has_table(db, "workspace_migration_conflicts")?;
    db.exec(STAGED_LEDGER_AND_CONFLICT_SCHEMA)?;
    if ledger_exists {
        copy_ledger(db)?;
    }
    if conflicts_exist {
        copy_conflicts(db)?;
        db.exec("DROP TABLE workspace_migration_conflicts")?;
    }
    if ledger_exists {
        db.exec("DROP TABLE workspace_migration_ledger")?;
    }
    db.exec(PUBLISH_LEDGER_AND_CONFLICT_SCHEMA)?;
    db.run(
        "INSERT INTO workspace_migration_schema_version (schema_name, version, updated_at)
      VALUES ('workspace-migration', 3, ?)
      ON CONFLICT(schema_name) DO UPDATE SET version = 3, updated_at = excluded.updated_at",
        &[now_ms.into()],
    )?;
    db.exec(VERIFY_CURRENT_SCHEMA)
}

#[cfg(test)]
mod tests {
    use rusqlite::types::{Value as Held, ValueRef};
    use serde_json::{Value, json};
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_l_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// A base in memory.
    struct Memory(rusqlite::Connection);

    /// The words of SQLite alone, as node:sqlite gives them.
    fn failure(error: rusqlite::Error) -> SharedError {
        SharedError::message(match error {
            rusqlite::Error::SqliteFailure(_, Some(message)) => message,
            rusqlite::Error::SqlInputError { msg, .. } => msg,
            other => other.to_string(),
        })
    }

    impl SqliteConnection for Memory {
        fn exec(&self, sql: &str) -> Result<(), SharedError> {
            self.0.execute_batch(sql).map_err(failure)
        }

        fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            let mut statement = self.0.prepare(sql).map_err(failure)?;
            let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
            let params = params.iter().map(|value| match value {
                SqlValue::Text(text) => Held::Text(text.clone()),
                SqlValue::Integer(number) => Held::Integer(*number),
                _ => panic!("the step binds texts and whole numbers alone"),
            });
            let mut found = statement
                .query(rusqlite::params_from_iter(params))
                .map_err(failure)?;
            let mut answer = Vec::new();
            while let Some(row) = found.next().map_err(failure)? {
                let mut columns = Vec::new();
                for (index, name) in names.iter().enumerate() {
                    let value = match row.get_ref(index).map_err(failure)? {
                        ValueRef::Null => SqlValue::Null,
                        ValueRef::Integer(value) => SqlValue::Integer(value),
                        ValueRef::Real(value) => SqlValue::Real(value),
                        ValueRef::Text(bytes) => {
                            SqlValue::Text(String::from_utf8_lossy(bytes).into_owned())
                        }
                        ValueRef::Blob(bytes) => SqlValue::Blob(bytes.to_vec()),
                    };
                    columns.push((name.clone(), value));
                }
                answer.push(columns);
            }
            Ok(answer)
        }

        fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError> {
            self.all(sql, params).map(|_| ())
        }

        fn is_transaction(&self) -> bool {
            !self.0.is_autocommit()
        }

        fn open(&self, _: &str, _: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
            Err(SharedError::message("the step opens no base"))
        }
    }

    /// The texts that a query answers, row by row.
    fn texts(db: &Memory, sql: &str) -> Vec<Vec<Value>> {
        let rows = db.all(sql, &[]).expect("a query of the test");
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|(_, value)| value.as_text().map_or(Value::Null, Value::from))
                    .collect()
            })
            .collect()
    }

    /// Everything the base holds, in the form of the rows.
    fn dump(db: &Memory) -> Value {
        let master = "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid";
        let names = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY rowid";
        let tables: Vec<Value> = texts(db, names)
            .iter()
            .map(|row| {
                let table = row[0].as_str().expect("a table's name");
                let columns = format!("SELECT name FROM pragma_table_info('{table}')");
                let quoted: Vec<String> = texts(db, &columns)
                    .iter()
                    .map(|column| format!("quote(\"{}\")", column[0].as_str().expect("a name")))
                    .collect();
                let held = format!(
                    "SELECT {} FROM \"{table}\" ORDER BY rowid",
                    quoted.join(", ")
                );
                json!([table, texts(db, &held)])
            })
            .collect();
        json!({ "master": texts(db, master), "tables": tables })
    }

    fn attempt(db: &Memory, row: &Value) -> Value {
        let now = row["now"].as_i64().expect("the time of the row");
        match adopt_source_server_workspace_schema(db, now) {
            Ok(()) => Value::Null,
            Err(error) => json!(error.to_string()),
        }
    }

    #[test]
    fn the_texts_of_the_checksum_are_those_of_the_original() {
        let rows = rows("checksum-input");
        assert_eq!(rows.len(), 1);
        for (at, text) in SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT.iter().enumerate() {
            assert!(rows[0]["texts"][at] == *text, "text {at}");
        }
        assert_eq!(rows[0]["texts"].as_array().map(Vec::len), Some(7));
    }

    #[test]
    fn a_base_of_any_age_becomes_that_of_the_original() {
        let rows = rows("adopt");
        assert_eq!(rows.len(), 70);
        for row in &rows {
            let name = row["name"].as_str().expect("a name");
            let db = Memory(rusqlite::Connection::open_in_memory().expect("a base in memory"));
            for sql in row["before"].as_array().expect("the base before") {
                db.exec(sql.as_str().expect("a text"))
                    .expect("the base before");
            }
            assert_eq!(attempt(&db, row), row["error"], "{name}");
            let after = dump(&db);
            assert!(after["master"] == row["after"]["master"], "{name}: tables");
            assert!(after["tables"] == row["after"]["tables"], "{name}: rows");
            assert_eq!(attempt(&db, row), row["second"]["error"], "{name}: twice");
            let same = dump(&db) == after;
            assert_eq!(same, row["second"]["same"], "{name}: twice, the base");
        }
    }
}
