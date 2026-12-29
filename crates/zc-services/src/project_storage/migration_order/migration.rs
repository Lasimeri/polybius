//! Port of `packages/services/src/project-storage/migration-order/migration.ts` (41 lines).
//!
//! THIS FILE CHANGES A USER'S ROWS and deletes none; it writes positions alone. It gives the
//! projects and the entries of remote projects the order that the workspaces of the last session
//! had. Two statements write (the numbers are the original's lines):
//! - 23, `initial_position` of the entries of remote projects whose `legacy_workspace_json` is the
//!   text of the session's entry;
//! - 35, `position` of the one project that the SELECT of line 29 finds by the entry's path: a
//!   project of the host `local` that is not deleted.
//!
//! The counter goes on only where a row was placed. What was placed once is not placed again: one
//! set holds the texts of remote entries and the ids of projects. A remote entry is marked before
//! its UPDATE, so its second coming runs no statement even when no row was found (row
//! `remote-twice-without-a-row`); a local one is marked only when a project was found. Where two
//! projects hold one path, the engine's first is placed: the SELECT promises no order. For a host
//! that is not `local` nothing happens; no host means `local`.
//!
//! THE CALLER MUST HOLD A WRITE TRANSACTION AND ROLL IT BACK ON AN ERROR: this function writes in
//! steps and begins none. THE CALLER RUNS IT ONLY WHERE `0005_projects` RAN IN THE SAME
//! TRANSACTION, behind [`INITIAL_WORKSPACE_ORDER_SQL`]: a user who has the projects already has an
//! order of their own, and the old settings must not guess it again. Its one caller in the original
//! (project-storage/index.ts, lines 53 to 56) does both inside the `apply` of
//! `0007_initial_workspace_order`; the port's runner (zc_shared::sqlite_migrations, runner.rs,
//! lines 105, 111, 190 and 217) calls an `apply` between its `begin immediate` and its `commit` and
//! rolls back on any error (read, not probed here).
//!
//! THE TEXT OF [`INITIAL_WORKSPACE_ORDER_SQL`] IS THE ORIGINAL'S BYTE FOR BYTE AND MUST NOT CHANGE:
//! the runner compares the SHA-256 of a migration's text with the journal.
//!
//! THE TEXT OF AN ENTRY. Three files of the original name the column `legacy_workspace_json` beside
//! the schema that declares it: the writer (project-storage/migrate-projects.ts, line 126), this
//! seeker, which compares the text, and a reader (remote-projects/index.ts, line 58), which parses
//! it. [`legacy_workspace_json`] MAKES THE TEXT, AND THE PORT OF THE WRITER MUST CALL IT TOO. The
//! text is not the original's: its members stand in the order of
//! [`PersistedWorkspaceSessionEntry`], and a member that the type does not know is gone, as is one
//! that is null. The seeker still finds its row, because it runs only where the writer ran in the
//! same transaction. The port's own reader can see neither loss, for it reads the text into the same
//! type. Consequences, each with its row of the kind `difference`:
//! - a text that the original wrote is found only where its members stand in the type's order
//!   (`members-in-another-order`, `member-null`);
//! - two entries that differ only in a member the type does not know have one text, so both rows get
//!   one position (`two-entries-apart-by-an-unknown-member`);
//! - an entry of no kind or of an unknown kind, which the original takes for a local one, is refused
//!   by the type's reader before it gets here (`entry-without-a-kind`, `entry-of-an-unknown-kind`).
//!
//! crates/zc-services/src/remote_projects/contract.rs (lines 12 to 15) names the loss of an unknown
//! member as a debt of the type in crates/zc-shared/src/protocol.rs. [`legacy_workspace_json`]
//! writes through the type's own writer: the day the type keeps what it does not know, this text
//! keeps it too, without an edit here.
//!
//! RECORDED DEVIATION: the port's connection does not answer how many rows a statement changed, so
//! `SELECT changes()` asks the base directly behind each UPDATE of line 23, one call more for each
//! remote entry. An answer that is no whole number is an error and no zero.
//!
//! As in the original, a project id that is no text (SQLite keeps a BLOB in a TEXT column) is bound
//! as it was read, and its mark is the text that `String()` gives; a project whose id is that very
//! text then loses its place (row `id-is-a-blob`). A project whose id is the text of a remote entry
//! loses it too (row `id-is-the-text-of-an-entry`).
//!
//! Every value is bound. No error names a path, an entry or an id. No thread, no lock, no clock, no
//! log and no new type.
//!
//! Proven by the 65 rows of lanes/t26/workspace_order_migration_probe.out (node:sqlite of node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use std::collections::HashSet;

use zc_shared::errors::SharedError;
use zc_shared::protocol::PersistedWorkspaceSessionEntry;
use zc_shared::sqlite_migrations::contract::{SqlValue, SqliteConnection, row_value};

use crate::project_storage::contract::ProjectMigrationContext;

/// The column that keeps the place of a remote project's entry in the first order.
pub const INITIAL_WORKSPACE_ORDER_SQL: &str =
    "ALTER TABLE remote_project_entries ADD COLUMN initial_position INTEGER";

/// The text of a session's entry in the column `legacy_workspace_json`. Whoever writes that column
/// calls this function, for the migration below finds a row by this very text.
pub fn legacy_workspace_json(
    entry: &PersistedWorkspaceSessionEntry,
) -> Result<String, SharedError> {
    zc_json::stringify::stringify(entry)
        .map_err(|_| SharedError::message("a workspace of the last session has no JSON text"))
}

/// How many rows the statement directly before this call changed.
fn changed_rows(db: &dyn SqliteConnection) -> Result<i64, SharedError> {
    db.get("SELECT changes() AS changes", &[])?
        .as_ref()
        .and_then(|row| row_value(row, "changes"))
        .and_then(SqlValue::as_integer)
        .ok_or_else(|| {
            SharedError::message(
                "the base does not say how many remote project entries were placed",
            )
        })
}

/// The text that `String()` gives for a value as node:sqlite reads it; a BLOB is a `Uint8Array`
/// there.
fn js_string(value: &SqlValue) -> String {
    match value {
        SqlValue::Null => "null".to_owned(),
        SqlValue::Integer(value) => value.to_string(),
        SqlValue::Real(value) => zc_json::number::to_js_string(*value),
        SqlValue::Text(value) => value.clone(),
        SqlValue::Blob(bytes) => {
            let bytes: Vec<String> = bytes.iter().map(u8::to_string).collect();
            bytes.join(",")
        }
    }
}

/// Gives the projects and the entries of remote projects the order of the last session. The caller
/// holds the transaction, and calls this only where that transaction made the projects: a user who
/// was upgraded before has an order that the old settings must not guess again.
pub fn migrate_initial_workspace_order(
    db: &dyn SqliteConnection,
    context: &ProjectMigrationContext,
) -> Result<(), SharedError> {
    if context.host_id.as_deref().unwrap_or("local") != "local" {
        return Ok(());
    }
    let session = context
        .settings
        .as_ref()
        .and_then(|settings| settings.last_workspace_session.as_deref())
        .unwrap_or_default();
    let mut position: i64 = 0;
    let mut assigned: HashSet<String> = HashSet::new();
    for workspace in session {
        match workspace {
            // The migration before this one wrote local projects and remote entries apart and lost
            // their common order. The whole entry that the same transaction copied is compared, so
            // that one path on two hosts is not mixed up.
            PersistedWorkspaceSessionEntry::Remote(_) => {
                let legacy = legacy_workspace_json(workspace)?;
                if !assigned.insert(legacy.clone()) {
                    continue;
                }
                db.run(
                    "UPDATE remote_project_entries SET initial_position=? \
                     WHERE legacy_workspace_json=?",
                    &[SqlValue::from(position), SqlValue::from(legacy)],
                )?;
                if changed_rows(db)? != 0 {
                    position += 1;
                }
            }
            PersistedWorkspaceSessionEntry::Local(workspace) => {
                let project = db.get(
                    "SELECT p.project_id FROM projects p
        JOIN project_roots r ON r.project_id=p.project_id
        WHERE p.host_id='local' AND p.deleted=0 AND r.root_path=?",
                    &[SqlValue::from(workspace.workspace_path.as_str())],
                )?;
                let Some(project_id) = project
                    .as_ref()
                    .and_then(|row| row_value(row, "project_id"))
                else {
                    continue;
                };
                if !assigned.insert(js_string(project_id)) {
                    continue;
                }
                db.run(
                    "UPDATE projects SET position=? WHERE project_id=?",
                    &[SqlValue::from(position), project_id.clone()],
                )?;
                position += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rusqlite::types::{Value as Bound, ValueRef};
    use serde_json::{Map, Value, json};
    use zc_shared::errors::SharedError;
    use zc_shared::protocol::PersistedWorkspaceSessionEntry;
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection};

    use super::{
        INITIAL_WORKSPACE_ORDER_SQL, legacy_workspace_json, migrate_initial_workspace_order,
    };
    use crate::project_storage::contract::{ProjectMigrationContext, ProjectMigrationSettings};
    use crate::project_storage::schema::add_project_schema;

    const RECORD: &str =
        include_str!("../../../../../lanes/t26/workspace_order_migration_probe.out");
    const DUMPED: [&str; 5] = [
        "hosts",
        "projects",
        "project_roots",
        "remote_project_entries",
        "tasks",
    ];
    /// The call that the original does not make.
    const COUNT: &str = "SELECT changes() AS changes";
    const PLACE_ENTRY: &str =
        "UPDATE remote_project_entries SET initial_position=? WHERE legacy_workspace_json=?";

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

    /// A base in memory that lists its calls. The call of the number in `planted`, counted from 1,
    /// fails with that text instead of running. As in the probe, a statement is prepared before its
    /// call counts. `count` stands in the place of the base's answer to [`COUNT`].
    struct Door {
        base: rusqlite::Connection,
        planted: Option<(usize, String)>,
        count: Option<Vec<SqlRow>>,
        calls: RefCell<Vec<Value>>,
    }

    impl Door {
        fn step(&self, sql: &str, values: &[SqlValue]) -> Result<(), SharedError> {
            let values: Vec<Value> = values.iter().map(json_of).collect();
            let mut calls = self.calls.borrow_mut();
            calls.push(json!([sql, values]));
            match &self.planted {
                Some((at, message)) if *at == calls.len() => Err(SharedError::message(message)),
                _ => Ok(()),
            }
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
            match &self.count {
                Some(answer) if sql == COUNT => Ok(answer.clone()),
                _ => query(&self.base, sql, params),
            }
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

    fn named(kind: &str, name: &str) -> Value {
        rows(kind)
            .into_iter()
            .find(|row| row["name"] == name)
            .expect("the record holds the row")
    }

    /// The base of a row, in memory, made as the probe made it.
    fn base_of(row: &Value) -> Door {
        let door = Door {
            base: rusqlite::Connection::open_in_memory().expect("a base in memory opens"),
            planted: None,
            count: None,
            calls: RefCell::new(Vec::new()),
        };
        let run = |sql: &str| {
            door.base
                .execute_batch(sql)
                .expect("a statement of the record runs");
        };
        list(&row["tables"]).iter().for_each(|sql| run(text(sql)));
        add_project_schema(&door).expect("the project tables are made");
        if !row["alter"].is_null() {
            assert!(text(&row["alter"]) == INITIAL_WORKSPACE_ORDER_SQL);
            run(INITIAL_WORKSPACE_ORDER_SQL);
        }
        list(&row["seed"]).iter().for_each(|sql| run(text(sql)));
        door.calls.borrow_mut().clear();
        door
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

    fn entry_of(value: &Value) -> Option<PersistedWorkspaceSessionEntry> {
        serde_json::from_value(value.clone()).ok()
    }

    /// The context of a row.
    fn context_of(row: &Value) -> ProjectMigrationContext {
        let settings = row["settings"].as_object().map(|settings| {
            let session = settings.get("lastWorkspaceSession").map(|session| {
                list(session)
                    .iter()
                    .map(|entry| entry_of(entry).expect("an entry of the record is read"))
                    .collect()
            });
            ProjectMigrationSettings {
                last_workspace_session: session,
                ..ProjectMigrationSettings::default()
            }
        });
        ProjectMigrationContext {
            settings,
            host_id: row["host"].as_str().map(str::to_owned),
            ..ProjectMigrationContext::default()
        }
    }

    fn is_count(call: &Value) -> bool {
        call[0] == COUNT
    }

    /// Runs the function over a row; answers its error's text.
    fn play(row: &Value, door: &Door) -> Option<String> {
        migrate_initial_workspace_order(door, &context_of(row))
            .err()
            .map(|error| error.to_string())
    }

    /// The numbers, counted from 1, that the original's calls have among the port's.
    fn numbers_of_the_originals_calls(row: &Value) -> Vec<usize> {
        let door = base_of(row);
        play(row, &door);
        let calls = door.calls.borrow();
        let own = calls.iter().enumerate().filter(|(_, call)| !is_count(call));
        own.map(|(index, _)| index + 1).collect()
    }

    /// The positions of a dump: of the projects and of the remote entries.
    fn positions(dump: &Value) -> (Vec<Value>, Vec<Value>) {
        let of = |table: &str, column: &str| -> Vec<Value> {
            let rows = list(&dump[table]).iter();
            rows.map(|row| row[column].clone()).collect()
        };
        (
            of("projects", "position"),
            of("remote_project_entries", "initial_position"),
        )
    }

    /// The base of a row of the kind `difference`, its texts written by the port's function: what
    /// the base holds where the port of the writer calls it too.
    fn base_of_the_ports_writer(row: &Value) -> Door {
        let door = base_of(row);
        for entry in list(&row["settings"]["lastWorkspaceSession"]) {
            if entry["kind"] != "remote" {
                continue;
            }
            let typed = entry_of(entry).expect("an entry of the record is read");
            let written = legacy_workspace_json(&typed).expect("an entry has a text");
            let original = zc_json::stringify::to_string(entry);
            let changed = door
                .base
                .execute(
                    "UPDATE remote_project_entries SET legacy_workspace_json=?
                     WHERE legacy_workspace_json=?",
                    [written, original],
                )
                .expect("the text is written");
            assert_eq!(changed, 1);
        }
        door
    }

    #[test]
    fn the_statement_is_the_originals_byte_for_byte() {
        let meta = rows("meta");
        assert!(text(&meta[0]["sql"]) == INITIAL_WORKSPACE_ORDER_SQL);
        for (kind, member, count) in [
            ("entry", "entries", 11),
            ("case", "cases", 48),
            ("difference", "differences", 5),
        ] {
            assert_eq!(rows(kind).len(), count, "{kind}");
            assert_eq!(meta[0][member], count, "{kind}");
        }
    }

    #[test]
    fn the_text_of_an_entry_reads_back_to_the_same_entry() {
        let mut wrong: Vec<String> = Vec::new();
        for row in &rows("entry") {
            let name = text(&row["name"]);
            let mut check = |part: &str, holds: bool| {
                if !holds {
                    wrong.push(format!("{name}: {part}"));
                }
            };
            let entry = entry_of(&row["entry"]).expect("an entry of the record is read");
            let written = legacy_workspace_json(&entry).expect("an entry has a text");
            let back: Option<PersistedWorkspaceSessionEntry> = serde_json::from_str(&written).ok();
            check("read back", back.as_ref() == Some(&entry));
            let members: Option<Value> = serde_json::from_str(&written).ok();
            check("the members", members.as_ref() == Some(&row["entry"]));
            check("the text", written == text(&row["text"]));
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn every_row_places_what_the_original_places() {
        let mut wrong: Vec<String> = Vec::new();
        for row in &rows("case") {
            let name = text(&row["name"]);
            let mut check = |part: &str, holds: bool| {
                if !holds {
                    wrong.push(format!("{name}: {part}"));
                }
            };
            let mut door = base_of(row);
            check("before", dump(&door) == row["before"]);
            if let Some(at) = list(&row["fails"]).first().and_then(Value::as_u64) {
                let numbers = numbers_of_the_originals_calls(row);
                let number = numbers.get(at as usize - 1);
                check("the call that fails is made", number.is_some());
                door.planted = number.map(|number| (*number, format!("planted {at}")));
            }
            check("the error", json!(play(row, &door)) == row["error"]);
            let after = if row["after"].is_null() {
                &row["before"]
            } else {
                &row["after"]
            };
            check("after", dump(&door) == *after);
            let calls = door.calls.borrow();
            let own: Vec<&Value> = calls.iter().filter(|call| !is_count(call)).collect();
            let originals: Vec<&Value> = list(&row["statements"]).iter().collect();
            check("the calls", own == originals);
            for (index, call) in calls.iter().enumerate() {
                let behind_an_entry = index > 0 && calls[index - 1][0] == PLACE_ENTRY;
                check(
                    "the count stands behind its UPDATE",
                    is_count(call) == behind_an_entry,
                );
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn a_failure_at_any_call_leaves_every_row_under_the_callers_transaction() {
        // The seven calls of the original and the two counts.
        let row = named("case", "mixed");
        for at in 1..=9 {
            let mut door = base_of(&row);
            door.planted = Some((at, format!("planted {at}")));
            door.base.execute_batch("BEGIN IMMEDIATE").expect("begins");
            assert_eq!(play(&row, &door), Some(format!("planted {at}")));
            assert!(door.is_transaction(), "{at}: the transaction stays open");
            door.base.execute_batch("ROLLBACK").expect("rolls back");
            assert!(dump(&door) == row["before"], "{at}: a row changed");
        }
    }

    #[test]
    fn a_count_that_is_no_whole_number_is_an_error() {
        let row = named("case", "only-remote");
        let column = |value: SqlValue| vec![vec![("changes".to_owned(), value)]];
        for (name, answer) in [
            ("no row", Vec::new()),
            ("no column", vec![Vec::new()]),
            ("null", column(SqlValue::Null)),
            ("a text", column(SqlValue::from("1"))),
            ("a float", column(SqlValue::Real(1.0))),
        ] {
            let mut door = base_of(&row);
            door.count = Some(answer);
            let error = play(&row, &door);
            let expected = "the base does not say how many remote project entries were placed";
            assert_eq!(error.as_deref(), Some(expected), "{name}");
            assert_eq!(door.calls.borrow().len(), 2, "{name}");
        }
    }

    /// Where the writer calls the port's function, the order is the original's.
    #[test]
    fn members_in_another_order_are_found_where_the_port_wrote_the_text() {
        for name in ["members-in-another-order", "member-null"] {
            let row = named("difference", name);
            let door = base_of_the_ports_writer(&row);
            assert_eq!(play(&row, &door), None, "{name}");
            let placed = positions(&dump(&door));
            assert_eq!(placed, positions(&row["after"]), "{name}");
            assert_eq!(placed, (vec![json!(1)], vec![json!(0)]), "{name}");
            // The text that the original wrote is not found.
            let door = base_of(&row);
            assert_eq!(play(&row, &door), None, "{name}");
            let placed = positions(&dump(&door));
            assert_eq!(placed, (vec![json!(0)], vec![Value::Null]), "{name}");
        }
    }

    #[test]
    fn entries_apart_by_an_unknown_member_get_one_position() {
        let row = named("difference", "two-entries-apart-by-an-unknown-member");
        let originals = positions(&row["after"]);
        assert_eq!(originals, (vec![json!(2)], vec![json!(0), json!(1)]));
        let door = base_of_the_ports_writer(&row);
        assert_eq!(play(&row, &door), None);
        let placed = positions(&dump(&door));
        assert_eq!(placed, (vec![json!(1)], vec![json!(0), json!(0)]));
    }

    #[test]
    fn an_entry_without_a_known_kind_is_refused_by_the_reader() {
        for name in ["entry-without-a-kind", "entry-of-an-unknown-kind"] {
            let row = named("difference", name);
            let session = list(&row["settings"]["lastWorkspaceSession"]);
            assert!(entry_of(&session[0]).is_none(), "{name}");
            assert!(entry_of(&session[1]).is_some(), "{name}");
            let (projects, _) = positions(&row["after"]);
            assert_eq!(projects[..2], [json!(1), json!(0)], "{name}");
        }
    }
}
