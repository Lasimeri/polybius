//! Port of `packages/services/src/startup-storage/contract.ts` (16 lines): how a host has the
//! agent's database migrated before anything of its work starts.
//!
//! TYPES ONLY, PROVEN BY THE FILES THAT USE THEM; none does yet (by search 0 other files under
//! crates/ name one).
//!
//! NO DEBUG: [`AgentCommand`] and [`AgentStorageMigrationInput`] hold free arguments and an
//! environment.
//!
//! Differences:
//! - The call blocks and takes a cancel token, where the original answers a promise and has no
//!   signal of its caller. Its firing is the error `Cancelled`, never a failed migration.
//! - A variable that the original's environment holds as absent is not in the map.

use std::collections::BTreeMap;

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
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

/// Has the agent's database migrated.
pub trait StartupStorageContract: Send + Sync {
    /// Waits until the agent's own program has migrated the database and closed it. An exit code
    /// that is not 0 and an answer of another shape are errors; no runtime of the agent is started.
    fn migrate_agent(
        &self,
        input: &AgentStorageMigrationInput,
        cancel: &CancelToken,
    ) -> Result<MigrationResult, SharedError>;
}
