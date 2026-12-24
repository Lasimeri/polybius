//! Port of `apps/zcode-cli/packages/bootstrap/src/sessions.ts` (52 lines): the latest resumable
//! session of a directory and the session list.
//!
//! Difference from the TypeScript: the options carry the configuration result (the original
//! calls `createConfig({ env })` itself) and the home directory `~/` resolves against.

use std::sync::Arc;

use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::storage::session_store::session_store::{
    SqliteSessionStore, SqliteSessionStoreOptions, open_startup_sqlite_session_store,
};
use zc_contracts::interfaces::session_store_port::{
    ListSessionsInput, SessionInfo, SessionStorePort,
};
use zc_rt::Clock;

use crate::app::session_store::get_session_db_path;

/// `ResolveLatestSessionOptions` / `ListZCodeSessionsOptions`.
pub struct SessionListOptions<'a> {
    /// `directory`.
    pub directory: Option<String>,
    /// `sessionStore`: an open store; `None` opens (and closes) the configured database.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// The configuration `createConfig({ env })` produced.
    pub config_result: &'a ConfigResult,
    /// The home directory of `~/`.
    pub home: &'a str,
    /// `limit` (list only; default 50).
    pub limit: Option<i64>,
}

fn with_store<T>(
    options: &SessionListOptions<'_>,
    run: impl FnOnce(&dyn SessionStorePort) -> Result<T, String>,
) -> Result<T, String> {
    if let Some(store) = &options.session_store {
        return run(store.as_ref());
    }
    let store = open_own_store(options, None)?;
    let result = run(&store);
    let _ = store.close();
    result
}

/// The configured database without a startup timer: its migration waits 5,000 ms for the lock of
/// another process, where the application's own opening waits an hour.
fn open_own_store(
    options: &SessionListOptions<'_>,
    clock: Option<Arc<dyn Clock>>,
) -> Result<SqliteSessionStore, String> {
    let db_path = get_session_db_path(options.config_result, None, options.home);
    open_startup_sqlite_session_store(&SqliteSessionStoreOptions {
        db_path: Some(db_path),
        clock,
        ..SqliteSessionStoreOptions::default()
    })
    .map_err(|error| error.to_string())
}

/// `resolveLatestSession(options)`: the newest root session of the directory, if any.
pub fn resolve_latest_session(
    options: &SessionListOptions<'_>,
) -> Result<Option<SessionInfo>, String> {
    with_store(options, |store| {
        let sessions = store
            .list_sessions(&ListSessionsInput {
                directory: options.directory.clone(),
                limit: Some(1),
                roots: Some(true),
                ..ListSessionsInput::default()
            })
            .map_err(|error| error.to_string())?;
        Ok(sessions.into_iter().next())
    })
}

/// `listZCodeSessions(options)`: the root sessions of the directory, newest first.
pub fn list_zcode_sessions(options: &SessionListOptions<'_>) -> Result<Vec<SessionInfo>, String> {
    with_store(options, |store| {
        store
            .list_sessions(&ListSessionsInput {
                directory: options.directory.clone(),
                limit: Some(options.limit.unwrap_or(50)),
                roots: Some(true),
                ..ListSessionsInput::default()
            })
            .map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use serde_json::json;

    use super::*;
    use crate::app::session_store::tests::{LockClock, prepare, rows};

    /// Rows `resolveLatestSession` and `listZCodeSessions` of lanes/t23/startup_store_probe.out.
    #[test]
    fn a_locked_database_is_given_up_after_the_same_time() {
        let own = ["resolveLatestSession", "listZCodeSessions"];
        let mut seen = 0;
        for row in rows("open", 6) {
            if !own.contains(&row["case"].as_str().expect("a case")) {
                continue;
            }
            seen += 1;
            let (place, db_path, config) = prepare("sessions-locked", &json!({ "opened": true }));
            let clock = LockClock::new(Some(&db_path));
            let options = SessionListOptions {
                directory: None,
                session_store: None,
                config_result: &config,
                home: &place,
                limit: None,
            };
            let error = open_own_store(&options, Some(clock.clone())).expect_err("locked");
            assert_eq!(row["error"], error.replace(&place, "SCRATCH"));
            assert_eq!(row["waited"], clock.waited.load(Ordering::SeqCst));
        }
        assert_eq!(seen, own.len());
    }
}
