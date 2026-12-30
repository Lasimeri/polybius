//! Port of `packages/services/src/project-storage/contract.example.ts` (13 lines): how a caller
//! uses the port of the project storage. It is the piece of code to imitate.
//!
//! [`example_project_storage`] is the original's `exampleProjectStorage`.
//!
//! The file opens no base and writes nothing itself: the migration and its backup are the work of
//! the port that is handed in, on the connection that is handed in. As in the original, what the
//! migration answers is dropped, and its error is handed on.
//!
//! Proven by one test against a double of the port and one of the connection; no base is opened.

use zc_shared::errors::SharedError;
use zc_shared::sqlite_migrations::contract::SqliteConnection;

use super::contract::{ProjectMigrationContext, ProjectStorageContract};

/// Migrates the project tables of `db`, with one directory for the backup.
pub fn example_project_storage(
    port: &dyn ProjectStorageContract,
    db: &dyn SqliteConnection,
    backup_directory: &str,
) -> Result<(), SharedError> {
    let context = ProjectMigrationContext {
        backup_directories: vec![backup_directory.to_owned()],
        ..ProjectMigrationContext::default()
    };
    port.migrate(db, &context)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_shared::sqlite_migrations::contract::{MigrationResult, SqlRow, SqlValue};

    use super::super::contract::{ProjectRepositoryContract, ProjectTaskRef};
    use super::*;

    /// A connection that is known by its open transaction and is asked nothing else.
    struct MarkedConnection;

    impl SqliteConnection for MarkedConnection {
        fn exec(&self, _sql: &str) -> Result<(), SharedError> {
            panic!("the example runs no statement")
        }

        fn all(&self, _sql: &str, _params: &[SqlValue]) -> Result<Vec<SqlRow>, SharedError> {
            panic!("the example runs no statement")
        }

        fn run(&self, _sql: &str, _params: &[SqlValue]) -> Result<(), SharedError> {
            panic!("the example runs no statement")
        }

        fn is_transaction(&self) -> bool {
            true
        }

        fn open(
            &self,
            _path: &str,
            _read_only: bool,
        ) -> Result<Box<dyn SqliteConnection>, SharedError> {
            panic!("the example opens no base")
        }
    }

    /// What one call of `migrate` was given.
    #[derive(Debug, PartialEq)]
    struct Migration {
        marked_connection: bool,
        backup_directories: Vec<String>,
        nothing_else: bool,
    }

    struct RecordingPort {
        migrations: Mutex<Vec<Migration>>,
        error: Option<SharedError>,
    }

    impl ProjectStorageContract for RecordingPort {
        fn migrate(
            &self,
            db: &dyn SqliteConnection,
            context: &ProjectMigrationContext,
        ) -> Result<MigrationResult, SharedError> {
            self.migrations.lock().unwrap().push(Migration {
                marked_connection: db.is_transaction(),
                backup_directories: context.backup_directories.clone(),
                nothing_else: context.host_id.is_none()
                    && context.settings.is_none()
                    && context.now.is_none()
                    && context.warn.is_none(),
            });
            match &self.error {
                Some(error) => Err(error.clone()),
                None => Ok(MigrationResult {
                    applied: vec!["0001".to_owned()],
                    backup_path: None,
                    backup_skipped: false,
                }),
            }
        }

        fn repository<'db>(
            &self,
            _db: &'db dyn SqliteConnection,
            _host_id: Option<&str>,
        ) -> Box<dyn ProjectRepositoryContract + 'db> {
            panic!("the example asks for no repository")
        }

        fn admit_task_identity(
            &self,
            _db: &dyn SqliteConnection,
            _task: &ProjectTaskRef,
            _host_id: Option<&str>,
        ) -> Result<(), SharedError> {
            panic!("the example admits no task")
        }
    }

    #[test]
    fn the_example_migrates_once_with_its_one_backup_directory() {
        for error in [None, Some(SharedError::message("the migration failed"))] {
            let port = RecordingPort {
                migrations: Mutex::new(Vec::new()),
                error: error.clone(),
            };

            let answer = example_project_storage(&port, &MarkedConnection, "/invented/backups");

            assert_eq!(answer, error.map_or(Ok(()), Err));
            assert_eq!(
                *port.migrations.lock().unwrap(),
                [Migration {
                    marked_connection: true,
                    backup_directories: vec!["/invented/backups".to_owned()],
                    nothing_else: true,
                }]
            );
        }
    }
}
