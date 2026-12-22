//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/migration-runner.ts`: the
//! startup migration of the session database (WAL, lock wait with backoff, progress reports,
//! checksum ledger, error classification).
//!
//! Differences from the TypeScript:
//! - `async` functions block; the backoff waits on the [`Clock`] of the options (the system
//!   clock by default); `Date.now()` is `Clock::wall_ms`.
//! - `onProgress` returns `Result` instead of a promise; as in the TypeScript, a failing
//!   progress callback aborts the migration and its own error is returned unchanged.
//! - The shared runner reports failures as `SharedError`; [`SqliteDb::recover_error`] restores
//!   the SQLite error (and its `errcode`) behind one, and the two checksum error classes are
//!   recognised by their class names, their migration id read back from the message.
//! - `process.emitWarning` for a skipped backup writes the same line Node prints to stderr.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::database_startup::{
    DatabaseMigrationFacts, DatabaseMigrationKind, DatabaseStartupErrorCode,
    classify_database_startup_error, database_migration_id_schema, database_startup_error_details,
};
use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::{
    AppliedAtColumn, MigrationChecksumError, MigrationOptions, MigrationResult,
    SqliteMigrationsContract,
};
use zc_shared::sqlite_migrations::index::SQLITE_MIGRATIONS as SHARED_SQLITE_MIGRATIONS;
use zc_shared::sqlite_migrations::legacy::{
    SqliteSchemaMigrationChecksumError, ensure_sqlite_schema_migration_table,
};

use super::errors::{
    SqliteSessionMigrationError, SqliteSessionMigrationErrorOptions, StorageError,
};
use super::migrations::SQLITE_MIGRATIONS;
use super::rows::{SqliteDb, sql_params};

/// `{ id, checksum }` of a ledger row; only the checksum is read.
struct SchemaMigrationRow {
    checksum: String,
}

/// The default bound of the startup lock wait.
pub const DEFAULT_SQLITE_STARTUP_LOCK_TIMEOUT_MS: i64 = 5_000;

const SQLITE_BUSY: i32 = 5;
const WAL_RETRY_INITIAL_DELAY_MS: i64 = 10;
const WAL_RETRY_MAX_DELAY_MS: i64 = 200;

/// The phase a progress report describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SqliteMigrationPhase {
    Checking,
    WaitingForLock,
    Migrating,
    Committing,
    Ready,
    Failed,
}

/// One progress report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteMigrationProgress {
    pub phase: SqliteMigrationPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<DatabaseMigrationFacts>,
    pub elapsed_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_code: Option<String>,
}

/// The progress callback.
pub type SqliteMigrationProgressHook =
    Arc<dyn Fn(&SqliteMigrationProgress) -> Result<(), StorageError> + Send + Sync>;

/// The options of [`run_sqlite_session_migrations_async`].
#[derive(Clone, Default)]
pub struct AsyncSqliteMigrationOptions {
    pub lock_wait_timeout_ms: Option<i64>,
    pub on_progress: Option<SqliteMigrationProgressHook>,
    /// The clock of the lock wait (the system clock when absent).
    pub clock: Option<Arc<dyn Clock>>,
}

impl std::fmt::Debug for AsyncSqliteMigrationOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsyncSqliteMigrationOptions")
            .field("lock_wait_timeout_ms", &self.lock_wait_timeout_ms)
            .field("on_progress", &self.on_progress.is_some())
            .finish_non_exhaustive()
    }
}

/// The default bound of the migration lock wait: one hour.
pub const DEFAULT_SQLITE_MIGRATION_WAIT_MS: i64 = 60 * 60_000;
const ASYNC_NATIVE_BUSY_TIMEOUT_MS: i64 = 25;

/// Runs the migrations with a lock wait bound.
pub fn run_sqlite_session_migrations(
    db: &SqliteDb,
    db_path: &str,
    lock_timeout_ms: Option<i64>,
) -> Result<MigrationResult, StorageError> {
    run_sqlite_session_migrations_async(
        db,
        db_path,
        &AsyncSqliteMigrationOptions {
            lock_wait_timeout_ms: Some(
                lock_timeout_ms.unwrap_or(DEFAULT_SQLITE_STARTUP_LOCK_TIMEOUT_MS),
            ),
            ..AsyncSqliteMigrationOptions::default()
        },
    )
}

/// The state the progress reports and the migration hooks share.
struct RunState {
    migration: Option<DatabaseMigrationFacts>,
    migration_id: Option<String>,
    progress_error: Option<StorageError>,
}

/// Reports progress; a failure is remembered (to be returned unchanged) and returned.
struct Progress {
    hook: Option<SqliteMigrationProgressHook>,
    clock: Arc<dyn Clock>,
    started_at: i64,
    state: Arc<Mutex<RunState>>,
}

impl Progress {
    fn report(
        &self,
        phase: SqliteMigrationPhase,
        extra: impl FnOnce(&mut SqliteMigrationProgress),
    ) -> Result<(), StorageError> {
        let Some(hook) = &self.hook else {
            return Ok(());
        };
        let migration = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .migration
            .clone();
        let mut progress = SqliteMigrationProgress {
            phase,
            migration,
            elapsed_ms: self.clock.wall_ms() - self.started_at,
            migration_id: None,
            completed: None,
            total: None,
            error_code: None,
            sqlite_code: None,
            system_code: None,
        };
        extra(&mut progress);
        hook(&progress).inspect_err(|error| {
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .progress_error = Some(error.clone());
        })
    }
}

/// Runs the session database migrations: WAL journal mode, the migration kind, then every
/// pending migration in one `begin immediate` transaction, waiting for the write lock with
/// exponential backoff up to the deadline.
pub fn run_sqlite_session_migrations_async(
    db: &SqliteDb,
    db_path: &str,
    options: &AsyncSqliteMigrationOptions,
) -> Result<MigrationResult, StorageError> {
    let clock: Arc<dyn Clock> = options
        .clock
        .clone()
        .unwrap_or_else(|| Arc::new(SystemClock::new()));
    let started_at = clock.wall_ms();
    let deadline = started_at
        + options
            .lock_wait_timeout_ms
            .unwrap_or(DEFAULT_SQLITE_MIGRATION_WAIT_MS);
    let state = Arc::new(Mutex::new(RunState {
        migration: None,
        migration_id: None,
        progress_error: None,
    }));
    let progress = Progress {
        hook: options.on_progress.clone(),
        clock: clock.clone(),
        started_at,
        state: state.clone(),
    };
    db.exec(&format!(
        "pragma busy_timeout = {ASYNC_NATIVE_BUSY_TIMEOUT_MS}"
    ))?;
    let outcome = migrate_body(db, db_path, &progress, clock.as_ref(), deadline);
    let result = match outcome {
        Ok(result) => Ok(result),
        Err(error) => {
            if db.is_transaction() {
                // The first error is kept.
                let _ = db.exec("rollback");
            }
            let (migration_id, progress_error) = {
                let state = state.lock().unwrap_or_else(|p| p.into_inner());
                (state.migration_id.clone(), state.progress_error.clone())
            };
            let normalized = match checksum_error_migration_id(&error, MigrationChecksumError::NAME)
            {
                Some(id) => SqliteSessionMigrationError::new(
                    error.message(),
                    SqliteSessionMigrationErrorOptions {
                        cause: Some(error.to_error_value()),
                        db_path: db_path.to_string(),
                        kind: DatabaseStartupErrorCode::ChecksumMismatch,
                        migration_id: Some(id),
                    },
                ),
                None => normalize_migration_error(&error, db_path, migration_id.as_deref()),
            };
            let details = database_startup_error_details(&normalized.to_error_value());
            // A failing notification does not replace the database error.
            let _ = progress.report(SqliteMigrationPhase::Failed, |p| {
                p.error_code = Some(normalized.kind.as_str().to_string());
                p.sqlite_code = details.sqlite_code;
                p.system_code = details.system_code.clone();
                p.migration_id = normalized.migration_id.clone();
            });
            // The notification port's error keeps its original object; neither the database
            // error nor the close may mask it.
            match progress_error {
                Some(progress_error) if progress_error == error => Err(error),
                _ => Err(StorageError::from(normalized)),
            }
        }
    };
    db.exec(&format!(
        "pragma busy_timeout = {DEFAULT_SQLITE_STARTUP_LOCK_TIMEOUT_MS}"
    ))?;
    result
}

fn migrate_body(
    db: &SqliteDb,
    db_path: &str,
    progress: &Progress,
    clock: &dyn Clock,
    deadline: i64,
) -> Result<MigrationResult, StorageError> {
    let acquire = |operation: &mut dyn FnMut() -> Result<(), StorageError>| {
        let mut waiting = false;
        let mut delay = WAL_RETRY_INITIAL_DELAY_MS;
        loop {
            match operation() {
                Ok(()) => return Ok(()),
                Err(error) => {
                    if !is_sqlite_busy_error(&error) {
                        return Err(error);
                    }
                    let remaining = deadline - clock.wall_ms();
                    if remaining <= 0 {
                        return Err(StorageError::from(lock_timeout_error(
                            &error, db_path, None,
                        )));
                    }
                    if !waiting {
                        waiting = true;
                        progress.report(SqliteMigrationPhase::WaitingForLock, |_| {})?;
                    }
                    let wait = u64::try_from(delay.min(remaining)).unwrap_or(0);
                    clock
                        .sleep(Duration::from_millis(wait), &CancelToken::new())
                        .map_err(|error| StorageError::error(error.to_string()))?;
                    delay = WAL_RETRY_MAX_DELAY_MS.min(delay * 2);
                }
            }
        }
    };

    progress.report(SqliteMigrationPhase::Checking, |_| {})?;
    db.exec("pragma foreign_keys = on")?;
    acquire(&mut || {
        let current = read_journal_mode(db, false)?;
        if current == "wal" || is_memory_journal_mode(db_path, &current) {
            return Ok(());
        }
        let mode = read_journal_mode(db, true)?;
        if mode != "wal" && !is_memory_journal_mode(db_path, &mode) {
            return Err(StorageError::from(SqliteSessionMigrationError::new(
                format!("SQLite refused WAL journal mode for {db_path}; received {mode}"),
                SqliteSessionMigrationErrorOptions {
                    cause: None,
                    db_path: db_path.to_string(),
                    kind: DatabaseStartupErrorCode::SqlFailed,
                    migration_id: None,
                },
            )));
        }
        Ok(())
    })?;
    acquire(&mut || {
        let kind = inspect_migration_kind(db, db_path)?;
        progress
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .migration = Some(DatabaseMigrationFacts {
            kind,
            executed_count: 0,
            committed_count: 0,
            last_applied_migration_id: Maybe::Absent,
        });
        Ok(())
    })?;
    progress.report(SqliteMigrationPhase::Checking, |_| {})?;
    acquire(&mut || db.exec("begin immediate").map_err(StorageError::from))?;
    ensure_sqlite_schema_migration_table(db).map_err(|error| db.recover_error(error))?;
    let baseline = db.get(
        "SELECT id FROM schema_migration ORDER BY id DESC LIMIT 1",
        &[],
    )?;
    let last_applied = match baseline {
        None => Maybe::Null,
        Some(row) => {
            let parsed = database_migration_id_schema().safe_parse(&row.json("id"));
            match parsed
                .data
                .and_then(|value| value.as_str().map(str::to_string))
            {
                Some(id) if parsed.success => Maybe::Value(id),
                _ => Maybe::Absent,
            }
        }
    };
    if let Some(migration) = progress
        .state
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .migration
        .as_mut()
    {
        migration.last_applied_migration_id = last_applied;
    }
    let directory = parent_dir(db_path);
    let data_root = if base_name(&directory) == "db" && base_name(&parent_dir(&directory)) == "cli"
    {
        parent_dir(&parent_dir(&directory))
    } else {
        directory
    };
    let total = SQLITE_MIGRATIONS.len() as u64;
    let before_state = progress.state.clone();
    let before_progress = Progress {
        hook: progress.hook.clone(),
        clock: progress.clock.clone(),
        started_at: progress.started_at,
        state: progress.state.clone(),
    };
    let applied_state = progress.state.clone();
    let committing_progress = Progress {
        hook: progress.hook.clone(),
        clock: progress.clock.clone(),
        started_at: progress.started_at,
        state: progress.state.clone(),
    };
    let skipped_path = db_path.to_string();
    let migrate_options = MigrationOptions {
        database: "cli".to_string(),
        transaction_open: Some(true),
        applied_at_column: Some(AppliedAtColumn::TimeApplied),
        backup_directories: vec![
            Path::new(&data_root)
                .join("backup")
                .to_string_lossy()
                .into_owned(),
        ],
        on_before_apply: Some(Box::new(move |id: &str| {
            let completed = {
                let mut state = before_state.lock().unwrap_or_else(|p| p.into_inner());
                state.migration_id = Some(id.to_string());
                let migration = state.migration.as_mut();
                match migration {
                    Some(migration) => {
                        if migration.kind == DatabaseMigrationKind::None {
                            migration.kind = DatabaseMigrationKind::Upgrade;
                        }
                        migration.executed_count
                    }
                    None => 0,
                }
            };
            before_progress
                .report(SqliteMigrationPhase::Migrating, |p| {
                    p.migration_id = Some(id.to_string());
                    p.completed = Some(completed);
                    p.total = Some(total);
                })
                .map_err(SharedError::from)
        })),
        on_applied: Some(Box::new(move |_id: &str| {
            if let Some(migration) = applied_state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .migration
                .as_mut()
            {
                migration.executed_count += 1;
            }
        })),
        on_committing: Some(Box::new(move || {
            committing_progress
                .report(SqliteMigrationPhase::Committing, |_| {})
                .map_err(SharedError::from)
        })),
        on_backup_skipped: Some(Box::new(move |_backup| {
            eprintln!(
                "({}) [ZCODE_MIGRATION_BACKUP_SKIPPED] Warning: SQLite migration backup skipped: {skipped_path}",
                std::process::id()
            );
        })),
        ..MigrationOptions::default()
    };
    let result = SHARED_SQLITE_MIGRATIONS
        .migrate(db, &SQLITE_MIGRATIONS, &migrate_options)
        .map_err(|error| {
            // A failing progress callback inside the runner comes back as its SharedError
            // form; the original error object is the one remembered.
            let progress_error = progress
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .progress_error
                .clone();
            match progress_error {
                Some(progress_error) => progress_error,
                None => db.recover_error(error),
            }
        })?;
    if let Some(migration) = progress
        .state
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .migration
        .as_mut()
    {
        migration.committed_count = migration.executed_count;
    }
    progress.report(SqliteMigrationPhase::Ready, |_| {})?;
    Ok(result)
}

/// `dirname` of Node (`"."` for a bare file name).
fn parent_dir(path: &str) -> String {
    match Path::new(path).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_string_lossy().into_owned(),
        Some(_) => ".".to_string(),
        None => path.to_string(),
    }
}

/// `basename` of Node.
fn base_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_sqlite_busy_error(error: &StorageError) -> bool {
    error
        .as_sqlite()
        .is_some_and(|sqlite| sqlite.primary_code() == SQLITE_BUSY)
}

fn is_memory_journal_mode(db_path: &str, journal_mode: &str) -> bool {
    db_path == ":memory:" && journal_mode == "memory"
}

fn read_journal_mode(db: &SqliteDb, enable_wal: bool) -> Result<String, StorageError> {
    let row = db.get(
        if enable_wal {
            "pragma journal_mode = wal"
        } else {
            "pragma journal_mode"
        },
        &[],
    )?;
    Ok(match row.as_ref().map(|row| row.json("journal_mode")) {
        Some(Value::String(mode)) => mode.to_lowercase(),
        _ => "unknown".to_string(),
    })
}

/// The migration id of a checksum error of class `class_name` (read back from its message).
fn checksum_error_migration_id(error: &StorageError, class_name: &str) -> Option<String> {
    let StorageError::Error { name, message } = error else {
        return None;
    };
    if name != class_name {
        return None;
    }
    if class_name == MigrationChecksumError::NAME {
        return message
            .strip_prefix("Migration checksum mismatch: ")
            .map(str::to_string);
    }
    message
        .strip_prefix("SQLite migration checksum mismatch for ")
        .and_then(|rest| {
            rest.strip_suffix(". Historical migrations are immutable; add a new migration instead.")
        })
        .map(str::to_string)
}

fn normalize_migration_error(
    error: &StorageError,
    db_path: &str,
    migration_id: Option<&str>,
) -> SqliteSessionMigrationError {
    if let StorageError::Migration(error) = error {
        return (**error).clone();
    }
    if let Some(id) = checksum_error_migration_id(error, SqliteSchemaMigrationChecksumError::NAME) {
        return SqliteSessionMigrationError::new(
            error.message(),
            SqliteSessionMigrationErrorOptions {
                cause: None,
                db_path: db_path.to_string(),
                kind: DatabaseStartupErrorCode::ChecksumMismatch,
                migration_id: Some(id),
            },
        );
    }
    if is_sqlite_busy_error(error) {
        return lock_timeout_error(error, db_path, migration_id);
    }
    let cause = error.to_error_value();
    SqliteSessionMigrationError::new(
        match migration_id {
            Some(id) => format!("SQLite migration {id} failed for {db_path}"),
            None => format!("SQLite migration initialization failed for {db_path}"),
        },
        SqliteSessionMigrationErrorOptions {
            kind: classify_database_startup_error(&cause),
            cause: Some(cause),
            db_path: db_path.to_string(),
            migration_id: migration_id.map(str::to_string),
        },
    )
}

fn lock_timeout_error(
    cause: &StorageError,
    db_path: &str,
    migration_id: Option<&str>,
) -> SqliteSessionMigrationError {
    SqliteSessionMigrationError::new(
        format!("Timed out waiting for SQLite migration lock at {db_path}"),
        SqliteSessionMigrationErrorOptions {
            cause: Some(cause.to_error_value()),
            db_path: db_path.to_string(),
            kind: DatabaseStartupErrorCode::LockTimeout,
            migration_id: migration_id.map(str::to_string),
        },
    )
}

fn read_applied_migration(
    db: &SqliteDb,
    id: &str,
) -> Result<Option<SchemaMigrationRow>, StorageError> {
    let row = db.get(
        "select id, checksum from schema_migration where id = ?",
        &sql_params![id],
    )?;
    row.map(|row| {
        Ok(SchemaMigrationRow {
            checksum: row.text("checksum")?,
        })
    })
    .transpose()
}

fn migration_checksum(sql: &str) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        sql.trim_matches(zc_json::number::is_js_whitespace)
            .as_bytes(),
    );
    zc_libs::codec::hex_encode(digest.as_ref())
}

fn ensure_migration_checksum(
    id: &str,
    applied: &str,
    current: &str,
    db_path: &str,
) -> Result<(), StorageError> {
    if applied == current {
        return Ok(());
    }
    Err(StorageError::from(SqliteSessionMigrationError::new(
        format!(
            "SQLite migration checksum mismatch for {id}. Historical migrations are immutable; add a new migration instead."
        ),
        SqliteSessionMigrationErrorOptions {
            cause: None,
            db_path: db_path.to_string(),
            kind: DatabaseStartupErrorCode::ChecksumMismatch,
            migration_id: Some(id.to_string()),
        },
    )))
}

/// Reads only the small migration ledger, never the message tables; a database with tables but
/// no ledger is an upgrade.
fn inspect_migration_kind(
    db: &SqliteDb,
    db_path: &str,
) -> Result<DatabaseMigrationKind, StorageError> {
    let has_ledger = db
        .get(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migration'",
            &[],
        )?
        .is_some();
    let mut pending = false;
    for migration in SQLITE_MIGRATIONS.iter() {
        let row = if has_ledger {
            read_applied_migration(db, &migration.id)?
        } else {
            None
        };
        match row {
            Some(row) => ensure_migration_checksum(
                &migration.id,
                &row.checksum,
                &migration_checksum(&migration.sql),
                db_path,
            )?,
            None => pending = true,
        }
    }
    if !pending {
        return Ok(DatabaseMigrationKind::None);
    }
    let has_data_tables = db
        .get(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name NOT IN ('schema_migration', 'sqlite_sequence') LIMIT 1",
            &[],
        )?
        .is_some();
    Ok(if has_data_tables {
        DatabaseMigrationKind::Upgrade
    } else {
        DatabaseMigrationKind::Initialize
    })
}

#[cfg(test)]
mod tests {
    use super::super::errors::SqliteError;
    use super::*;

    fn busy_error() -> StorageError {
        StorageError::Sqlite(SqliteError {
            message: "database is locked".into(),
            errcode: 5,
            errstr: "database is locked".into(),
        })
    }

    #[test]
    fn busy_errors_are_recognised_by_the_primary_code() {
        assert!(is_sqlite_busy_error(&busy_error()));
        let busy_snapshot = StorageError::Sqlite(SqliteError {
            message: "database is locked".into(),
            errcode: 517,
            errstr: "database is locked".into(),
        });
        assert!(is_sqlite_busy_error(&busy_snapshot));
        assert!(!is_sqlite_busy_error(&StorageError::error(
            "database is locked"
        )));
    }

    #[test]
    fn errors_normalise_like_the_typescript() {
        let timeout =
            normalize_migration_error(&busy_error(), "/d/db.sqlite", Some("0019_dwf_journal"));
        assert_eq!(timeout.kind, DatabaseStartupErrorCode::LockTimeout);
        assert_eq!(
            timeout.message,
            "Timed out waiting for SQLite migration lock at /d/db.sqlite"
        );
        assert_eq!(timeout.migration_id.as_deref(), Some("0019_dwf_journal"));
        let full = StorageError::Sqlite(SqliteError {
            message: "database or disk is full".into(),
            errcode: 13,
            errstr: "database or disk is full".into(),
        });
        let normalized = normalize_migration_error(&full, "/d/db.sqlite", None);
        assert_eq!(normalized.kind, DatabaseStartupErrorCode::StorageFull);
        assert_eq!(
            normalized.message,
            "SQLite migration initialization failed for /d/db.sqlite"
        );
        let checksum = StorageError::from(SharedError::from(SqliteSchemaMigrationChecksumError {
            migration_id: "0024_session_database_identity".into(),
        }));
        let normalized = normalize_migration_error(&checksum, "/d/db.sqlite", None);
        assert_eq!(normalized.kind, DatabaseStartupErrorCode::ChecksumMismatch);
        assert_eq!(
            normalized.migration_id.as_deref(),
            Some("0024_session_database_identity")
        );
        let runner = StorageError::from(SharedError::from(MigrationChecksumError::new("0001_x")));
        assert_eq!(
            checksum_error_migration_id(&runner, MigrationChecksumError::NAME).as_deref(),
            Some("0001_x")
        );
    }

    #[test]
    fn data_root_follows_the_cli_db_layout() {
        assert_eq!(
            parent_dir("/h/.polybius/cli/db/db.sqlite"),
            "/h/.polybius/cli/db"
        );
        assert_eq!(base_name("/h/.polybius/cli/db"), "db");
        assert_eq!(parent_dir("db.sqlite"), ".");
        assert_eq!(parent_dir(":memory:"), ".");
    }
}
