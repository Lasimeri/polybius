//! Port of `packages/services/src/startup-storage/contract.example.ts` (8 lines): how a host has
//! the agent's database migrated and asks whether the backup was skipped.
//!
//! [`example_startup_storage`] is the original's `exampleStartupStorage`.
//!
//! The file starts no program itself: that is the work of the port that is handed in. The caller's
//! token goes to the port, whose method takes one; the original has no signal there.
//!
//! Proven by one test against a double of the port; no program is started.

use zc_rt::CancelToken;

use super::contract::{AgentStorageMigrationInput, StartupStorageContract, StorageMigrationError};

/// Migrates the agent's database and answers whether its backup was skipped.
pub fn example_startup_storage(
    port: &dyn StartupStorageContract,
    input: &AgentStorageMigrationInput,
    cancel: &CancelToken,
) -> Result<bool, StorageMigrationError> {
    let migration = port.migrate_agent(input, cancel)?;
    Ok(migration.backup_skipped)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_rt::CancelReason;
    use zc_shared::sqlite_migrations::contract::MigrationResult;

    use super::super::contract::{AgentCommand, StorageMigrationFailure};
    use super::*;

    /// What one call of `migrate_agent` was given: whether it was the caller's input and whether
    /// its token had fired. The input itself is never shown.
    #[derive(Debug, PartialEq)]
    struct Migration {
        callers_input: bool,
        fired: bool,
    }

    struct RecordingPort {
        expected: AgentStorageMigrationInput,
        answer: Result<MigrationResult, StorageMigrationError>,
        migrations: Mutex<Vec<Migration>>,
    }

    impl StartupStorageContract for RecordingPort {
        fn migrate_agent(
            &self,
            input: &AgentStorageMigrationInput,
            cancel: &CancelToken,
        ) -> Result<MigrationResult, StorageMigrationError> {
            self.migrations.lock().unwrap().push(Migration {
                callers_input: *input == self.expected,
                fired: cancel.check().is_err(),
            });
            self.answer.clone()
        }
    }

    fn migrated(backup_skipped: bool) -> Result<MigrationResult, StorageMigrationError> {
        Ok(MigrationResult {
            applied: Vec::new(),
            backup_path: None,
            backup_skipped,
        })
    }

    #[test]
    fn the_example_answers_whether_the_backup_was_skipped() {
        let input = AgentStorageMigrationInput {
            command: AgentCommand {
                command: "invented-agent".to_owned(),
                args: None,
                cwd: None,
                env: None,
            },
            env: None,
        };
        let failed = StorageMigrationError::new(
            StorageMigrationFailure::Ended {
                code: Some(3),
                signal: None,
            },
            String::new(),
        );
        let cases = [
            ("skipped", migrated(true), Ok(true), false),
            ("not skipped", migrated(false), Ok(false), true),
            ("failed", Err(failed.clone()), Err(failed), false),
        ];
        for (case, answer, expected, fired) in cases {
            let port = RecordingPort {
                expected: input.clone(),
                answer,
                migrations: Mutex::new(Vec::new()),
            };
            let cancel = CancelToken::new();
            if fired {
                cancel.cancel(CancelReason::Shutdown);
            }

            let answered = example_startup_storage(&port, &input, &cancel);

            assert_eq!(answered, expected, "{case}");
            assert_eq!(
                *port.migrations.lock().unwrap(),
                [Migration {
                    callers_input: true,
                    fired,
                }],
                "{case}"
            );
        }
    }
}
