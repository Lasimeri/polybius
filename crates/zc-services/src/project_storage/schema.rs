//! Port of `packages/services/src/project-storage/schema.ts` (87 lines): the tables of the
//! projects, and the columns that they add to the tables of the tasks.
//!
//! This file opens nothing. It is written against the trait [`SqliteConnection`], which stands for
//! the original's `DatabaseSync`; the program's own implementation is `SqliteDb` of
//! crates/zc-adapters/src/storage/session_store/rows.rs. The test brings one of its own over a base
//! in memory.
//!
//! As in the original, no transaction stands around the steps: a failure leaves what came before
//! it. Two bases make it fail, by the rows: a table `tasks` with a column of the list in capitals
//! (names are compared by case here and not by SQLite), and a table `tasks` without `archived`.
//!
//! No type of its own.
//!
//! Proven by the row `schema-constants` and the 10 `schema` rows of lanes/t26/group_b_probe.out
//! (node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};

/// The tables of the projects.
pub const PROJECT_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS hosts (
 host_id TEXT PRIMARY KEY, kind TEXT NOT NULL, target_json TEXT, membership_id TEXT,
 position INTEGER NOT NULL DEFAULT 0, last_connection_status TEXT, last_connection_error TEXT, last_opened_at INTEGER);
CREATE TABLE IF NOT EXISTS projects (
 project_id TEXT PRIMARY KEY, host_id TEXT NOT NULL REFERENCES hosts(host_id), name TEXT NOT NULL,
 name_overridden INTEGER NOT NULL DEFAULT 0, position INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
 pinned_at INTEGER, deleted INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER,
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS project_roots (
 project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
 root_path TEXT NOT NULL, position INTEGER NOT NULL, is_primary INTEGER NOT NULL DEFAULT 0,
 PRIMARY KEY(project_id,root_path));
CREATE UNIQUE INDEX IF NOT EXISTS idx_projects_host_name ON projects(host_id,name) WHERE deleted=0;
CREATE TABLE IF NOT EXISTS remote_project_entries (
 entry_id TEXT PRIMARY KEY, host_id TEXT NOT NULL REFERENCES hosts(host_id) ON DELETE CASCADE,
 remote_project_id TEXT, cached_name TEXT NOT NULL, cached_roots_json TEXT NOT NULL DEFAULT '[]',
 legacy_workspace_json TEXT, last_synced_at INTEGER, UNIQUE(host_id,remote_project_id));
";

/// The columns that the projects add to the table `tasks`: a name and its declaration.
pub const TASK_PROJECT_COLUMNS: [(&str, &str); 12] = [
    ("host_id", "TEXT"),
    ("root_path", "TEXT"),
    ("project_id", "TEXT"),
    ("execution_directories", "TEXT"),
    ("sort_order", "INTEGER"),
    ("cli_title", "TEXT"),
    ("handoff_pending", "INTEGER NOT NULL DEFAULT 0"),
    ("cli_title_source", "TEXT"),
    ("cli_created_at", "INTEGER"),
    ("cli_updated_at", "INTEGER"),
    ("cli_last_outcome", "TEXT"),
    ("cli_deleted", "INTEGER"),
];

/// The tables that the migration to projects touches.
pub const PROJECT_MIGRATION_TABLES: [&str; 11] = [
    "tasks",
    "task_groups",
    "task_group_members",
    "task_group_view_node_orders",
    "task_group_workspace_bootstraps",
    "automations",
    "off_peak_tasks",
    "hosts",
    "projects",
    "project_roots",
    "remote_project_entries",
];

/// Whether the base holds a table of this name; a view is none, and case counts.
pub fn table_exists(db: &dyn SqliteConnection, table: &str) -> Result<bool, SharedError> {
    let row = db.get(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
        &[SqlValue::from(table)],
    )?;
    Ok(row.is_some())
}

/// Adds the missing ones of `columns` to `table`; does nothing when the table is missing.
fn ensure_columns(
    db: &dyn SqliteConnection,
    table: &str,
    columns: &[(&str, &str)],
) -> Result<(), SharedError> {
    if !table_exists(db, table)? {
        return Ok(());
    }
    let present = db.all(&format!("PRAGMA table_info({table})"), &[])?;
    for (column, declaration) in columns {
        let stands = present
            .iter()
            .any(|row| row_value(row, "name").and_then(SqlValue::as_text) == Some(*column));
        if !stands {
            db.exec(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {declaration}"
            ))?;
        }
    }
    Ok(())
}

/// Brings a base of any age to the tables and columns of the projects. A second call changes
/// nothing.
pub fn add_project_schema(db: &dyn SqliteConnection) -> Result<(), SharedError> {
    db.exec(PROJECT_SCHEMA_SQL)?;
    ensure_columns(db, "hosts", &[("membership_id", "TEXT")])?;
    ensure_columns(db, "tasks", &TASK_PROJECT_COLUMNS)?;
    for table in ["automations", "off_peak_tasks"] {
        ensure_columns(
            db,
            table,
            &[
                ("project_id", "TEXT"),
                ("host_id", "TEXT"),
                ("additional_directories", "TEXT"),
            ],
        )?;
    }
    if table_exists(db, "tasks")? {
        db.exec(
            "CREATE INDEX IF NOT EXISTS idx_tasks_project ON \
             tasks(project_id,archived,cli_updated_at DESC) WHERE deleted=0",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rusqlite::types::ValueRef;
    use serde_json::{Value, json};
    use zc_shared::sqlite_migrations::contract::SqlRow;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_b_probe.out");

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
                SqlValue::Text(text) => text.as_str(),
                _ => panic!("the schema binds texts alone"),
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
            Err(SharedError::message("the schema opens no base"))
        }
    }

    /// What the base holds, in the form of the rows.
    fn master(db: &Memory) -> Value {
        let rows = db
            .all(
                "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid",
                &[],
            )
            .expect("the list of the base is read");
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|(_, value)| value.as_text().map_or(Value::Null, Value::from))
                    .collect::<Value>()
            })
            .collect()
    }

    /// The error text of a call, or null.
    fn outcome(result: Result<(), SharedError>) -> Value {
        result.map_or_else(|error| Value::from(error.to_string()), |()| Value::Null)
    }

    #[test]
    fn the_constants_are_those_of_the_original() {
        let found = rows("schema-constants");
        assert_eq!(found.len(), 1);
        assert_eq!(PROJECT_SCHEMA_SQL, found[0]["sql"]);
        assert_eq!(json!(TASK_PROJECT_COLUMNS), found[0]["columns"]);
        assert_eq!(json!(PROJECT_MIGRATION_TABLES), found[0]["tables"]);
    }

    #[test]
    fn a_base_of_any_age_becomes_that_of_the_original() {
        let found = rows("schema");
        assert_eq!(found.len(), 10);
        for row in found {
            let name = row["name"].as_str().expect("a name");
            let db = Memory(rusqlite::Connection::open_in_memory().expect("a base in memory"));
            for statement in row["before"].as_array().expect("a list") {
                db.exec(statement.as_str().expect("a statement"))
                    .expect("the older base is made");
            }
            assert_eq!(
                outcome(add_project_schema(&db)),
                row["error"],
                "{name}: error"
            );
            let first = master(&db);
            assert_eq!(first, row["master"], "{name}: what the base holds");
            assert_eq!(
                outcome(add_project_schema(&db)),
                row["second"]["error"],
                "{name}: second error"
            );
            assert_eq!(
                master(&db) == first,
                row["second"]["same"] == true,
                "{name}: same after the second call"
            );
            for case in row["exists"].as_array().expect("a list") {
                let table = case[0].as_str().expect("a table name");
                assert_eq!(
                    table_exists(&db, table).expect("the base answers"),
                    case[1] == true,
                    "{name}: exists {table}"
                );
            }
        }
    }
}
