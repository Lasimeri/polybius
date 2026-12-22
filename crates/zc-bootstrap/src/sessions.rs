//! Port of `apps/zcode-cli/packages/bootstrap/src/sessions.ts` (52 lines): the latest resumable
//! session of a directory and the session list.
//!
//! Difference from the TypeScript: the options carry the configuration result (the original
//! calls `createConfig({ env })` itself) and the home directory `~/` resolves against.

use std::sync::Arc;

use zc_adapters::config::config_factory::ConfigResult;
use zc_contracts::interfaces::session_store_port::{
    ListSessionsInput, SessionInfo, SessionStorePort,
};

use crate::app::session_store::open_startup_session_store;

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
    let store = open_startup_session_store(options.config_result, options.home)?;
    let result = run(&store);
    let _ = store.close();
    result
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
