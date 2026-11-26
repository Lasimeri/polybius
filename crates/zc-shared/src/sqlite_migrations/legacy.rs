//! Port of `packages/shared/src/sqlite-migrations/legacy.ts`: the single-migration primitive
//! the agent and the source server share, and the session database identity migration.

use std::fmt;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::contract::{SqlValue, SqliteConnection, row_value};
use crate::errors::SharedError;

/// A schema migration of the legacy journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteSchemaMigration {
    /// The migration id.
    pub id: String,
    /// The SQL.
    pub sql: String,
    /// The application version that introduced it.
    pub app_version: String,
}

/// A recorded migration whose SQL changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteSchemaMigrationChecksumError {
    /// The migration id.
    pub migration_id: String,
}

impl SqliteSchemaMigrationChecksumError {
    /// The class name.
    pub const NAME: &'static str = "SqliteSchemaMigrationChecksumError";
}

impl fmt::Display for SqliteSchemaMigrationChecksumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SQLite migration checksum mismatch for {}. Historical migrations are immutable; add a new migration instead.",
            self.migration_id
        )
    }
}

impl std::error::Error for SqliteSchemaMigrationChecksumError {}

impl From<SqliteSchemaMigrationChecksumError> for SharedError {
    fn from(error: SqliteSchemaMigrationChecksumError) -> Self {
        SharedError::Error {
            name: SqliteSchemaMigrationChecksumError::NAME.to_owned(),
            message: error.to_string(),
        }
    }
}

/// Creates the `schema_migration` journal when it is missing.
pub fn ensure_sqlite_schema_migration_table(db: &dyn SqliteConnection) -> Result<(), SharedError> {
    db.exec(
        "CREATE TABLE IF NOT EXISTS schema_migration (\n    id TEXT PRIMARY KEY,\n    checksum TEXT NOT NULL,\n    app_version TEXT,\n    time_applied INTEGER NOT NULL\n  )",
    )
}

fn wall_now() -> i64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms()
}

/// The caller holds the database transaction; the agent and the source server use the same
/// primitive, so the checksum of one id never drifts.
pub fn apply_sqlite_schema_migration(
    db: &dyn SqliteConnection,
    migration: &SqliteSchemaMigration,
    on_executed: Option<&dyn Fn()>,
) -> Result<(), SharedError> {
    if !db.is_transaction() {
        return Err(SharedError::message(
            "SQLite schema migration requires an active transaction",
        ));
    }
    if is_migration_applied(db, migration)? {
        return Ok(());
    }
    db.exec(&migration.sql)?;
    // Running the SQL and committing the journal are two facts; when the bookkeeping fails, the
    // startup side still has to report how many ran.
    if let Some(on_executed) = on_executed {
        on_executed();
    }
    db.run(
        "INSERT INTO schema_migration (id, checksum, app_version, time_applied) VALUES (?, ?, ?, ?)",
        &[
            SqlValue::from(migration.id.as_str()),
            SqlValue::Text(migration_checksum(migration)),
            SqlValue::from(migration.app_version.as_str()),
            SqlValue::Integer(wall_now()),
        ],
    )
}

fn migration_checksum(migration: &SqliteSchemaMigration) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        migration
            .sql
            .trim_matches(zc_json::number::is_js_whitespace)
            .as_bytes(),
    );
    zc_libs::codec::hex_encode(digest.as_ref())
}

fn is_migration_applied(
    db: &dyn SqliteConnection,
    migration: &SqliteSchemaMigration,
) -> Result<bool, SharedError> {
    let Some(applied) = db.get(
        "SELECT checksum FROM schema_migration WHERE id = ?",
        &[SqlValue::from(migration.id.as_str())],
    )?
    else {
        return Ok(false);
    };
    if row_value(&applied, "checksum").and_then(SqlValue::as_text)
        != Some(migration_checksum(migration).as_str())
    {
        return Err(SqliteSchemaMigrationChecksumError {
            migration_id: migration.id.clone(),
        }
        .into());
    }
    Ok(true)
}

/// Released SQL must stay frozen; identity values belong to the merge plan, and the schema
/// migration only takes over the structure and the journal. A branch merge once shared 0023
/// with the soft-delete migration; before release it became 0024 with SQL and checksum
/// unchanged.
pub static SESSION_DATABASE_IDENTITY_MIGRATION: LazyLock<SqliteSchemaMigration> = LazyLock::new(
    || {
        SqliteSchemaMigration {
        id: "0024_session_database_identity".to_owned(),
        app_version: "0.16.9".to_owned(),
        sql: "\n    CREATE TABLE IF NOT EXISTS zcode_database_identity (\n      scope TEXT PRIMARY KEY,\n      identity TEXT NOT NULL\n    );\n    SELECT scope, identity FROM zcode_database_identity WHERE 0;\n  "
            .to_owned(),
    }
    },
);

/// The source server may start before the agent; it only takes over the separate attached
/// table and never runs the agent's historical business conversions.
pub fn run_session_database_identity_migration(
    db: &dyn SqliteConnection,
) -> Result<(), SharedError> {
    // Fix: resolving an existing alias also goes through here, and taking the write lock again
    // would block behind agent writes. Registered entries are only checked read-only; an
    // unregistered one is checked again and recorded atomically by the primitive inside the
    // transaction below.
    if db
        .get(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migration'",
            &[],
        )?
        .is_some()
        && is_migration_applied(db, &SESSION_DATABASE_IDENTITY_MIGRATION)?
    {
        return Ok(());
    }
    db.exec("BEGIN IMMEDIATE")?;
    let outcome = ensure_sqlite_schema_migration_table(db)
        .and_then(|()| {
            apply_sqlite_schema_migration(db, &SESSION_DATABASE_IDENTITY_MIGRATION, None)
        })
        .and_then(|()| db.exec("COMMIT"));
    if let Err(error) = outcome {
        if db.is_transaction() {
            db.exec("ROLLBACK")?;
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Printed by `./x js lanes/q1/pin_sqlite.ts`: the frozen SQL keeps its checksum.
    #[test]
    fn identity_migration_checksum_is_frozen() {
        assert_eq!(
            migration_checksum(&SESSION_DATABASE_IDENTITY_MIGRATION),
            "3eb41922313d66d492544ac05e0b314d55cdccbfc49f118768c0b4b0121e18b3"
        );
        assert_eq!(
            SharedError::from(SqliteSchemaMigrationChecksumError {
                migration_id: "x".to_owned()
            })
            .to_string(),
            "SQLite migration checksum mismatch for x. Historical migrations are immutable; add a new migration instead."
        );
    }
}
