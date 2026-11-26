//! Port of `packages/shared/src/sqlite-migrations/index.ts`: the public surface of the SQLite
//! migrations.
//!
//! `export const sqliteMigrations = { migrate, restore }` is the unit struct
//! [`SqliteMigrations`] implementing the contract, held in [`SQLITE_MIGRATIONS`].

pub use super::contract::{
    MigrationBackup, MigrationChecksumError, MigrationOptions, MigrationResult,
    STORAGE_MIGRATION_COMMAND, SqliteMigration, SqliteMigrationsContract,
    storage_migration_report_schema,
};
pub use super::legacy::{
    SESSION_DATABASE_IDENTITY_MIGRATION, SqliteSchemaMigration, SqliteSchemaMigrationChecksumError,
    apply_sqlite_schema_migration, ensure_sqlite_schema_migration_table,
    run_session_database_identity_migration,
};

use super::contract::SqliteConnection;
use crate::errors::SharedError;

/// The migration port backed by [`super::runner::migrate`] and [`super::restore::restore`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SqliteMigrations;

impl SqliteMigrationsContract for SqliteMigrations {
    fn migrate(
        &self,
        db: &dyn SqliteConnection,
        migrations: &[SqliteMigration],
        options: &MigrationOptions,
    ) -> Result<MigrationResult, SharedError> {
        super::runner::migrate(db, migrations, options)
    }

    fn restore(&self, db: &dyn SqliteConnection, backup_path: &str) -> Result<(), SharedError> {
        super::restore::restore(db, backup_path)
    }
}

/// `sqliteMigrations`.
pub const SQLITE_MIGRATIONS: SqliteMigrations = SqliteMigrations;
