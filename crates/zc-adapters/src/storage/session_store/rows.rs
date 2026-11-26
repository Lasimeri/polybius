//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/rows.ts`: the row shapes
//! of the session tables, and (Rust only) the `node:sqlite` layer every storage module uses.
//!
//! The TypeScript row interfaces are casts of `statement.get()` / `.all()` results. Here each
//! row struct has `from_row`, which reads the columns by name and fails with a `TypeError` when a
//! column is missing or holds another SQLite type (the TypeScript would carry the wrong value on).
//!
//! # The `node:sqlite` layer
//!
//! The storage modules use exactly this part of `node:sqlite`: `new DatabaseSync(path,
//! { timeout })`, `db.exec(sql)`, `db.prepare(sql).get / all / run(...positional params)`,
//! `result.changes`, `db.isTransaction`, `db.isOpen` and `db.close()` (no named parameters, no
//! BigInt reads, no user functions, no `iterate`). [`SqliteDb`] provides the same operations
//! over `rusqlite` (bundled SQLite):
//!
//! - Opening uses `SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE` (no URI filenames), sets
//!   `busy_timeout` to the `timeout` option, turns foreign keys on and double-quoted string
//!   literals off for DDL and DML: the defaults of `DatabaseSync` (`enableForeignKeyConstraints:
//!   true`, `enableDoubleQuotedStringLiterals: false`).
//! - Values ([`SqlValue`], the type `zc_shared::sqlite_migrations` already uses): `NULL` is
//!   `Null`, `INTEGER` is `Integer(i64)` (`node:sqlite` returns a JavaScript number and throws for
//!   integers beyond 2^53; Rust keeps all 64 bits), `REAL` is `Real`, `TEXT` is `Text`, `BLOB` is
//!   `Blob` (a `Uint8Array` in JavaScript). Integer-valued numbers are bound as `INTEGER`
//!   (`node:sqlite` binds every JavaScript number as a double; every column the store writes a
//!   number to has INTEGER affinity, which stores both the same way). JavaScript booleans never
//!   reach SQLite in the TypeScript (it writes `0` / `1`). `undefined` is never bound (the
//!   TypeScript maps it to `null` first).
//! - JSON text columns are written with `zc_json::stringify` (byte-identical to
//!   `JSON.stringify`, key order kept) and read with `serde_json` (`preserve_order`).
//! - [`SharedDb`] is the one connection of a store behind a mutex: the store, its journal store
//!   and every transaction take it for the whole operation, which gives the serial order the
//!   single JavaScript thread gives the TypeScript.

use std::cell::RefCell;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::types::{Value as RusqliteValue, ValueRef};
use rusqlite::{Connection, OpenFlags};
use zc_shared::errors::SharedError;
pub use zc_shared::sqlite_migrations::contract::SqlValue;
use zc_shared::sqlite_migrations::contract::{SqlRow, SqliteConnection};

use super::errors::{SqliteError, StorageError};

/// A `session` row.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub parent_id: Option<String>,
    pub trace_id: Option<String>,
    pub task_type: String,
    pub slug: String,
    pub directory: String,
    pub path: Option<String>,
    pub title: String,
    pub title_source: Option<String>,
    pub title_message_id: Option<String>,
    pub version: String,
    pub share_url: Option<String>,
    pub summary_additions: Option<i64>,
    pub summary_deletions: Option<i64>,
    pub summary_files: Option<i64>,
    pub summary_diffs: Option<String>,
    pub revert: Option<String>,
    pub permission: Option<String>,
    pub time_created: i64,
    pub time_updated: i64,
    pub time_title_updated: Option<i64>,
    pub time_compacting: Option<i64>,
    pub time_archived: Option<i64>,
    pub time_deleted: Option<i64>,
    /// `"completed" | "error" | "interrupted" | null`.
    pub last_outcome: Option<String>,
}

impl SessionRow {
    /// Reads a `select *` row of `session`.
    pub fn from_row(row: &Row) -> Result<SessionRow, StorageError> {
        Ok(SessionRow {
            id: row.text("id")?,
            project_id: row.text("project_id")?,
            workspace_id: row.opt_text("workspace_id")?,
            parent_id: row.opt_text("parent_id")?,
            trace_id: row.opt_text("trace_id")?,
            task_type: row.text("task_type")?,
            slug: row.text("slug")?,
            directory: row.text("directory")?,
            path: row.opt_text("path")?,
            title: row.text("title")?,
            title_source: row.opt_text("title_source")?,
            title_message_id: row.opt_text("title_message_id")?,
            version: row.text("version")?,
            share_url: row.opt_text("share_url")?,
            summary_additions: row.opt_int("summary_additions")?,
            summary_deletions: row.opt_int("summary_deletions")?,
            summary_files: row.opt_int("summary_files")?,
            summary_diffs: row.opt_text("summary_diffs")?,
            revert: row.opt_text("revert")?,
            permission: row.opt_text("permission")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            time_title_updated: row.opt_int("time_title_updated")?,
            time_compacting: row.opt_int("time_compacting")?,
            time_archived: row.opt_int("time_archived")?,
            time_deleted: row.opt_int("time_deleted")?,
            last_outcome: row.opt_text("last_outcome")?,
        })
    }
}

/// A `message` row.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    pub id: String,
    pub session_id: String,
    pub sequence: Option<i64>,
    pub time_created: i64,
    pub time_updated: i64,
    pub data: String,
}

impl MessageRow {
    /// Reads a `select *` row of `message`.
    pub fn from_row(row: &Row) -> Result<MessageRow, StorageError> {
        Ok(MessageRow {
            id: row.text("id")?,
            session_id: row.text("session_id")?,
            sequence: row.opt_int("sequence")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            data: row.text("data")?,
        })
    }
}

/// A `part` row.
#[derive(Debug, Clone, PartialEq)]
pub struct PartRow {
    pub id: String,
    pub message_id: String,
    pub session_id: String,
    pub sequence: Option<i64>,
    pub time_created: i64,
    pub time_updated: i64,
    pub data: String,
}

impl PartRow {
    /// Reads a `select *` row of `part`.
    pub fn from_row(row: &Row) -> Result<PartRow, StorageError> {
        Ok(PartRow {
            id: row.text("id")?,
            message_id: row.text("message_id")?,
            session_id: row.text("session_id")?,
            sequence: row.opt_int("sequence")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            data: row.text("data")?,
        })
    }
}

/// A `session_entry` row.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionEntryRow {
    pub id: String,
    pub session_id: String,
    pub type_: String,
    pub time_created: i64,
    pub time_updated: i64,
    pub data: String,
}

impl SessionEntryRow {
    /// Reads a `select *` row of `session_entry`.
    pub fn from_row(row: &Row) -> Result<SessionEntryRow, StorageError> {
        Ok(SessionEntryRow {
            id: row.text("id")?,
            session_id: row.text("session_id")?,
            type_: row.text("type")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            data: row.text("data")?,
        })
    }
}

/// A `todo` row.
#[derive(Debug, Clone, PartialEq)]
pub struct TodoRow {
    pub session_id: String,
    pub content: String,
    pub status: String,
    pub priority: String,
    pub position: i64,
    pub time_created: i64,
    pub time_updated: i64,
}

impl TodoRow {
    /// Reads a `select *` row of `todo`.
    pub fn from_row(row: &Row) -> Result<TodoRow, StorageError> {
        Ok(TodoRow {
            session_id: row.text("session_id")?,
            content: row.text("content")?,
            status: row.text("status")?,
            priority: row.text("priority")?,
            position: row.int("position")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
        })
    }
}

/// A `permission` row.
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRow {
    pub project_id: String,
    pub time_created: i64,
    pub time_updated: i64,
    pub data: String,
}

impl PermissionRow {
    /// Reads a `select *` row of `permission`.
    pub fn from_row(row: &Row) -> Result<PermissionRow, StorageError> {
        Ok(PermissionRow {
            project_id: row.text("project_id")?,
            time_created: row.int("time_created")?,
            time_updated: row.int("time_updated")?,
            data: row.text("data")?,
        })
    }
}

/// The `value` column of a `local_setting` row.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalSettingRow {
    pub value: String,
}

impl LocalSettingRow {
    /// Reads a row that selects `value`.
    pub fn from_row(row: &Row) -> Result<LocalSettingRow, StorageError> {
        Ok(LocalSettingRow {
            value: row.text("value")?,
        })
    }
}

/// An `input_history` row.
#[derive(Debug, Clone, PartialEq)]
pub struct InputHistoryRow {
    pub id: String,
    pub project_id: String,
    pub session_id: Option<String>,
    pub text: String,
    pub attachments: Option<String>,
    pub kind: String,
    pub time_created: i64,
}

impl InputHistoryRow {
    /// Reads a `select *` row of `input_history`.
    pub fn from_row(row: &Row) -> Result<InputHistoryRow, StorageError> {
        Ok(InputHistoryRow {
            id: row.text("id")?,
            project_id: row.text("project_id")?,
            session_id: row.opt_text("session_id")?,
            text: row.text("text")?,
            attachments: row.opt_text("attachments")?,
            kind: row.text("kind")?,
            time_created: row.int("time_created")?,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The node:sqlite layer
// ---------------------------------------------------------------------------------------------

/// One result row: the columns in statement order (the object `statement.get()` returns).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    columns: Vec<(String, SqlValue)>,
}

fn type_error(column: &str, expected: &str, found: Option<&SqlValue>) -> StorageError {
    let found = match found {
        None => "no such column",
        Some(SqlValue::Null) => "NULL",
        Some(SqlValue::Integer(_)) => "INTEGER",
        Some(SqlValue::Real(_)) => "REAL",
        Some(SqlValue::Text(_)) => "TEXT",
        Some(SqlValue::Blob(_)) => "BLOB",
    };
    StorageError::Error {
        name: "TypeError".to_string(),
        message: format!("column {column}: expected {expected}, found {found}"),
    }
}

fn integral(value: f64) -> Option<i64> {
    // In range and without a fraction: exact as i64.
    (value.fract() == 0.0 && value.abs() < 9.223_372_036_854_775e18).then_some(value as i64)
}

impl Row {
    /// Builds a row from `(column, value)` pairs.
    pub fn new(columns: Vec<(String, SqlValue)>) -> Row {
        Row { columns }
    }

    /// The value of a column (`row[column]`); `None` when the statement has no such column.
    pub fn get(&self, column: &str) -> Option<&SqlValue> {
        self.columns
            .iter()
            .find(|(name, _)| name == column)
            .map(|(_, value)| value)
    }

    /// The columns in statement order.
    pub fn columns(&self) -> &[(String, SqlValue)] {
        &self.columns
    }

    /// A `TEXT` column that is never `NULL`.
    pub fn text(&self, column: &str) -> Result<String, StorageError> {
        match self.get(column) {
            Some(SqlValue::Text(text)) => Ok(text.clone()),
            other => Err(type_error(column, "TEXT", other)),
        }
    }

    /// A nullable `TEXT` column.
    pub fn opt_text(&self, column: &str) -> Result<Option<String>, StorageError> {
        match self.get(column) {
            Some(SqlValue::Null) => Ok(None),
            Some(SqlValue::Text(text)) => Ok(Some(text.clone())),
            other => Err(type_error(column, "TEXT or NULL", other)),
        }
    }

    /// An integer column that is never `NULL` (an integer-valued `REAL` is accepted: both are a
    /// JavaScript number).
    pub fn int(&self, column: &str) -> Result<i64, StorageError> {
        match self.get(column) {
            Some(SqlValue::Integer(value)) => Ok(*value),
            Some(SqlValue::Real(value)) if integral(*value).is_some() => {
                Ok(integral(*value).unwrap_or_default())
            }
            other => Err(type_error(column, "INTEGER", other)),
        }
    }

    /// A nullable integer column.
    pub fn opt_int(&self, column: &str) -> Result<Option<i64>, StorageError> {
        match self.get(column) {
            Some(SqlValue::Null) => Ok(None),
            _ => self.int(column).map(Some),
        }
    }

    /// A numeric column as a JavaScript number.
    pub fn num(&self, column: &str) -> Result<f64, StorageError> {
        match self.get(column) {
            // A JavaScript number holds integers up to 2^53 exactly.
            Some(SqlValue::Integer(value)) => Ok(*value as f64),
            Some(SqlValue::Real(value)) => Ok(*value),
            other => Err(type_error(column, "a number", other)),
        }
    }

    /// A nullable numeric column as a JavaScript number.
    pub fn opt_num(&self, column: &str) -> Result<Option<f64>, StorageError> {
        match self.get(column) {
            Some(SqlValue::Null) => Ok(None),
            _ => self.num(column).map(Some),
        }
    }

    /// The column as the JavaScript value `node:sqlite` returns (`null`, a number, a string;
    /// a BLOB as an array of bytes); `Value::Null` when the column is absent.
    pub fn json(&self, column: &str) -> serde_json::Value {
        match self.get(column) {
            None | Some(SqlValue::Null) => serde_json::Value::Null,
            Some(SqlValue::Integer(value)) => serde_json::Value::from(*value),
            Some(SqlValue::Real(value)) => zc_json::number::canonical(*value)
                .map_or(serde_json::Value::Null, serde_json::Value::Number),
            Some(SqlValue::Text(text)) => serde_json::Value::from(text.clone()),
            Some(SqlValue::Blob(bytes)) => serde_json::Value::from(bytes.clone()),
        }
    }
}

/// The result of `statement.run()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunResult {
    /// `changes`: rows changed by the statement.
    pub changes: i64,
    /// `lastInsertRowid`.
    pub last_insert_rowid: i64,
}

/// A value bound to a statement parameter (`SQLInputValue`).
pub trait IntoSql {
    /// The SQLite value.
    fn into_sql(self) -> SqlValue;
}

impl IntoSql for SqlValue {
    fn into_sql(self) -> SqlValue {
        self
    }
}

impl IntoSql for &str {
    fn into_sql(self) -> SqlValue {
        SqlValue::Text(self.to_string())
    }
}

impl IntoSql for String {
    fn into_sql(self) -> SqlValue {
        SqlValue::Text(self)
    }
}

impl IntoSql for &String {
    fn into_sql(self) -> SqlValue {
        SqlValue::Text(self.clone())
    }
}

impl IntoSql for i64 {
    fn into_sql(self) -> SqlValue {
        SqlValue::Integer(self)
    }
}

impl IntoSql for f64 {
    fn into_sql(self) -> SqlValue {
        match integral(self) {
            Some(value) => SqlValue::Integer(value),
            None => SqlValue::Real(self),
        }
    }
}

impl<T: IntoSql> IntoSql for Option<T> {
    fn into_sql(self) -> SqlValue {
        self.map_or(SqlValue::Null, IntoSql::into_sql)
    }
}

/// Builds a parameter array from expressions of [`IntoSql`] types.
macro_rules! sql_params {
    ($($value:expr),* $(,)?) => {
        [$($crate::storage::session_store::rows::IntoSql::into_sql($value)),*]
    };
}
pub(crate) use sql_params;

fn to_rusqlite(value: &SqlValue) -> RusqliteValue {
    match value {
        SqlValue::Null => RusqliteValue::Null,
        SqlValue::Integer(value) => RusqliteValue::Integer(*value),
        SqlValue::Real(value) => RusqliteValue::Real(*value),
        SqlValue::Text(text) => RusqliteValue::Text(text.clone()),
        SqlValue::Blob(bytes) => RusqliteValue::Blob(bytes.clone()),
    }
}

fn from_rusqlite(value: ValueRef<'_>) -> Result<SqlValue, SqliteError> {
    Ok(match value {
        ValueRef::Null => SqlValue::Null,
        ValueRef::Integer(value) => SqlValue::Integer(value),
        ValueRef::Real(value) => SqlValue::Real(value),
        ValueRef::Text(bytes) => SqlValue::Text(
            std::str::from_utf8(bytes)
                .map_err(|error| SqliteError::from(rusqlite::Error::Utf8Error(0, error)))?
                .to_string(),
        ),
        ValueRef::Blob(bytes) => SqlValue::Blob(bytes.to_vec()),
    })
}

/// A `DatabaseSync` connection.
pub struct SqliteDb {
    conn: Connection,
    path: String,
    /// The last SQLite failure handed out through the [`SqliteConnection`] trait, whose
    /// `SharedError` has no room for `errcode` (see [`SqliteDb::recover_error`]).
    last_shared_failure: RefCell<Option<SqliteError>>,
}

impl fmt::Debug for SqliteDb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteDb")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl SqliteDb {
    /// `new DatabaseSync(path, { timeout, readOnly })`.
    pub fn open(path: &str, timeout_ms: i64, read_only: bool) -> Result<SqliteDb, SqliteError> {
        let flags = if read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
        };
        let conn = Connection::open_with_flags(path, flags)?;
        conn.busy_timeout(Duration::from_millis(
            u64::try_from(timeout_ms).unwrap_or(0),
        ))?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DDL, false)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false)?;
        conn.set_prepared_statement_cache_capacity(128);
        Ok(SqliteDb {
            conn,
            path: path.to_string(),
            last_shared_failure: RefCell::new(None),
        })
    }

    /// Turns an error that came back through the [`SqliteConnection`] trait (the migration
    /// runner of zc-shared) into a [`StorageError`], restoring the SQLite error (with its
    /// `errcode`) when the error is the last SQLite failure this connection handed out.
    pub fn recover_error(&self, error: SharedError) -> StorageError {
        let last = self.last_shared_failure.borrow_mut().take();
        match (last, &error) {
            (Some(sqlite), SharedError::Error { name, message })
                if name == "Error" && *message == sqlite.message =>
            {
                StorageError::Sqlite(sqlite)
            }
            _ => StorageError::from(error),
        }
    }

    fn shared_failure(&self, error: SqliteError) -> SharedError {
        *self.last_shared_failure.borrow_mut() = Some(error.clone());
        StorageError::Sqlite(error).into()
    }

    /// The path the connection was opened with.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// `db.exec(sql)`: runs one or more statements.
    pub fn exec(&self, sql: &str) -> Result<(), SqliteError> {
        self.conn.execute_batch(sql).map_err(SqliteError::from)
    }

    /// `db.prepare(sql).all(...params)`.
    pub fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, SqliteError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let names: Vec<String> = statement.column_names().map(str::to_string).collect();
        let mut rows =
            statement.query(rusqlite::params_from_iter(params.iter().map(to_rusqlite)))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut columns = Vec::with_capacity(names.len());
            for (index, name) in names.iter().enumerate() {
                columns.push((name.clone(), from_rusqlite(row.get_ref(index)?)?));
            }
            out.push(Row { columns });
        }
        Ok(out)
    }

    /// `db.prepare(sql).get(...params)`: the first row, if any.
    pub fn get(&self, sql: &str, params: &[SqlValue]) -> Result<Option<Row>, SqliteError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let names: Vec<String> = statement.column_names().map(str::to_string).collect();
        let mut rows =
            statement.query(rusqlite::params_from_iter(params.iter().map(to_rusqlite)))?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let mut columns = Vec::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            columns.push((name.clone(), from_rusqlite(row.get_ref(index)?)?));
        }
        Ok(Some(Row { columns }))
    }

    /// `db.prepare(sql).run(...params)`: runs the statement to completion (rows it returns are
    /// discarded, as `node:sqlite` does).
    pub fn run(&self, sql: &str, params: &[SqlValue]) -> Result<RunResult, SqliteError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let mut rows =
            statement.query(rusqlite::params_from_iter(params.iter().map(to_rusqlite)))?;
        while rows.next()?.is_some() {}
        drop(rows);
        Ok(RunResult {
            changes: i64::try_from(self.conn.changes()).unwrap_or(i64::MAX),
            last_insert_rowid: self.conn.last_insert_rowid(),
        })
    }

    /// `db.isTransaction`.
    pub fn is_transaction(&self) -> bool {
        !self.conn.is_autocommit()
    }

    /// The TypeScript block `db.exec("begin immediate"); try { ...; db.exec("commit"); } catch
    /// (error) { db.exec("rollback"); throw error; }`: a failing `commit` also rolls back, and a
    /// failing `rollback` replaces the error, as in the TypeScript.
    pub fn immediate<T>(
        &self,
        body: impl FnOnce() -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        self.exec("begin immediate")?;
        let outcome = body().and_then(|value| {
            self.exec("commit")?;
            Ok(value)
        });
        match outcome {
            Ok(value) => Ok(value),
            Err(error) => {
                self.exec("rollback")?;
                Err(error)
            }
        }
    }
}

impl SqliteConnection for SqliteDb {
    fn exec(&self, sql: &str) -> Result<(), SharedError> {
        SqliteDb::exec(self, sql).map_err(|error| self.shared_failure(error))
    }

    fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
        SqliteDb::all(self, sql, params)
            .map(|rows| rows.into_iter().map(|row| row.columns).collect())
            .map_err(|error| self.shared_failure(error))
    }

    fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError> {
        SqliteDb::run(self, sql, params)
            .map(|_| ())
            .map_err(|error| self.shared_failure(error))
    }

    fn is_transaction(&self) -> bool {
        SqliteDb::is_transaction(self)
    }

    fn open(&self, path: &str, read_only: bool) -> Result<Box<dyn SqliteConnection>, SharedError> {
        SqliteDb::open(path, 0, read_only)
            .map(|db| Box::new(db) as Box<dyn SqliteConnection>)
            .map_err(|error| StorageError::from(error).into())
    }
}

/// The connection of a store, shared by the store and its journal store (`db.isOpen` is
/// [`SharedDb::is_open`], `db.close()` is [`SharedDb::close`]).
#[derive(Debug)]
pub struct SharedDb {
    inner: Mutex<Option<SqliteDb>>,
}

/// Exclusive access to an open connection; held for one store operation or transaction.
pub struct DbGuard<'a> {
    guard: MutexGuard<'a, Option<SqliteDb>>,
}

impl Deref for DbGuard<'_> {
    type Target = SqliteDb;

    fn deref(&self) -> &SqliteDb {
        self.guard
            .as_ref()
            .expect("a DbGuard is only built over an open connection")
    }
}

impl DerefMut for DbGuard<'_> {
    fn deref_mut(&mut self) -> &mut SqliteDb {
        self.guard
            .as_mut()
            .expect("a DbGuard is only built over an open connection")
    }
}

impl SharedDb {
    /// Shares an open connection.
    pub fn new(db: SqliteDb) -> SharedDb {
        SharedDb {
            inner: Mutex::new(Some(db)),
        }
    }

    /// Locks the connection; the `node:sqlite` "database is not open" error after `close`.
    pub fn lock(&self) -> Result<DbGuard<'_>, StorageError> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_none() {
            return Err(StorageError::error("database is not open"));
        }
        Ok(DbGuard { guard })
    }

    /// `db.isOpen`.
    pub fn is_open(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// `db.close()`; the "database is not open" error when it already was closed.
    pub fn close(&self) -> Result<(), StorageError> {
        let db = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        match db {
            Some(db) => db
                .conn
                .close()
                .map_err(|(_, error)| StorageError::from(error)),
            None => Err(StorageError::error("database is not open")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> SqliteDb {
        SqliteDb::open(":memory:", 0, false).expect("in-memory database opens")
    }

    #[test]
    fn values_round_trip_with_their_sqlite_types() {
        let db = memory();
        db.exec("create table t (a integer, b text, c real, d blob, e)")
            .expect("ddl");
        let big = 9_007_199_254_740_993_i64;
        db.run(
            "insert into t values (?, ?, ?, ?, ?)",
            &[
                SqlValue::Integer(big),
                SqlValue::Text("x".into()),
                SqlValue::Real(0.5),
                SqlValue::Blob(vec![1, 2]),
                SqlValue::Null,
            ],
        )
        .expect("insert");
        let row = db
            .get("select * from t", &[])
            .expect("select")
            .expect("one row");
        assert_eq!(row.int("a").expect("int"), big);
        assert_eq!(row.text("b").expect("text"), "x");
        assert_eq!(row.num("c").expect("num"), 0.5);
        assert_eq!(row.get("d"), Some(&SqlValue::Blob(vec![1, 2])));
        assert_eq!(row.opt_text("e").expect("null"), None);
        assert!(row.text("a").is_err());
        assert!(row.int("missing").is_err());
    }

    #[test]
    fn run_reports_changes_and_ignores_returned_rows() {
        let db = memory();
        db.exec("create table t (a integer)").expect("ddl");
        let result = db
            .run("insert into t values (1), (2)", &[])
            .expect("insert");
        assert_eq!(result.changes, 2);
        let mode = db
            .run("pragma journal_mode", &[])
            .expect("pragma returning a row");
        assert_eq!(mode.changes, 2);
        assert!(!db.is_transaction());
        db.exec("begin immediate").expect("begin");
        assert!(db.is_transaction());
        db.exec("rollback").expect("rollback");
    }

    #[test]
    fn double_quoted_strings_are_identifiers_only() {
        let db = memory();
        let error = db
            .get("select \"not a column\"", &[])
            .expect_err("DQS is off");
        assert_eq!(error.primary_code(), 1);
        assert!(
            error.message.contains("no such column"),
            "{}",
            error.message
        );
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let db = memory();
        db.exec("create table p (id text primary key); create table c (p text references p(id))")
            .expect("ddl");
        let error = db.run("insert into c values ('x')", &[]).expect_err("fk");
        assert_eq!(error.errcode, 787);
        assert_eq!(error.errstr, "constraint failed");
    }

    #[test]
    fn closed_shared_db_reports_not_open() {
        let shared = SharedDb::new(memory());
        assert!(shared.is_open());
        shared.close().expect("close");
        assert!(!shared.is_open());
        assert_eq!(
            shared.lock().err().map(|e| e.message()),
            Some("database is not open".into())
        );
    }

    #[test]
    fn params_macro_maps_options_and_numbers() {
        let none: Option<&str> = None;
        let params = sql_params!["a", 3_i64, none, 2.0_f64, 2.5_f64];
        assert_eq!(
            params,
            [
                SqlValue::Text("a".into()),
                SqlValue::Integer(3),
                SqlValue::Null,
                SqlValue::Integer(2),
                SqlValue::Real(2.5)
            ]
        );
    }
}
