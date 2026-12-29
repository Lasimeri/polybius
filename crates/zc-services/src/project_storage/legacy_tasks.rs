//! Port of `packages/services/src/project-storage/legacy-tasks.ts` (147 lines): the rows that an
//! older version left without a host get their host, their project and their first facts.
//!
//! THIS FILE CHANGES A USER'S ROWS. Six statements write and none deletes (the numbers are the
//! original's lines):
//! - 27, a host is added when none of its id stands;
//! - 60, 93 and 139, a row whose `host_id` IS NULL gets its host and its project; the one row that
//!   was asked for (139), or every such row (60 and 93);
//! - 119 and 120, a mark is set on the tasks that were deleted or renamed. The two go to the base
//!   as ONE call, as the original's.
//!
//! THE CALLER OF [`ensure_host`], OF [`initialize_legacy_task_identity`] AND OF
//! [`admit_task_identity`] MUST HOLD A WRITE TRANSACTION AND ROLL IT BACK ON AN ERROR: these
//! functions write in steps and begin none. [`reconcile_legacy`] alone begins its own, so inside a
//! caller's transaction it fails at its first call and leaves that transaction as it was. A failure
//! at any later call, the commit included, rolls every row back. When the ROLLBACK itself fails, its
//! error replaces the first one and the transaction stays open, as in the original.
//!
//! The statement of line 60 keeps a project that the task already has. The statement of line 139
//! REPLACES it, also by none: it is the original's, word for word (row `admit-replaces-a-project`).
//!
//! The names of the two tables of the definitions come from a constant list, never from data, and
//! every value is bound. No thread and no lock of its own.
//!
//! THE QUESTION BEFORE A LOOP. The original prepares the statements of lines 60 and 93 before it
//! walks the rows, so a missing column fails before the first host is added, also with no row
//! waiting. The trait has no prepare: in its place the port asks for the columns of that statement
//! with a SELECT that reads no row. Both texts are built from one constant ([`Takeover`]), and the
//! columns are named in the order in which SQLite looks them up in the UPDATE, so that the same one
//! is missed first. For the tasks the two `missing-columns-` rows prove it; for the definitions the
//! original is read, not probed. The statement of line 139 stands before no loop: a column that is
//! missing there is met behind the lookup of the project, which writes nothing (read, not probed).
//!
//! RECORDED DEVIATIONS:
//! - Line 93 also asks for the project that the row was read with (`AND project_id IS ?`). The
//!   original asks for the directory alone, so the first of two definitions of one directory gives
//!   its project to the other (five of the six `definitions-` rows on such a pair). Here each keeps
//!   its own.
//! - A row whose `workspace_key` is not a text, with no owner given, fails where the original fails.
//!   The original's text is the engine's TypeError; the text here names the table and the column. NO
//!   ERROR OF THIS FILE HOLDS A VALUE.
//!
//! No Debug: [`WorkspaceHost`] and [`TaskIdentity`], because an identity names a user's machine and
//! paths.
//!
//! Proven by the 158 rows of lanes/t26/legacy_tasks_probe.out (node:sqlite of node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use zc_shared::errors::SharedError;
use zc_shared::remote_workspace_identity::{
    RemoteWorkspaceIdentityKind, parse_remote_workspace_identity,
    remote_host_id_from_workspace_identity,
};
use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection, row_value};
use zc_shared::task_realtime_core::resolve_workspace_key;

use crate::project_storage::schema::table_exists;

/// The mark of a deletion that the command line has not taken over.
pub const HANDOFF_DELETE: i64 = 1;
/// The mark of a title that the command line has not taken over.
pub const HANDOFF_TITLE: i64 = 2;
/// The mark of a task without its session.
pub const HANDOFF_ORPHAN: i64 = 4;
/// The mark of a task whose project has been decided, also when it is none.
pub const OWNERSHIP_DECIDED: i64 = 8;

const LOCAL: &str = "local";

/// The tables whose rows define tasks that run later.
const DEFINITION_TABLES: [&str; 2] = ["automations", "off_peak_tasks"];

/// An UPDATE that runs once for each waiting row. Every column that a text reads stands between
/// angle brackets; the statement leaves the brackets out, the question lists what they hold.
struct Takeover {
    /// The columns that are set, each with its value and what follows it in the statement.
    assignments: &'static [(&'static str, &'static str)],
    /// What a row must meet.
    condition: &'static str,
}

/// The statement of the original's line 60.
const TASK_TAKEOVER: Takeover = Takeover {
    assignments: &[
        ("host_id", "?,"),
        ("root_path", "<workspace_path>,"),
        ("project_id", "?,\n    "),
        ("cli_title", "<title>,"),
        (
            "cli_title_source",
            "CASE WHEN <title_overridden>=1 THEN 'custom' ELSE 'default' END,\n    ",
        ),
        ("cli_created_at", "<created_at>,"),
        ("cli_updated_at", "<updated_at>,\n    "),
        (
            "cli_last_outcome",
            "CASE WHEN <task_status>='error' THEN 'error' \
             WHEN <task_status>='interrupted' THEN 'interrupted' \
             WHEN <task_status>='completed' THEN 'completed' ELSE NULL END,\n    ",
        ),
        ("cli_deleted", "0,"),
        (
            "handoff_pending",
            "<handoff_pending> | ? | CASE WHEN <deleted>=1 THEN 1 ELSE 0 END \
             | CASE WHEN <title_overridden>=1 THEN 2 ELSE 0 END\n    ",
        ),
    ],
    condition: "<workspace_key>=? AND <task_id>=? AND <host_id> IS NULL",
};

/// The statement of the original's line 93, with the project that the row was read with.
const DEFINITION_TAKEOVER: Takeover = Takeover {
    assignments: &[
        ("host_id", "?,"),
        ("project_id", "?,"),
        (
            "additional_directories",
            "coalesce(<additional_directories>,'[]')\n      ",
        ),
    ],
    condition: "<workspace_key>=? AND <workspace_path>=? AND <host_id> IS NULL \
                AND <project_id> IS ?",
};

/// The columns between the brackets of a text.
fn columns_read(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.split('<')
        .skip(1)
        .filter_map(|rest| rest.split_once('>'))
        .map(|(column, _)| column)
}

impl Takeover {
    /// The UPDATE of one row of `table`.
    fn statement(&self, table: &str) -> String {
        let mut sql = format!("UPDATE {table} SET ");
        for (column, value) in self.assignments {
            sql.push_str(column);
            sql.push('=');
            sql.push_str(value);
        }
        sql.push_str("WHERE ");
        sql.push_str(self.condition);
        sql.replace(['<', '>'], "")
    }

    /// The SELECT that names every column of the statement and reads no row. SQLite looks up what an
    /// assignment reads before what it sets, and the condition last.
    fn question(&self, table: &str) -> String {
        let mut columns: Vec<&str> = Vec::new();
        let named = self
            .assignments
            .iter()
            .flat_map(|(column, value)| columns_read(value).chain([*column]))
            .chain(columns_read(self.condition));
        for column in named {
            if !columns.contains(&column) {
                columns.push(column);
            }
        }
        format!("SELECT {} FROM {table} LIMIT 0", columns.join(","))
    }

    /// Fails as the preparing of the statement would, and gives its text.
    fn prepare(&self, db: &dyn SqliteConnection, table: &str) -> Result<String, SharedError> {
        db.all(&self.question(table), &[])?;
        Ok(self.statement(table))
    }
}

/// The host of a workspace.
pub struct WorkspaceHost {
    /// The id of the host.
    pub host_id: String,
    /// `local`, `server`, or the kind of the remote identity.
    pub kind: String,
}

/// The task that [`admit_task_identity`] is asked for.
pub struct TaskIdentity<'a> {
    /// The directory of the workspace.
    pub workspace_path: &'a str,
    /// The identity of a remote workspace.
    pub workspace_identity: Option<&'a str>,
    /// The id of the task.
    pub task_id: &'a str,
}

/// The host that a workspace key names; a key that is no remote identity names this computer.
pub fn host_for_workspace(workspace_key: &str) -> WorkspaceHost {
    let kind = match parse_remote_workspace_identity(workspace_key).map(|parsed| parsed.kind) {
        None => LOCAL,
        Some(RemoteWorkspaceIdentityKind::Ssh) => "ssh",
        Some(RemoteWorkspaceIdentityKind::Wsl) => "wsl",
        Some(RemoteWorkspaceIdentityKind::Docker) => "docker",
        Some(RemoteWorkspaceIdentityKind::Server) => "server",
    };
    WorkspaceHost {
        host_id: remote_host_id_from_workspace_identity(workspace_key)
            .unwrap_or_else(|| LOCAL.to_owned()),
        kind: kind.to_owned(),
    }
}

/// The host of an owner that was given; an empty text is none.
fn host_of_owner(owner_host_id: Option<&str>) -> Option<WorkspaceHost> {
    let host_id = owner_host_id.filter(|id| !id.is_empty())?;
    let kind = if host_id == LOCAL { LOCAL } else { "server" };
    Some(WorkspaceHost {
        host_id: host_id.to_owned(),
        kind: kind.to_owned(),
    })
}

/// Adds the host when none of its id stands, behind the others, and answers its id.
fn insert_host(db: &dyn SqliteConnection, host: WorkspaceHost) -> Result<String, SharedError> {
    db.run(
        "INSERT OR IGNORE INTO hosts(host_id,kind,position) \
         VALUES(?,?,(SELECT count(*) FROM hosts))",
        &[
            SqlValue::from(host.host_id.as_str()),
            SqlValue::from(host.kind),
        ],
    )?;
    Ok(host.host_id)
}

/// Adds the host of the owner, or without one the host that the workspace key names, and answers its
/// id. THE CALLER HOLDS THE TRANSACTION.
pub fn ensure_host(
    db: &dyn SqliteConnection,
    workspace_key: &str,
    owner_host_id: Option<&str>,
) -> Result<String, SharedError> {
    let host = host_of_owner(owner_host_id).unwrap_or_else(|| host_for_workspace(workspace_key));
    insert_host(db, host)
}

/// The value of a column of a row that was read from `table`.
fn column<'a>(row: &'a SqlRow, table: &str, name: &str) -> Result<&'a SqlValue, SharedError> {
    row_value(row, name)
        .ok_or_else(|| SharedError::message(format!("{table}.{name} is missing from the answer")))
}

/// [`ensure_host`] for a row of `table`. Its key is needed only where no owner is given.
fn ensure_host_of_row(
    db: &dyn SqliteConnection,
    table: &str,
    row: &SqlRow,
    owner_host_id: Option<&str>,
) -> Result<String, SharedError> {
    let host = match host_of_owner(owner_host_id) {
        Some(host) => host,
        None => {
            let key = column(row, table, "workspace_key")?;
            host_for_workspace(key.as_text().ok_or_else(|| {
                SharedError::message(format!(
                    "{table}.workspace_key is not a text, so its row names no host"
                ))
            })?)
        }
    };
    insert_host(db, host)
}

/// The project of a directory as the base gives it; NULL where none or more than one stands.
fn project_of_root(
    db: &dyn SqliteConnection,
    host_id: &str,
    root_path: SqlValue,
) -> Result<SqlValue, SharedError> {
    let projects = db.all(
        "SELECT p.project_id FROM projects p JOIN project_roots r USING(project_id)\n    \
         WHERE p.host_id=? AND p.deleted=0 AND r.root_path=? LIMIT 2",
        &[SqlValue::from(host_id), root_path],
    )?;
    match projects.as_slice() {
        [project] => column(project, "projects", "project_id").cloned(),
        _ => Ok(SqlValue::Null),
    }
}

/// The project that has this directory as a root on this host, when it is the only one.
pub fn unique_root_project(
    db: &dyn SqliteConnection,
    host_id: &str,
    root_path: &str,
) -> Result<Option<String>, SharedError> {
    let project = project_of_root(db, host_id, SqlValue::from(root_path))?;
    Ok(project.as_text().map(str::to_owned))
}

/// Gives every task without a host its host and its first facts, and with `assign_project` also the
/// project of its directory where it has none. THE CALLER HOLDS THE TRANSACTION.
pub fn initialize_legacy_task_identity(
    db: &dyn SqliteConnection,
    assign_project: bool,
    owner_host_id: Option<&str>,
) -> Result<(), SharedError> {
    let table = "tasks";
    if !table_exists(db, table)? {
        return Ok(());
    }
    let rows = db.all(
        "SELECT workspace_key,workspace_path,task_id,project_id FROM tasks WHERE host_id IS NULL",
        &[],
    )?;
    let update = TASK_TAKEOVER.prepare(db, table)?;
    let decided = if assign_project { OWNERSHIP_DECIDED } else { 0 };
    for row in &rows {
        let host_id = ensure_host_of_row(db, table, row, owner_host_id)?;
        let project = match column(row, table, "project_id")? {
            SqlValue::Null if assign_project => {
                let path = column(row, table, "workspace_path")?.clone();
                project_of_root(db, &host_id, path)?
            }
            project => project.clone(),
        };
        db.run(
            &update,
            &[
                SqlValue::from(host_id),
                project,
                SqlValue::from(decided),
                column(row, table, "workspace_key")?.clone(),
                column(row, table, "task_id")?.clone(),
            ],
        )?;
    }
    Ok(())
}

/// Gives every definition without a host its host, and the project of its directory where it has
/// none.
fn initialize_legacy_definitions(
    db: &dyn SqliteConnection,
    owner_host_id: Option<&str>,
) -> Result<(), SharedError> {
    for table in DEFINITION_TABLES {
        if !table_exists(db, table)? {
            continue;
        }
        let rows = db.all(
            &format!(
                "SELECT DISTINCT workspace_key,workspace_path,project_id FROM {table} \
                 WHERE host_id IS NULL"
            ),
            &[],
        )?;
        let update = DEFINITION_TAKEOVER.prepare(db, table)?;
        for row in &rows {
            let host_id = ensure_host_of_row(db, table, row, owner_host_id)?;
            let path = column(row, table, "workspace_path")?;
            let old_project = column(row, table, "project_id")?;
            // An older version adds definitions without running the migration again. `host_id` marks
            // the one handover: a project that is rightly none is not worked out a second time. That
            // version knew the working directory alone, so the additional directories stay `[]` and
            // the roots of today's project do not widen what may run unattended.
            let project = match old_project {
                SqlValue::Null => project_of_root(db, &host_id, path.clone())?,
                project => project.clone(),
            };
            db.run(
                &update,
                &[
                    SqlValue::from(host_id),
                    project,
                    column(row, table, "workspace_key")?.clone(),
                    path.clone(),
                    old_project.clone(),
                ],
            )?;
        }
    }
    Ok(())
}

/// The steps of [`reconcile_legacy`] inside its transaction, the commit included.
fn reconcile_steps(
    db: &dyn SqliteConnection,
    owner_host_id: Option<&str>,
) -> Result<(), SharedError> {
    // The desktop and a source server of one computer share one base, and the migration runs once for
    // each base: it adds the host of the first owner alone, and a new project of a later owner would
    // then fail at the foreign key of its host. So every start adds the host of its owner where it is
    // missing; the hosts and the projects of the tasks stay as they are.
    ensure_host(db, LOCAL, owner_host_id)?;
    initialize_legacy_task_identity(db, true, owner_host_id)?;
    initialize_legacy_definitions(db, owner_host_id)?;
    if table_exists(db, "tasks")? {
        db.exec(&format!(
            "UPDATE tasks SET handoff_pending=handoff_pending | {HANDOFF_DELETE} \
             WHERE deleted=1 AND coalesce(cli_deleted,0)=0;\n        \
             UPDATE tasks SET handoff_pending=handoff_pending | {HANDOFF_TITLE}\n        \
             WHERE title_overridden=1 AND (coalesce(cli_title_source,'')<>'custom' \
             OR coalesce(cli_title,'')<>title);"
        ))?;
    }
    db.exec("COMMIT")
}

/// Takes over, at a start of the program, every row that an older version left without a host. A
/// second run changes nothing. It begins and ends a transaction of its own: after an error every row
/// is as it was.
pub fn reconcile_legacy(
    db: &dyn SqliteConnection,
    owner_host_id: Option<&str>,
) -> Result<(), SharedError> {
    db.exec("BEGIN IMMEDIATE")?;
    let Err(error) = reconcile_steps(db, owner_host_id) else {
        return Ok(());
    };
    if db.is_transaction() {
        db.exec("ROLLBACK")?;
    }
    Err(error)
}

/// Gives a task that this version has just inserted its host and its first project, and takes no
/// fact of the command line from the old columns. THE CALLER HOLDS THE TRANSACTION, the one of the
/// INSERT.
pub fn admit_task_identity(
    db: &dyn SqliteConnection,
    task: &TaskIdentity<'_>,
    owner_host_id: Option<&str>,
) -> Result<(), SharedError> {
    let key = resolve_workspace_key(task.workspace_path, task.workspace_identity);
    let host_id = ensure_host(db, &key, owner_host_id)?;
    let project = project_of_root(db, &host_id, SqlValue::from(task.workspace_path))?;
    db.run(
        "UPDATE tasks SET host_id=?,root_path=workspace_path,project_id=?,\
         handoff_pending=handoff_pending | ? \
         WHERE workspace_key=? AND task_id=? AND host_id IS NULL",
        &[
            SqlValue::from(host_id),
            project,
            SqlValue::from(OWNERSHIP_DECIDED),
            SqlValue::from(key),
            SqlValue::from(task.task_id),
        ],
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rusqlite::types::{Value as Bound, ValueRef};
    use serde_json::{Map, Value, json};
    use zc_shared::errors::SharedError;
    use zc_shared::sqlite_migrations::contract::{SqlRow, SqlValue, SqliteConnection};

    use super::{
        DEFINITION_TAKEOVER, HANDOFF_DELETE, HANDOFF_ORPHAN, HANDOFF_TITLE, OWNERSHIP_DECIDED,
        TASK_TAKEOVER, TaskIdentity, admit_task_identity, column, ensure_host, host_for_workspace,
        initialize_legacy_task_identity, reconcile_legacy, unique_root_project,
    };
    use crate::project_storage::schema::add_project_schema;

    const RECORD: &str = include_str!("../../../../lanes/t26/legacy_tasks_probe.out");
    const DUMPED: [&str; 6] = [
        "hosts",
        "projects",
        "project_roots",
        "tasks",
        "automations",
        "off_peak_tasks",
    ];
    const NO_KEY: &str = "automations.workspace_key is not a text, so its row names no host";

    /// What the port asks where the original prepares: the number of the `text` row of the SELECT
    /// that stands before it, and the question.
    const QUESTIONS: [(u64, &str); 3] = [
        (
            3,
            "SELECT host_id,workspace_path,root_path,project_id,title,cli_title,title_overridden,\
             cli_title_source,created_at,cli_created_at,updated_at,cli_updated_at,task_status,\
             cli_last_outcome,cli_deleted,handoff_pending,deleted,workspace_key,task_id \
             FROM tasks LIMIT 0",
        ),
        (
            6,
            "SELECT host_id,project_id,additional_directories,workspace_key,workspace_path \
             FROM automations LIMIT 0",
        ),
        (
            8,
            "SELECT host_id,project_id,additional_directories,workspace_key,workspace_path \
             FROM off_peak_tasks LIMIT 0",
        ),
    ];

    /// The pairs of definitions of one directory: the projects that the original leaves them, those
    /// that the port leaves them, and how many rows each UPDATE of a definition changes.
    type Pair = (
        &'static str,
        [&'static str; 2],
        [&'static str; 2],
        &'static [usize],
    );
    const PAIRS: [Pair; 6] = [
        (
            "definitions-of-two-projects",
            ["p1", "p1"],
            ["p1", "p2"],
            &[1, 1],
        ),
        (
            "definitions-project-then-none",
            ["p2", "p2"],
            ["p2", "p1"],
            &[1, 1],
        ),
        (
            "definitions-none-then-project",
            ["p1", "p1"],
            ["p1", "p2"],
            &[1, 1],
        ),
        (
            "definitions-of-two-projects-off-peak",
            ["p1", "p1"],
            ["p1", "p2"],
            &[1, 1],
        ),
        (
            "definitions-one-with-a-host",
            ["p2", "p3"],
            ["p2", "p3"],
            &[1],
        ),
        ("definitions-empty-project", ["", ""], ["", "p1"], &[1, 1]),
    ];

    /// The words of SQLite alone, as node:sqlite gives them.
    fn failure(error: rusqlite::Error) -> SharedError {
        SharedError::message(match error {
            rusqlite::Error::SqliteFailure(_, Some(message)) => message,
            rusqlite::Error::SqlInputError { msg, .. } => msg,
            other => other.to_string(),
        })
    }

    fn is_question(sql: &str) -> bool {
        QUESTIONS.iter().any(|(_, question)| *question == sql)
    }

    /// One call that reached the base, with the number of rows it changed.
    struct Call {
        sql: String,
        values: Vec<SqlValue>,
        changed: usize,
    }

    /// A base in memory that lists its calls. The calls whose numbers are in `fails`, counted from 1,
    /// fail instead of running; a question has a number only when `counts_questions`, so that the
    /// numbers of the record hold. As in the probe, a statement is prepared before its call is
    /// listed; a question, which has no call in the record, is listed first.
    struct Door {
        base: rusqlite::Connection,
        fails: Vec<usize>,
        counts_questions: bool,
        calls: RefCell<Vec<Call>>,
    }

    impl Door {
        fn step(&self, sql: &str, values: &[SqlValue]) -> Result<(), SharedError> {
            let mut calls = self.calls.borrow_mut();
            calls.push(Call {
                sql: sql.to_owned(),
                values: values.to_vec(),
                changed: 0,
            });
            let has_number = |sql: &str| self.counts_questions || !is_question(sql);
            let number = calls.iter().filter(|call| has_number(&call.sql)).count();
            if has_number(sql) && self.fails.contains(&number) {
                return Err(SharedError::message(format!("planted {number}")));
            }
            Ok(())
        }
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

    impl SqliteConnection for Door {
        fn exec(&self, sql: &str) -> Result<(), SharedError> {
            self.step(sql, &[])?;
            self.base.execute_batch(sql).map_err(failure)
        }

        fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            if is_question(sql) {
                self.step(sql, params)?;
            }
            let mut statement = self.base.prepare(sql).map_err(failure)?;
            if !is_question(sql) {
                self.step(sql, params)?;
            }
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

        fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError> {
            let mut statement = self.base.prepare(sql).map_err(failure)?;
            self.step(sql, params)?;
            let changed = statement
                .execute(rusqlite::params_from_iter(bound(params)))
                .map_err(failure)?;
            if let Some(call) = self.calls.borrow_mut().last_mut() {
                call.changed = changed;
            }
            Ok(())
        }

        fn is_transaction(&self) -> bool {
            !self.base.is_autocommit()
        }

        fn open(&self, _: &str, _: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
            Err(SharedError::message("no base is opened here"))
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

    fn number(value: &Value) -> usize {
        value.as_u64().expect("a number of the record") as usize
    }

    fn json_of(value: &SqlValue) -> Value {
        match value {
            SqlValue::Null => Value::Null,
            SqlValue::Integer(value) => json!(value),
            SqlValue::Real(value) => json!(value),
            SqlValue::Text(value) => json!(value),
            SqlValue::Blob(value) => json!({ "blob": value }),
        }
    }

    /// The base of a `base` row, in memory, made as the probe made it.
    fn base_of(row: &Value) -> Door {
        let mut door = Door {
            base: rusqlite::Connection::open_in_memory().expect("a base in memory opens"),
            fails: Vec::new(),
            counts_questions: false,
            calls: RefCell::new(Vec::new()),
        };
        let batch = |door: &Door, sqls: &Value| {
            for sql in list(sqls) {
                door.base
                    .execute_batch(text(sql))
                    .expect("a statement of the record runs");
            }
        };
        batch(&door, &row["tables"]);
        if row["project"] == true {
            add_project_schema(&door).expect("the schema of the projects is added");
        }
        batch(&door, &row["seed"]);
        door.calls.get_mut().clear();
        door
    }

    /// Every column of every row of every table. Its own calls are not listed.
    fn dump(door: &Door) -> Value {
        assert!(door.fails.is_empty(), "a base is read with no failure left");
        let read = |sql: &str| {
            let calls = door.calls.take();
            let answer = door.all(sql, &[]).expect("the base is read");
            door.calls.replace(calls);
            answer
        };
        let mut answer = Map::new();
        for table in DUMPED {
            let stands = read(&format!(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='{table}'"
            ));
            if stands.is_empty() {
                continue;
            }
            let rows = read(&format!("SELECT * FROM {table} ORDER BY rowid"))
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|(name, value)| (name.clone(), json_of(value)))
                        .collect::<Map<_, _>>()
                })
                .map(Value::Object)
                .collect();
            answer.insert(table.to_owned(), rows);
        }
        Value::Object(answer)
    }

    /// One of the calls of a case, by the names of the original.
    fn invoke(door: &Door, call: &Value) -> Result<Value, SharedError> {
        let owner = call["owner"].as_str();
        match text(&call["fn"]) {
            "reconcileLegacy" => reconcile_legacy(door, owner).map(|()| Value::Null),
            "initializeLegacyTaskIdentity" => {
                initialize_legacy_task_identity(door, call["assign"] == true, owner)
                    .map(|()| Value::Null)
            }
            "ensureHost" => ensure_host(door, text(&call["key"]), owner).map(Value::from),
            "uniqueRootProject" => {
                unique_root_project(door, text(&call["hostId"]), text(&call["rootPath"]))
                    .map(Value::from)
            }
            "admitTaskIdentity" => {
                let task = TaskIdentity {
                    workspace_path: text(&call["workspacePath"]),
                    workspace_identity: call["workspaceIdentity"].as_str(),
                    task_id: text(&call["taskId"]),
                };
                admit_task_identity(door, &task, owner).map(|()| Value::Null)
            }
            other => panic!("the record names a call without a port: {other}"),
        }
    }

    fn is_definition_update(sql: &str) -> bool {
        sql.starts_with("UPDATE automations ") || sql.starts_with("UPDATE off_peak_tasks ")
    }

    /// The calls that the port makes where the original made those of `row`: the same, but for the
    /// questions and for the ruled condition of the definitions.
    fn expected_calls(row: &Value, texts: &[Value]) -> Vec<(String, Vec<Value>)> {
        let mut answer: Vec<(String, Vec<Value>)> = Vec::new();
        for (index, call) in list(&row["statements"]).iter().enumerate() {
            let mut sql = text(&texts[number(&call[0])]["sql"]).to_owned();
            let mut values = list(&call[1]).clone();
            if is_definition_update(&sql) {
                // The project that the row was read with: none where one was looked up just before.
                let looked_up = answer
                    .last()
                    .is_some_and(|(before, _)| before.starts_with("SELECT p.project_id"));
                let old = if looked_up {
                    Value::Null
                } else {
                    values[1].clone()
                };
                sql.push_str(" AND project_id IS ?");
                values.push(old);
            }
            answer.push((sql, values));
            let failed = list(&row["fails"]).iter().any(|at| number(at) == index + 1);
            let question = QUESTIONS.iter().find(|(before, _)| call[0] == *before);
            if let Some((_, question)) = question
                && !failed
            {
                answer.push(((*question).to_owned(), Vec::new()));
            }
        }
        answer
    }

    /// The projects of the definitions in a dump, in their order.
    fn projects(dump: &Value) -> Vec<Value> {
        ["automations", "off_peak_tasks"]
            .iter()
            .flat_map(|table| list(&dump[*table]))
            .map(|row| row["project_id"].clone())
            .collect()
    }

    /// Fails with the number of the wrong places and the names of the first ones, never a value. A
    /// wrong answer or a wrong row is named before a wrong call.
    fn assert_none(wrong: &[String]) {
        let mut first: Vec<&String> = wrong.iter().collect();
        first.sort_by_key(|place| place.ends_with("the calls"));
        first.truncate(12);
        assert!(wrong.is_empty(), "{} differ, first {first:?}", wrong.len());
    }

    #[test]
    fn the_constants_and_the_hosts_are_the_originals() {
        let constants = &rows("constants")[0];
        assert_eq!(constants["HANDOFF_DELETE"], HANDOFF_DELETE);
        assert_eq!(constants["HANDOFF_TITLE"], HANDOFF_TITLE);
        assert_eq!(constants["HANDOFF_ORPHAN"], HANDOFF_ORPHAN);
        assert_eq!(constants["OWNERSHIP_DECIDED"], OWNERSHIP_DECIDED);
        let keys = rows("host-key");
        assert_eq!(keys.len(), 12);
        for (number, row) in keys.iter().enumerate() {
            let host = host_for_workspace(text(&row["key"]));
            assert!(
                row["answer"] == json!({ "hostId": host.host_id, "kind": host.kind }),
                "host-key {number}"
            );
        }
    }

    #[test]
    fn every_case_answers_asks_and_leaves_what_the_original_does() {
        let bases = rows("base");
        let texts = rows("text");
        let cases = rows("case");
        assert_eq!(cases.len(), 112);
        let mut wrong = Vec::new();
        for row in &cases {
            let name = text(&row["name"]);
            let base = &bases[number(&row["base"])];
            let mut door = base_of(base);
            assert!(dump(&door) == base["before"], "{name}: the base before");

            door.fails = list(&row["fails"]).iter().map(number).collect();
            let answers: Vec<Value> = list(&row["calls"])
                .iter()
                .map(|call| {
                    let (value, error) = match invoke(&door, call) {
                        Ok(value) => (value, Value::Null),
                        Err(error) => (Value::Null, json!(error.to_string())),
                    };
                    json!({ "value": value, "error": error, "open": door.is_transaction() })
                })
                .collect();
            door.fails.clear();

            let mut expected = row["answers"].clone();
            let mut after = if row["same"] == true {
                base["before"].clone()
            } else {
                row["after"].clone()
            };
            if name == "definition-without-a-key" {
                expected[0]["error"] = json!(NO_KEY);
            }
            if let Some((_, _, kept, _)) = PAIRS.iter().find(|pair| pair.0 == name) {
                let table = if name.ends_with("-off-peak") {
                    "off_peak_tasks"
                } else {
                    "automations"
                };
                for (index, project) in kept.iter().enumerate() {
                    after[table][index]["project_id"] = json!(project);
                }
            }
            let calls: Vec<(String, Vec<Value>)> = door
                .calls
                .borrow()
                .iter()
                .map(|call| (call.sql.clone(), call.values.iter().map(json_of).collect()))
                .collect();
            if Value::from(answers) != expected {
                wrong.push(format!("{name}: the answers"));
            }
            if calls != expected_calls(row, &texts) {
                wrong.push(format!("{name}: the calls"));
            }
            if dump(&door) != after {
                wrong.push(format!("{name}: the base after"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_question_misses_the_column_that_its_statement_misses() {
        for (takeover, table, stands, added) in [
            (
                &TASK_TAKEOVER,
                "tasks",
                "workspace_key,workspace_path,task_id,project_id,host_id",
                14,
            ),
            (
                &DEFINITION_TAKEOVER,
                "automations",
                "workspace_key,workspace_path,project_id,host_id",
                1,
            ),
            (&TASK_TAKEOVER, "tasks", "unrelated", 19),
            (&DEFINITION_TAKEOVER, "off_peak_tasks", "unrelated", 5),
        ] {
            let base = rusqlite::Connection::open_in_memory().expect("a base in memory opens");
            base.execute_batch(&format!("CREATE TABLE {table} ({stands});"))
                .expect("the table is made");
            let missed = |sql: String| base.prepare(&sql).err().map(failure);
            let mut count = 0;
            while let Some(error) = missed(takeover.statement(table)) {
                assert!(
                    missed(takeover.question(table)).as_ref() == Some(&error),
                    "{table}: another column is missed first after {count}"
                );
                let message = error.to_string();
                let column = message
                    .strip_prefix("no such column: ")
                    .expect("a column is missed and nothing else");
                base.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column};"))
                    .expect("the column is added once");
                count += 1;
            }
            assert!(
                missed(takeover.question(table)).is_none(),
                "{table}: the question asks for more"
            );
            assert_eq!(count, added, "{table}");
        }
    }

    #[test]
    fn each_definition_of_one_directory_keeps_its_project() {
        let bases = rows("base");
        let cases = rows("case");
        let mut wrong = Vec::new();
        for (name, original, kept, changes) in PAIRS {
            let row = cases
                .iter()
                .find(|row| row["name"] == name)
                .expect("a pair of the record");
            assert!(
                projects(&row["after"]) == original,
                "{name}: the original's"
            );
            let door = base_of(&bases[number(&row["base"])]);
            reconcile_legacy(&door, None).expect("the pair is taken over");
            if projects(&dump(&door)) != kept {
                wrong.push(format!("{name}: the projects"));
            }
            let changed: Vec<usize> = door
                .calls
                .borrow()
                .iter()
                .filter(|call| is_definition_update(&call.sql))
                .map(|call| call.changed)
                .collect();
            if changed != changes {
                wrong.push(format!("{name}: the rows of each statement"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_failure_at_any_call_leaves_every_row_as_it_was() {
        let base = &rows("base")[0];
        let clean = base_of(base);
        reconcile_legacy(&clean, None).expect("the rich base is taken over");
        let total = clean.calls.borrow().len();
        // The 60 calls of the original and the three questions.
        assert_eq!(total, 63);
        assert!(clean.calls.borrow()[total - 1].sql == "COMMIT");
        assert!(dump(&clean) != base["before"], "the run changes rows");
        let mut wrong = Vec::new();
        for number in 1..=total {
            let mut door = base_of(base);
            door.counts_questions = true;
            door.fails = vec![number];
            let error = reconcile_legacy(&door, None).err();
            door.fails.clear();
            if error != Some(SharedError::message(format!("planted {number}"))) {
                wrong.push(format!("{number}: the error"));
            }
            if door.is_transaction() {
                wrong.push(format!("{number}: the transaction is open"));
            }
            if dump(&door) != base["before"] {
                wrong.push(format!("{number}: the rows"));
            }
        }
        assert_none(&wrong);
    }

    #[test]
    fn a_second_run_changes_nothing() {
        let cases = rows("case");
        let rich = cases
            .iter()
            .find(|row| row["name"] == "rich")
            .expect("the rich case of the record");
        let door = base_of(&rows("base")[0]);
        for run in ["first", "second"] {
            reconcile_legacy(&door, None).expect("the rows are taken over");
            assert!(dump(&door) == rich["after"], "the rows after the {run} run");
        }
    }

    #[test]
    fn a_key_that_is_no_text_is_named_by_its_column_alone() {
        for (table, key) in [
            ("automations", "NULL"),
            ("automations", "x'7365637265742d6b6579'"),
            ("off_peak_tasks", "NULL"),
        ] {
            let seed = format!(
                "INSERT INTO {table}(id,workspace_key,workspace_path) \
                 VALUES('secret-id',{key},'/secret/path');"
            );
            let door = base_of(&json!({
                "tables": [
                    "CREATE TABLE automations (id TEXT, workspace_key TEXT, workspace_path TEXT);",
                    "CREATE TABLE off_peak_tasks (id TEXT, workspace_key TEXT, workspace_path TEXT);",
                ],
                "project": true,
                "seed": [seed],
            }));
            let before = dump(&door);
            let error = reconcile_legacy(&door, None).err();
            let named = SharedError::message(NO_KEY.replace("automations", table));
            assert!(error == Some(named), "{table}: the column alone is named");
            assert!(!door.is_transaction(), "{table}: the transaction is closed");
            assert!(dump(&door) == before, "{table}: the rows are as before");
        }
        let missing = column(&Vec::new(), "tasks", "project_id").err();
        let named = SharedError::message("tasks.project_id is missing from the answer");
        assert!(missing == Some(named), "a column that the answer lacks");
    }
}
