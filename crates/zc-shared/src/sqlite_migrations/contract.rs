//! Port of `packages/shared/src/sqlite-migrations/contract.ts`: the contract of the SQLite
//! migration runner (migrations, backups, options, results).
//!
//! Differences from the TypeScript:
//! - `DatabaseSync` (`node:sqlite`) is the trait [`SqliteConnection`]: zc-shared links no SQLite
//!   library, so the crate that owns `rusqlite` implements it (the decision lane s11 recorded).
//!   It carries exactly the operations the migrations use: `exec` (several statements),
//!   `prepare(sql).all / get / run` with positional parameters, `isTransaction`, and opening
//!   another database file with the same driver (`new DatabaseSync(path)`).
//! - `SQLInputValue` / `SQLOutputValue` are [`SqlValue`]; integers are always read as
//!   [`SqlValue::Integer`] (what `setReadBigInts(true)` gives the snapshot code).
//! - Callbacks that may return a promise are blocking closures returning `Result`.
//! - `touchedTables` is a `Vec<String>`; the runner still rejects an empty list or an invalid
//!   name before any write (an absent list cannot be expressed).
//! - The error classes are structs with the TypeScript names and messages, converted into
//!   `SharedError::Error` with that class name.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, literal, object, string};

use crate::errors::SharedError;
use crate::zcode_task_types_core::literal_tag;

/// A value bound to or read from SQLite.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    /// `NULL`
    Null,
    /// An `INTEGER` (read as a `bigint`).
    Integer(i64),
    /// A `REAL`.
    Real(f64),
    /// A `TEXT`.
    Text(String),
    /// A `BLOB`.
    Blob(Vec<u8>),
}

impl SqlValue {
    /// The text of a `TEXT` value.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            SqlValue::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The integer of an `INTEGER` value.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            SqlValue::Integer(value) => Some(*value),
            _ => None,
        }
    }
}

impl From<&str> for SqlValue {
    fn from(text: &str) -> Self {
        SqlValue::Text(text.to_owned())
    }
}

impl From<String> for SqlValue {
    fn from(text: String) -> Self {
        SqlValue::Text(text)
    }
}

impl From<i64> for SqlValue {
    fn from(value: i64) -> Self {
        SqlValue::Integer(value)
    }
}

/// One result row: `(column name, value)` in column order.
pub type SqlRow = Vec<(String, SqlValue)>;

/// The value of `column` in `row` (`row[column]`).
pub fn row_value<'a>(row: &'a SqlRow, column: &str) -> Option<&'a SqlValue> {
    row.iter()
        .find(|(name, _)| name == column)
        .map(|(_, value)| value)
}

/// The operations of a `DatabaseSync` connection the migrations use.
pub trait SqliteConnection: Send {
    /// `db.exec(sql)`: runs one or more statements without results.
    fn exec(&self, sql: &str) -> Result<(), SharedError>;
    /// `db.prepare(sql).all(...params)`.
    fn all(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError>;
    /// `db.prepare(sql).get(...params)`: the first row, if any.
    fn get(&self, sql: &str, params: &[SqlValue]) -> Result<Option<SqlRow>, SharedError> {
        Ok(self.all(sql, params)?.into_iter().next())
    }
    /// `db.prepare(sql).run(...params)`.
    fn run(&self, sql: &str, params: &[SqlValue]) -> Result<(), SharedError>;
    /// `db.isTransaction`.
    fn is_transaction(&self) -> bool;
    /// `new DatabaseSync(path, { readOnly })` with the driver of this connection.
    fn open(&self, path: &str, read_only: bool) -> Result<Box<dyn SqliteConnection>, SharedError>;
}

/// A data backfill of a migration (`apply`).
pub type SqliteMigrationApply =
    Arc<dyn Fn(&dyn SqliteConnection) -> Result<(), SharedError> + Send + Sync>;

/// Historical SQL is a checksum input and must not change after release; `apply` is only for
/// migrations that backfill data.
#[derive(Clone)]
pub struct SqliteMigration {
    /// The migration id.
    pub id: String,
    /// When a development-branch migration moves, the old bookkeeping is kept; every existing
    /// alias must have the same SQL checksum.
    pub previous_ids: Option<Vec<String>>,
    /// The application version that introduced it.
    pub app_version: String,
    /// The SQL.
    pub sql: String,
    /// The tables the migration changes (and that are backed up).
    pub touched_tables: Vec<String>,
    /// The data backfill that runs instead of `sql`.
    pub apply: Option<SqliteMigrationApply>,
}

impl fmt::Debug for SqliteMigration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteMigration")
            .field("id", &self.id)
            .field("previous_ids", &self.previous_ids)
            .field("app_version", &self.app_version)
            .field("touched_tables", &self.touched_tables)
            .field("apply", &self.apply.is_some())
            .finish_non_exhaustive()
    }
}

/// One table of a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationBackupTable {
    /// The table name.
    pub name: String,
    /// The columns.
    pub columns: Vec<String>,
    /// The row count.
    pub rows: u64,
    /// The content hash.
    pub hash: String,
}

/// The journal table of a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationJournalTable {
    /// `"schema_migration"`
    SchemaMigration,
    /// `"tasks_schema_migration"`
    TasksSchemaMigration,
}

impl MigrationJournalTable {
    /// The table name.
    pub fn as_str(self) -> &'static str {
        match self {
            MigrationJournalTable::SchemaMigration => "schema_migration",
            MigrationJournalTable::TasksSchemaMigration => "tasks_schema_migration",
        }
    }
}

literal_tag!(
    /// Why a backup was skipped.
    MigrationBackupSkipped => "insufficient-space"
);

/// The metadata of a migration backup (`backup.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationBackup {
    /// Always `1`.
    pub version: u64,
    /// The database name.
    pub database: String,
    /// The journal table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub journal_table: Option<MigrationJournalTable>,
    /// The migrations the backup precedes.
    pub migrations: Vec<String>,
    /// The tables.
    pub tables: Vec<MigrationBackupTable>,
    /// Set when no volume had room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<MigrationBackupSkipped>,
}

/// The column of the applied time in the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppliedAtColumn {
    /// `"time_applied"`
    TimeApplied,
    /// `"applied_at"`
    AppliedAt,
}

impl AppliedAtColumn {
    /// The column name.
    pub fn as_str(self) -> &'static str {
        match self {
            AppliedAtColumn::TimeApplied => "time_applied",
            AppliedAtColumn::AppliedAt => "applied_at",
        }
    }
}

/// A hook called with a migration name that may abort the run.
pub type MigrationNameHook = Box<dyn Fn(&str) -> Result<(), SharedError> + Send + Sync>;

/// A hook called before the commit that may abort the run.
pub type MigrationCommitHook = Box<dyn Fn() -> Result<(), SharedError> + Send + Sync>;

/// A hook called with a migration name.
pub type MigrationNameObserver = Box<dyn Fn(&str) + Send + Sync>;

/// A hook called when the backup was skipped.
pub type BackupSkippedObserver = Box<dyn Fn(&MigrationBackup) + Send + Sync>;

/// A probe of the fallback backup directories.
pub type BackupDirectoriesProbe = Box<dyn Fn() -> Vec<String> + Send + Sync>;

/// The options of a migration run. Hooks that may return a promise in TypeScript return a
/// `Result` here; an error aborts the run like a rejected promise.
#[derive(Default)]
pub struct MigrationOptions {
    /// The database name.
    pub database: String,
    /// Whether the caller already holds the transaction.
    pub transaction_open: Option<bool>,
    /// Called before each migration runs.
    pub on_before_apply: Option<MigrationNameHook>,
    /// Called after each migration ran.
    pub on_applied: Option<MigrationNameObserver>,
    /// Called before the commit.
    pub on_committing: Option<MigrationCommitHook>,
    /// Keeps the three-column bookkeeping of the released host task database; the default is
    /// the four-column CLI / project layout.
    pub journal_table: Option<MigrationJournalTable>,
    /// Writable volume directories in priority order; the first is usually `~/.zcode/backup`.
    pub backup_directories: Vec<String>,
    /// Probed after the preferred volumes fail; by default the platform's mounted volumes,
    /// tests inject controlled temporary directories.
    pub fallback_backup_directories: Option<BackupDirectoriesProbe>,
    /// Compatible with the column name of the existing CLI `schema_migration`; the app uses
    /// `applied_at`.
    pub applied_at_column: Option<AppliedAtColumn>,
    /// The clock (`Date.now`).
    pub now: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
    /// Called when the backup was skipped.
    pub on_backup_skipped: Option<BackupSkippedObserver>,
}

/// The result of a migration run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResult {
    /// The migrations applied now.
    pub applied: Vec<String>,
    /// Where the backup went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_path: Option<String>,
    /// Whether the backup was skipped.
    pub backup_skipped: bool,
}

/// A recorded migration whose SQL changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationChecksumError {
    /// The migration id.
    pub migration_id: String,
}

impl MigrationChecksumError {
    /// The class name.
    pub const NAME: &'static str = "MigrationChecksumError";

    /// An error for `migration_id`.
    pub fn new(migration_id: impl Into<String>) -> Self {
        MigrationChecksumError {
            migration_id: migration_id.into(),
        }
    }
}

impl fmt::Display for MigrationChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Migration checksum mismatch: {}", self.migration_id)
    }
}

impl std::error::Error for MigrationChecksumError {}

impl From<MigrationChecksumError> for SharedError {
    fn from(error: MigrationChecksumError) -> Self {
        SharedError::Error {
            name: MigrationChecksumError::NAME.to_owned(),
            message: error.to_string(),
        }
    }
}

/// The migration port.
pub trait SqliteMigrationsContract {
    /// Serial admission, checksum validation, table-level backup, one transaction for the
    /// migrations; on failure everything rolls back and the error is returned.
    fn migrate(
        &self,
        db: &dyn SqliteConnection,
        migrations: &[SqliteMigration],
        options: &MigrationOptions,
    ) -> Result<MigrationResult, SharedError>;
    /// Engineering recovery, called with business writers stopped: foreign keys off to prevent
    /// cascades, each table verified, rollback on failure.
    fn restore(&self, db: &dyn SqliteConnection, backup_path: &str) -> Result<(), SharedError>;
}

/// The one-off CLI command before the window opens; it never enters the session / message
/// protocol.
pub const STORAGE_MIGRATION_COMMAND: &str = "storage-migrate";

/// The report the storage migration command prints.
pub fn storage_migration_report_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("kind", literal("storage-migrated")),
        ("applied", array(string())),
        ("backupPath", string().optional()),
        ("backupSkipped", boolean()),
    ])
    .strict()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn report_schema_and_backup_metadata() {
        let report = json!({"version": 1, "kind": "storage-migrated", "applied": ["0020"],
            "backupSkipped": false});
        assert!(
            storage_migration_report_schema()
                .safe_parse(&report)
                .success
        );
        let mut extra = report;
        extra["x"] = json!(1);
        assert!(!storage_migration_report_schema().safe_parse(&extra).success);
        let metadata = json!({"version": 1, "database": "cli",
            "journalTable": "tasks_schema_migration", "migrations": ["0020"],
            "tables": [{"name": "session", "columns": ["id"], "rows": 1, "hash": "h"}],
            "skipped": "insufficient-space"});
        let typed: MigrationBackup = serde_json::from_value(metadata.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), metadata);
        assert_eq!(
            SharedError::from(MigrationChecksumError::new("0020")).to_string(),
            "Migration checksum mismatch: 0020"
        );
    }
}
