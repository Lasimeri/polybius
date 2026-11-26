//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store.ts`: the barrel of the
//! SQLite session store.
//!
//! The run introspection types live in adapters, not contracts: they speak the vocabulary of
//! journal rows (dwf_run columns + timestamps), not a cross-boundary tool payload, and the host
//! reuses this one signature for its capability probe instead of copying it.

pub use super::errors::{
    SqliteSessionMigrationError, SqliteSessionMigrationErrorKind,
    SqliteSessionMigrationErrorOptions,
};
pub use super::migration_runner::{AsyncSqliteMigrationOptions, SqliteMigrationProgress};
pub use super::options::{SessionStoreDebugCounts, SqliteSessionStoreOptions};
pub use super::repositories::dwf_journal::{
    DwfArtifactItem, DwfArtifactItemsQuery, DwfListRunsQuery, DwfNodeStatusCounts,
    DwfRunIntrospectionQueries, DwfRunLifeSpan, create_dwf_journal_store,
};
pub use super::repositories::dwf_journal_codecs::{
    DwfRunDetailRow, DwfRunListItem, DwfRunSessionListItem, DwfRunSessionRow, DwfRunTimestamps,
    DwfWorldNodeRow,
};
pub use super::repositories::dwf_journal_pages::DwfEventPageQuery;
pub use super::sqlite_session_store::{
    SqliteSessionStore, create_sqlite_session_store, get_default_session_db_path,
    open_startup_sqlite_session_store,
};
