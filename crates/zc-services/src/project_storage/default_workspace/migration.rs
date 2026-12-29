//! Port of `packages/services/src/project-storage/default-workspace/migration.ts` (30 lines).
//!
//! THIS FILE CHANGES A USER'S ROWS and deletes none. It takes the system's own task directory,
//! which an older migration made into a project by mistake, back out of the projects. Two
//! statements write, each once for a candidate (the numbers are the original's lines):
//! - 20, the tasks of that project that are the host's own lose their project, and nothing else of
//!   them changes: archived, pinned and unread marks, the mirror of the command line and the
//!   directories of their runs stay. A task of another host, or of none, keeps the project;
//! - 24, that one project is marked as deleted, with its time.
//!
//! What decides both is [`DEFAULT_WORKSPACE_CANDIDATES_SQL`]: a project of the host that is not
//! deleted, whose name nobody changed, that nobody edited since it was made, that is no younger
//! than the migration `0005_projects`, and whose one root ends in the task directory's path. A
//! project is never chosen by its name, so a user's own project is not hidden for it.
//!
//! THE CALLER MUST HOLD A WRITE TRANSACTION AND ROLL IT BACK ON AN ERROR: this function writes in
//! steps and begins none. Its one caller in the original (project-storage/index.ts, line 46) gives
//! it to the migration runner as the `apply` of `0006_default_workspace_tasks`; the port's runner
//! (zc_shared::sqlite_migrations, runner.rs, lines 105, 111, 190 and 217) calls an `apply` between
//! its `begin immediate` and its `commit` and rolls back on any error (read, not probed here).
//!
//! THE TEXT OF THE STATEMENT IS THE ORIGINAL'S BYTE FOR BYTE AND MUST NOT CHANGE: it is part of the
//! `sql` of that migration, and the runner compares the SHA-256 of that text with the journal. So
//! it looks for the older directory name alone, and A TASK DIRECTORY BELOW THIS PROGRAM'S OWN ROOT
//! IS NOT FOUND BY IT. The original has the same gap for its own present root (row
//! `path-of-the-present-root`). Whether a version of this program can make such a project is not
//! read: the port of the older migration (project_storage/migrate_projects.rs) is not written yet.
//!
//! RECORDED DEVIATION: a project id that is no text is passed over, and nothing is written for it.
//! SQLite keeps a BLOB in a TEXT column; the original turns it into a text, and that text can be the
//! id of ANOTHER project, which is then deleted though the SELECT did not choose it (row
//! `id-is-a-blob`).
//!
//! Every value is bound. The clock is asked once, behind the SELECT, also when nothing was found.
//! No thread, no lock, no log and no new type.
//!
//! Proven by the 36 rows of lanes/t26/default_workspace_migration_probe.out (node:sqlite of node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use zc_rt::Clock;
use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};

use crate::project_storage::contract::ProjectMigrationContext;

/// The projects of a host that are the system's task directory: made by the first migration, never
/// edited, with one root.
pub const DEFAULT_WORKSPACE_CANDIDATES_SQL: &str = concat!(
    "\nSELECT p.project_id FROM projects p JOIN project_roots r USING(project_id)",
    "\nWHERE p.host_id=? AND p.deleted=0 AND p.name_overridden=0",
    "\n  AND p.updated_at=p.created_at",
    "\n  AND p.created_at<=(SELECT applied_at FROM schema_migration WHERE id='0005_projects')",
    "\n  AND (SELECT count(*) FROM project_roots other WHERE other.project_id=p.project_id)=1",
    "\n  AND replace(r.root_path, char(92), '/') GLOB '*/",
    zc_shared::legacy_data_root_dir_name!(),
    "/workspace/default'\n",
);

/// Takes the system's task directory out of the projects of the context's host. The caller holds
/// the transaction.
pub fn migrate_default_workspace_tasks(
    db: &dyn SqliteConnection,
    context: &ProjectMigrationContext,
) -> Result<(), SharedError> {
    let host_id = context.host_id.as_deref().unwrap_or("local");
    let candidates = db.all(DEFAULT_WORKSPACE_CANDIDATES_SQL, &[SqlValue::from(host_id)])?;
    let now = context
        .now
        .as_ref()
        .map_or_else(|| zc_rt::SystemClock::new().wall_ms(), |now| now());
    for candidate in &candidates {
        let Some(project_id) = row_value(candidate, "project_id").and_then(SqlValue::as_text)
        else {
            continue;
        };
        // Only the membership is handed back: the marks, the mirror of the command line and the
        // directories of the runs stay.
        db.run(
            "UPDATE tasks SET project_id=NULL WHERE project_id=? AND host_id=?",
            &[SqlValue::from(project_id), SqlValue::from(host_id)],
        )?;
        db.run(
            "UPDATE projects SET deleted=1,deleted_at=?,updated_at=? WHERE project_id=?",
            &[
                SqlValue::from(now),
                SqlValue::from(now),
                SqlValue::from(project_id),
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use rusqlite::types::{Value as Bound, ValueRef};
    use serde_json::{Map, Value, json};
    use zc_rt::Clock;
    use zc_shared::errors::SharedError;
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection};

    use super::{DEFAULT_WORKSPACE_CANDIDATES_SQL, migrate_default_workspace_tasks};
    use crate::project_storage::contract::ProjectMigrationContext;
    use crate::project_storage::schema::add_project_schema;

    const RECORD: &str =
        include_str!("../../../../../lanes/t26/default_workspace_migration_probe.out");
    const DUMPED: [&str; 5] = [
        "hosts",
        "projects",
        "project_roots",
        "tasks",
        "schema_migration",
    ];
    /// The one case in which the port differs from the original.
    const BLOB_CASE: &str = "id-is-a-blob";

    /// The words of SQLite alone, as node:sqlite gives them.
    fn failure(error: rusqlite::Error) -> SharedError {
        SharedError::message(match error {
            rusqlite::Error::SqliteFailure(_, Some(message)) => message,
            rusqlite::Error::SqlInputError { msg, .. } => msg,
            other => other.to_string(),
        })
    }

    fn bound(values: &[SqlValue]) -> Vec<Bound> {
        values
            .iter()
            .map(|value| match value {
                SqlValue::Null => Bound::Null,
                SqlValue::Integer(value) => Bound::Integer(*value),
                SqlValue::Real(value) => Bound::Real(*value),
                SqlValue::Text(value) => Bound::Text(value.clone()),
                SqlValue::Blob(value) => Bound::Blob(value.clone()),
            })
            .collect()
    }

    fn query(
        base: &rusqlite::Connection,
        sql: &str,
        params: &[SqlValue],
    ) -> Result<Vec<SqlRow>, SharedError> {
        let mut statement = base.prepare(sql).map_err(failure)?;
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let mut found = statement
            .query(rusqlite::params_from_iter(bound(params)))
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

    /// A base in memory that lists its calls. The calls whose numbers are in `fails`, counted from
    /// 1, fail instead of running. As in the probe, a statement is prepared before its call counts.
    struct Door {
        base: rusqlite::Connection,
        fails: Vec<usize>,
        calls: RefCell<Vec<Value>>,
        count: Arc<AtomicUsize>,
    }

    impl Door {
        fn step(&self, sql: &str, values: &[SqlValue]) -> Result<(), SharedError> {
            let values: Vec<Value> = values.iter().map(json_of).collect();
            self.calls.borrow_mut().push(json!([sql, values]));
            let number = self.count.fetch_add(1, Ordering::SeqCst) + 1;
            if self.fails.contains(&number) {
                return Err(SharedError::message(format!("planted {number}")));
            }
            Ok(())
        }
    }

    impl SqliteConnection for Door {
        fn exec(&self, sql: &str) -> Result<(), SharedError> {
            self.step(sql, &[])?;
            self.base.execute_batch(sql).map_err(failure)
        }

        fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            self.base.prepare(sql).map_err(failure)?;
            self.step(sql, params)?;
            query(&self.base, sql, params)
        }

        fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError> {
            self.base.prepare(sql).map_err(failure)?;
            self.step(sql, params)?;
            self.base
                .execute(sql, rusqlite::params_from_iter(bound(params)))
                .map(|_| ())
                .map_err(failure)
        }

        fn is_transaction(&self) -> bool {
            !self.base.is_autocommit()
        }

        fn open(&self, _: &str, _: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
            Err(SharedError::message("no base is opened here"))
        }
    }

    fn json_of(value: &SqlValue) -> Value {
        match value {
            SqlValue::Null => Value::Null,
            SqlValue::Integer(value) => json!(value),
            SqlValue::Real(value) => json!(value),
            SqlValue::Text(value) => json!(value),
            SqlValue::Blob(value) => {
                let hex: String = value.iter().map(|byte| format!("{byte:02x}")).collect();
                json!({ "blob": hex })
            }
        }
    }

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn list(value: &Value) -> &Vec<Value> {
        value.as_array().expect("a list of the record")
    }

    fn text(value: &Value) -> &str {
        value.as_str().expect("a text of the record")
    }

    fn case(name: &str) -> Value {
        rows("case")
            .into_iter()
            .find(|row| row["name"] == name)
            .expect("the record holds the case")
    }

    /// The base of a row, in memory, made as the probe made it.
    fn base_of(row: &Value, fails: Vec<usize>) -> Door {
        let door = Door {
            base: rusqlite::Connection::open_in_memory().expect("a base in memory opens"),
            fails: Vec::new(),
            calls: RefCell::new(Vec::new()),
            count: Arc::new(AtomicUsize::new(0)),
        };
        let batch = |sqls: &Value| {
            for sql in list(sqls) {
                door.base
                    .execute_batch(text(sql))
                    .expect("a statement of the record runs");
            }
        };
        batch(&row["tables"]);
        add_project_schema(&door).expect("the project tables are made");
        batch(&row["seed"]);
        door.calls.borrow_mut().clear();
        door.count.store(0, Ordering::SeqCst);
        Door { fails, ..door }
    }

    /// Every column of every row.
    fn dump(door: &Door) -> Value {
        let mut answer = Map::new();
        for table in DUMPED {
            let known = query(
                &door.base,
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
                &[SqlValue::from(table)],
            )
            .expect("the list of the tables is read");
            if known.is_empty() {
                continue;
            }
            let found = query(
                &door.base,
                &format!("SELECT * FROM {table} ORDER BY rowid"),
                &[],
            )
            .expect("a table is read");
            let found: Vec<Value> = found
                .iter()
                .map(|row| {
                    let columns = row
                        .iter()
                        .map(|(name, value)| (name.clone(), json_of(value)));
                    Value::Object(columns.collect())
                })
                .collect();
            answer.insert(table.to_owned(), Value::Array(found));
        }
        Value::Object(answer)
    }

    /// The context of a row, and where the clock was asked: how many calls had reached the base.
    fn context_of(row: &Value, door: &Door) -> (ProjectMigrationContext, Arc<Mutex<Vec<usize>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let now = row["now"].as_i64().expect("a time of the record");
        let (list, count) = (asked.clone(), door.count.clone());
        let context = ProjectMigrationContext {
            host_id: row["host"].as_str().map(str::to_owned),
            now: Some(Arc::new(move || {
                list.lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(count.load(Ordering::SeqCst));
                now
            })),
            ..ProjectMigrationContext::default()
        };
        (context, asked)
    }

    #[test]
    fn the_statement_is_the_originals_byte_for_byte() {
        let meta = rows("meta");
        assert!(text(&meta[0]["sql"]) == DEFAULT_WORKSPACE_CANDIDATES_SQL);
    }

    #[test]
    fn every_row_changes_what_the_original_changes() {
        let cases = rows("case");
        assert_eq!(cases.len(), 35);
        let mut wrong: Vec<String> = Vec::new();
        for row in &cases {
            let name = text(&row["name"]);
            let fails = list(&row["fails"])
                .iter()
                .map(|at| at.as_u64().expect("a number of the record") as usize)
                .collect();
            let door = base_of(row, fails);
            let mut check = |part: &str, holds: bool| {
                if !holds {
                    wrong.push(format!("{name}: {part}"));
                }
            };
            check("before", dump(&door) == row["before"]);
            let (context, asked) = context_of(row, &door);
            let answer = migrate_default_workspace_tasks(&door, &context);
            let error = answer.err().map(|error| error.to_string());
            check("the error", json!(error) == row["error"]);
            let asked = asked
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            check("the clock", json!(asked) == row["clockAt"]);
            let changes = !row["after"].is_null() && name != BLOB_CASE;
            let after = if changes {
                &row["after"]
            } else {
                &row["before"]
            };
            check("after", dump(&door) == *after);
            let calls = if name == BLOB_CASE {
                &list(&row["statements"])[..1]
            } else {
                &list(&row["statements"])[..]
            };
            check("the calls", door.calls.borrow().as_slice() == calls);
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// The original's side of the deviation: a project that the SELECT did not choose is deleted.
    #[test]
    fn the_original_deletes_a_project_that_a_blob_spells() {
        let row = case(BLOB_CASE);
        let marks = |side: &str| -> Vec<Value> {
            list(&row[side]["projects"])
                .iter()
                .map(|project| json!([project["project_id"], project["deleted"]]))
                .collect()
        };
        let blob = json!({ "blob": "7031" });
        assert_eq!(marks("before"), [json!([blob, 0]), json!(["112,49", 0])]);
        assert_eq!(marks("after"), [json!([blob, 0]), json!(["112,49", 1])]);
    }

    #[test]
    fn a_failure_at_any_call_leaves_every_row_under_the_callers_transaction() {
        for (name, calls) in [("full", 3), ("two", 5)] {
            let row = case(name);
            for at in 1..=calls {
                let door = base_of(&row, vec![at]);
                door.base.execute_batch("BEGIN IMMEDIATE").expect("begins");
                let (context, _) = context_of(&row, &door);
                let answer = migrate_default_workspace_tasks(&door, &context);
                let error = answer.err().map(|error| error.to_string());
                assert_eq!(error, Some(format!("planted {at}")), "{name}");
                assert!(door.is_transaction(), "{name}: the transaction stays open");
                door.base.execute_batch("ROLLBACK").expect("rolls back");
                assert!(dump(&door) == row["before"], "{name}: a row changed");
            }
        }
    }

    #[test]
    fn without_a_clock_the_systems_time_is_written() {
        let door = base_of(&case("full"), Vec::new());
        let clock = zc_rt::SystemClock::new();
        let from = clock.wall_ms();
        migrate_default_workspace_tasks(&door, &ProjectMigrationContext::default())
            .expect("the rows are changed");
        let until = clock.wall_ms();
        let found = query(
            &door.base,
            "SELECT deleted_at,updated_at FROM projects WHERE deleted=1",
            &[],
        )
        .expect("the projects are read");
        assert_eq!(found.len(), 1);
        for (_, value) in &found[0] {
            let time = value.as_integer().expect("a time");
            assert!((from..=until).contains(&time));
        }
    }
}
