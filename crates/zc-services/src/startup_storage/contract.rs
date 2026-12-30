//! Port of `packages/services/src/startup-storage/contract.ts` (16 lines): how a host has the
//! agent's database migrated before anything of its work starts.
//!
//! The input's types are proven by index.rs of this directory, the one file that uses them.
//!
//! NO DEBUG: [`AgentCommand`] and [`AgentStorageMigrationInput`] hold free arguments and an
//! environment. [`StorageMigrationError`] has one by hand.
//!
//! Differences:
//! - The call blocks and takes a cancel token, where the original answers a promise and has no
//!   signal of its caller. Its firing is [`StorageMigrationFailure::Cancelled`], never a failed
//!   migration.
//! - A variable that the original's environment holds as absent is not in the map.
//! - RECORDED DEVIATION: the error is a type of its own. The original hands on the error of
//!   `execFile`, whose text holds the whole command line and what the child wrote. Here both texts
//!   of the error name the step and the code alone; WHAT THE CHILD WROTE TO ITS ERROR STREAM IS
//!   REACHED BY [`StorageMigrationError::kept_error_stream`] AND BY NOTHING ELSE. It is there for
//!   the screen that tells the user of a failed migration, IT CAN HOLD A PATH OF THE USER, and it
//!   goes into no log line.

use std::collections::BTreeMap;
use std::fmt;
use std::io;

use zc_rt::{CancelReason, CancelToken};
use zc_shared::sqlite_migrations::contract::MigrationResult;

/// The agent's program, as the resolver of its executable found it.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentCommand {
    /// The program.
    pub command: String,
    /// The arguments that stand before the protocol's own command, kept as they are.
    pub args: Option<Vec<String>>,
    /// Where it runs.
    pub cwd: Option<String>,
    /// The variables it adds.
    pub env: Option<BTreeMap<String, String>>,
}

/// What a migration of the agent's database needs.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentStorageMigrationInput {
    /// The agent's program.
    pub command: AgentCommand,
    /// The environment it is started in.
    pub env: Option<BTreeMap<String, String>>,
}

/// The step at which a migration failed. It holds no text of the child, no argument and no path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageMigrationFailure {
    /// The command names no subcommand of the agent; nothing was started.
    UnresolvedCommand,
    /// The program could not be run, with the kind of the system's error where there is one.
    NotStarted(Option<io::ErrorKind>),
    /// The program ended with another code than 0, or by a signal.
    Ended {
        /// The exit code, when it ended by itself.
        code: Option<i32>,
        /// The signal that ended it.
        signal: Option<i32>,
    },
    /// The program ended well and wrote more than the limit to one of its two streams. THE
    /// MIGRATION MAY HAVE GONE THROUGH.
    TooMuchOutput,
    /// The program ended well and its output is no report of a migration.
    InvalidReport,
    /// The caller's token fired and no good report came.
    Cancelled(CancelReason),
}

impl fmt::Display for StorageMigrationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnresolvedCommand => {
                f.write_str("Storage migration requires a resolved Agent command")
            }
            Self::NotStarted(Some(kind)) => {
                write!(f, "The storage migration could not be started: {kind}")
            }
            Self::NotStarted(None) => f.write_str("The storage migration could not be started"),
            Self::Ended { code, signal } => match (code, signal) {
                (Some(code), _) => write!(f, "The storage migration ended with exit code {code}"),
                (None, Some(signal)) => {
                    write!(f, "The storage migration was ended by signal {signal}")
                }
                (None, None) => f.write_str("The storage migration ended without an exit code"),
            },
            Self::TooMuchOutput => f.write_str(
                "The storage migration wrote too much output; it may have gone through all the same",
            ),
            Self::InvalidReport => f.write_str("Invalid storage migration completion report"),
            Self::Cancelled(reason) => write!(f, "The storage migration was stopped: {reason}"),
        }
    }
}

/// Why a migration of the agent's database gave no result.
#[derive(Clone, PartialEq, Eq)]
pub struct StorageMigrationError {
    failure: StorageMigrationFailure,
    error_stream: String,
}

/// The step and the code alone: the child's words are in no debug text.
impl fmt::Debug for StorageMigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let StorageMigrationError {
            failure,
            error_stream: _,
        } = self;
        f.debug_tuple("StorageMigrationError")
            .field(failure)
            .finish()
    }
}

impl StorageMigrationError {
    /// An error with what was kept of the child's error stream; empty where no child ran.
    pub fn new(failure: StorageMigrationFailure, kept_error_stream: String) -> Self {
        StorageMigrationError {
            failure,
            error_stream: kept_error_stream,
        }
    }

    /// The step at which the migration failed.
    pub fn failure(&self) -> &StorageMigrationFailure {
        &self.failure
    }

    /// The end of what the child wrote to its error stream, for the screen that tells the user.
    /// It can hold a path of the user and goes into no log line.
    pub fn kept_error_stream(&self) -> &str {
        &self.error_stream
    }
}

impl fmt::Display for StorageMigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.failure.fmt(f)
    }
}

impl std::error::Error for StorageMigrationError {}

/// Has the agent's database migrated.
pub trait StartupStorageContract: Send + Sync {
    /// Waits until the agent's own program has migrated the database and closed it. An exit code
    /// that is not 0 and an answer of another shape are errors; no runtime of the agent is started.
    fn migrate_agent(
        &self,
        input: &AgentStorageMigrationInput,
        cancel: &CancelToken,
    ) -> Result<MigrationResult, StorageMigrationError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both texts of an error name the step and the code; the child's words are in neither. A
    /// failure names the case, never the text.
    #[test]
    fn no_text_of_an_error_holds_what_the_child_wrote() {
        let ended = |code, signal| StorageMigrationFailure::Ended { code, signal };
        let cases = [
            (ended(Some(3), None), "ended with exit code 3"),
            (ended(None, Some(9)), "was ended by signal 9"),
            (ended(None, None), "ended without an exit code"),
            (
                StorageMigrationFailure::TooMuchOutput,
                "may have gone through",
            ),
            (
                StorageMigrationFailure::InvalidReport,
                "Invalid storage migration completion report",
            ),
            (
                StorageMigrationFailure::Cancelled(CancelReason::User),
                "stopped: cancelled by the user",
            ),
        ];
        let mut failures = Vec::new();
        for (failure, words) in cases {
            let error = StorageMigrationError::new(failure, "MARKED".to_owned());
            if !error.to_string().contains(words) {
                failures.push(format!("{words}: the message does not say it"));
            }
            if error.to_string().contains("MARKED") {
                failures.push(format!("{words}: the message holds the stream"));
            }
            if format!("{error:?}").contains("MARKED") {
                failures.push(format!("{words}: the debug text holds the stream"));
            }
            if error.kept_error_stream() != "MARKED" {
                failures.push(format!("{words}: the stream is not kept"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
