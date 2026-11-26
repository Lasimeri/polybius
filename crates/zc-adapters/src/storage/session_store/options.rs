//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/options.ts`: the options
//! of the SQLite session store and its debug counts.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::Clock;

/// Where an injected fork commit fault fires (tests of transaction atomicity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ForkCommitFaultStage {
    AfterChild,
    AfterMessages,
    AfterGoal,
    AfterEntries,
    AfterInput,
    AfterCommandFact,
    BeforeCommit,
}

impl ForkCommitFaultStage {
    /// The stage name as written in messages.
    pub fn as_str(self) -> &'static str {
        match self {
            ForkCommitFaultStage::AfterChild => "afterChild",
            ForkCommitFaultStage::AfterMessages => "afterMessages",
            ForkCommitFaultStage::AfterGoal => "afterGoal",
            ForkCommitFaultStage::AfterEntries => "afterEntries",
            ForkCommitFaultStage::AfterInput => "afterInput",
            ForkCommitFaultStage::AfterCommandFact => "afterCommandFact",
            ForkCommitFaultStage::BeforeCommit => "beforeCommit",
        }
    }
}

/// The options of `SqliteSessionStore::open`.
#[derive(Clone, Default)]
pub struct SqliteSessionStoreOptions {
    pub db_path: Option<String>,
    /// Only for transaction atomicity tests; production callers must not set it.
    pub fork_commit_fault_at: Option<ForkCommitFaultStage>,
    /// Only for tests of the startup lock wait bound; production uses the default.
    pub startup_lock_timeout_ms: Option<i64>,
    /// The clock of every `Date.now()` of the store (Rust only; the system clock when absent).
    pub clock: Option<Arc<dyn Clock>>,
}

impl std::fmt::Debug for SqliteSessionStoreOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteSessionStoreOptions")
            .field("db_path", &self.db_path)
            .field("fork_commit_fault_at", &self.fork_commit_fault_at)
            .field("startup_lock_timeout_ms", &self.startup_lock_timeout_ms)
            .field("clock", &self.clock.is_some())
            .finish()
    }
}

/// Row counts of the store's tables (debugging).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStoreDebugCounts {
    pub sessions: i64,
    pub messages: i64,
    pub parts: i64,
    pub todos: i64,
    pub targets: i64,
    pub session_entries: i64,
    pub permissions: i64,
    pub local_settings: i64,
    pub schema_migrations: i64,
    pub input_history: i64,
    pub model_usage: i64,
    pub tool_usage: i64,
    pub turn_usage: i64,
}
