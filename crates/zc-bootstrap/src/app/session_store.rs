//! Port of `apps/zcode-cli/packages/bootstrap/src/app/session-store.ts` (153 lines): opening the
//! SQLite session store at startup and reading facts out of it.
//!
//! Differences from the TypeScript:
//! - `isClosableSessionStore`, `asInputHistoryStore`, `asLocalSettingStore` are structural type
//!   tests of a JavaScript object; the Rust store is the concrete `SqliteSessionStore`, which
//!   has all three capabilities, so they are not needed and not ported.
//! - `openStartupSessionStore` takes no startup timer: `startup-logging.ts` (the timer's marks
//!   go into the log file only) is not ported; the store is opened the same way.
//! - `readProjectPermissionMode` reads the concrete store, whose answer is never a promise.
//!
//! PARTIAL: `openStartupZCodeProtocolSessionStore` (the app-server's opening, the same without
//! the progress marks) comes with the protocol server.

use serde_json::{Value, json};
use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::config::file_config_adapter::resolve_path;
use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
use zc_adapters::storage::session_store::sqlite_session_store::{
    SqliteSessionStore, open_startup_sqlite_session_store,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_contracts::interfaces::session_store_port::{
    SESSION_ENTRY_MODEL_SELECTION, SessionStorePort,
};
use zc_contracts::interfaces::shared::{ProjectId, SessionId};
use zc_contracts::model::model::{ModelSelection, parse_model_selection_value};
use zc_shared::highspeed::HIGHSPEED_PROVIDER_IDS;

/// `readProjectPermissionMode(store, projectID)`: a mode that cannot be read counts as none.
pub fn read_project_permission_mode(
    store: &SqliteSessionStore,
    project_id: &ProjectId,
) -> Option<CollaborationMode> {
    store
        .get_project_permission_mode_sync(project_id)
        .ok()
        .flatten()
}

/// `readSessionModelSelection(store, sessionID)`: the latest explicit choice of the session; on
/// a resume it ranks above the default of the environment.
pub fn read_session_model_selection(
    store: &dyn SessionStorePort,
    session_id: &SessionId,
) -> Result<Option<ModelSelection>, PortError> {
    let entries = store.session_entries(session_id, Some(SESSION_ENTRY_MODEL_SELECTION))?;
    Ok(entries.last().and_then(|entry| {
        let entry = serde_json::to_value(entry).unwrap_or_default();
        session_model_selection_from(entry.get("data")?)
    }))
}

/// A reasoning of the wrong type may not wipe out the identity of the model: then only the two
/// ids are read, never an older field or a default. The registry still checks the choice before
/// it is used.
fn session_model_selection_from(data: &Value) -> Option<ModelSelection> {
    parse_model_selection_value(data)
        .or_else(|| {
            let current = data.as_object()?;
            let mut ids = json!({});
            for key in ["providerId", "modelId"] {
                if let Some(value) = current.get(key) {
                    ids[key] = value.clone();
                }
            }
            parse_model_selection_value(&ids)
        })
        // A provider of the highspeed card is the identity of one turn, never the resident
        // choice of a session: an old fork that saved one comes back unbound.
        .filter(|selection| {
            let provider = selection.provider_id.as_str();
            provider != HIGHSPEED_PROVIDER_IDS.zai && provider != HIGHSPEED_PROVIDER_IDS.bigmodel
        })
}

/// `getSessionDbPath(configResult, workingDirectory?)`: the configured database path; a
/// relative path (not `~/`) resolves against `working_directory` when one is given, otherwise
/// `resolvePath` (`~/` against `home`, else against the process directory).
pub fn get_session_db_path(
    config_result: &ConfigResult,
    working_directory: Option<&str>,
    home: &str,
) -> String {
    let configured = &config_result.config.storage.session_db_path;
    if let Some(directory) = working_directory
        && !configured.starts_with('/')
        && !configured.starts_with("~/")
    {
        return zc_adapters::skills::roots::resolve_path(directory, configured);
    }
    resolve_path(configured, home)
}

/// `openStartupSessionStore(configResult)`: opens (and migrates) the session database.
pub fn open_startup_session_store(
    config_result: &ConfigResult,
    home: &str,
) -> Result<SqliteSessionStore, String> {
    let db_path = get_session_db_path(config_result, None, home);
    open_startup_sqlite_session_store(&SqliteSessionStoreOptions {
        db_path: Some(db_path),
        ..SqliteSessionStoreOptions::default()
    })
    .map_err(|error| error.to_string())
}

/// `closeSessionStore(store)`.
pub fn close_session_store(store: &SqliteSessionStore) -> Result<(), String> {
    store.close().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected values read from the source; the resume of a session end to end is recorded in
    /// lanes/t23/headless_probe.out.
    #[test]
    fn a_saved_choice_keeps_its_model_and_drops_a_card() {
        let ids = |data: Value| {
            session_model_selection_from(&data)
                .map(|selection| format!("{}/{}", selection.provider_id, selection.model_id))
        };
        let model = Some("p/m".to_string());
        assert_eq!(ids(json!({ "providerId": "p", "modelId": "m" })), model);
        assert_eq!(
            ids(json!({ "providerId": "p", "modelId": "m", "reasoning": 5 })),
            model
        );
        assert_eq!(ids(json!({ "modelId": "m" })), None);
        assert_eq!(ids(json!("p/m")), None);
        assert_eq!(
            ids(json!({ "providerId": HIGHSPEED_PROVIDER_IDS.zai, "modelId": "m" })),
            None
        );
    }
}
