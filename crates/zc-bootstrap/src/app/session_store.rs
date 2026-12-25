//! Port of `apps/zcode-cli/packages/bootstrap/src/app/session-store.ts` (153 lines): opening the
//! SQLite session store at startup and reading facts out of it.
//!
//! Differences from the TypeScript:
//! - `asLocalSettingStore` and `asInputHistoryStore` ask the store itself
//!   (`SessionStorePort::local_setting_store` and `input_history_store`) where the original looks
//!   for the two methods on the object. A store with one of the two cannot exist here.
//! - `isClosableSessionStore` is the same kind of test and is NOT PORTED: the close of the session
//!   facade takes a closure (`CreateSessionFacadeDeps::close_session_store`).
//! - `readProjectPermissionMode`: a store of the port answers a mode, never a promise of one.
//! - The home directory of `~/` is a parameter; the tests also hand in the clock.
//!
//! Rows of the two openings: lanes/t23/startup_store_probe.out.

use std::sync::Arc;

use serde_json::{Value, json};
use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::config::file_config_adapter::resolve_path;
use zc_adapters::storage::session_store::migration_runner::{
    AsyncSqliteMigrationOptions, SqliteMigrationProgress, SqliteMigrationProgressHook,
};
use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
use zc_contracts::interfaces::input_history_port::InputHistoryStorePort;
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_contracts::interfaces::session_store_port::{
    LocalSettingStorePort, SESSION_ENTRY_MODEL_SELECTION, SessionStorePort,
};
use zc_contracts::interfaces::shared::{ProjectId, SessionId};
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::model::{ModelSelection, parse_model_selection_value};
use zc_rt::Clock;
use zc_shared::highspeed::HIGHSPEED_PROVIDER_IDS;

use crate::startup_logging::{StartupTimer, StartupTimerLogOptions};

/// `asInputHistoryStore(store)`: the store itself when it keeps the input history, else none.
pub fn as_input_history_store(
    store: &Arc<dyn SessionStorePort>,
) -> Option<Arc<dyn InputHistoryStorePort>> {
    store.clone().input_history_store()
}

/// `asLocalSettingStore(store)`: the store itself when it keeps local settings, else none.
pub fn as_local_setting_store(
    store: &Arc<dyn SessionStorePort>,
) -> Option<Arc<dyn LocalSettingStorePort>> {
    store.clone().local_setting_store()
}

/// `readProjectPermissionMode(store, projectID)`: no store, no mode.
pub fn read_project_permission_mode(
    store: Option<&dyn LocalSettingStorePort>,
    project_id: &ProjectId,
) -> Result<Option<CollaborationMode>, PortError> {
    store.map_or(Ok(None), |store| {
        store.get_project_permission_mode(project_id)
    })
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

/// `openStartupSessionStore(configResult, startupTimer)`: opens (and migrates) the session
/// database of the application; every phase of the migration is a mark of the timer.
pub fn open_startup_session_store(
    config_result: &ConfigResult,
    home: &str,
    startup_timer: &Arc<StartupTimer>,
) -> Result<SqliteSessionStore, String> {
    open_for_the_app(config_result, home, startup_timer, None)
}

fn open_for_the_app(
    config_result: &ConfigResult,
    home: &str,
    startup_timer: &Arc<StartupTimer>,
    clock: Option<Arc<dyn Clock>>,
) -> Result<SqliteSessionStore, String> {
    let marks = startup_timer.clone();
    open_with_marks(
        &get_session_db_path(config_result, None, home),
        startup_timer,
        clock,
        [
            "ZCode SQLite migration started",
            "bootstrap.app.startup.sqlite_migration.started",
            "ZCode SQLite migration completed",
            "bootstrap.app.startup.sqlite_migration.completed",
        ],
        Some(Arc::new(move |progress| {
            marks.mark(
                "SQLite startup state",
                StartupTimerLogOptions {
                    context: Some(progress_context(progress)),
                    event: "bootstrap.app.startup.storage_state",
                    stage: STAGE,
                },
            );
            Ok(())
        })),
    )
}

const STAGE: &str = "migrate_session_db";

/// Opens the database between two marks (`[message, event]` of the first and of the second). The
/// migration options hold no lock wait: the migration then waits an hour for another process.
fn open_with_marks(
    db_path: &str,
    startup_timer: &StartupTimer,
    clock: Option<Arc<dyn Clock>>,
    [started, started_event, completed, completed_event]: [&str; 4],
    on_progress: Option<SqliteMigrationProgressHook>,
) -> Result<SqliteSessionStore, String> {
    let options = |event| {
        let mut context = LogContext::default();
        context
            .extra
            .insert("dbPath".to_string(), Value::from(db_path));
        StartupTimerLogOptions {
            context: Some(context),
            event,
            stage: STAGE,
        }
    };
    startup_timer.start(started, options(started_event));
    let store = SqliteSessionStore::open_startup(
        &SqliteSessionStoreOptions {
            db_path: Some(db_path.to_string()),
            clock: clock.clone(),
            ..SqliteSessionStoreOptions::default()
        },
        &AsyncSqliteMigrationOptions {
            lock_wait_timeout_ms: None,
            on_progress,
            clock,
        },
    )
    .map_err(|error| error.to_string())?;
    startup_timer.mark(completed, options(completed_event));
    Ok(store)
}

/// `{ ...progress }`, in the order the original's migration writes the keys (rows `last-missing`
/// and `ledger-empty`); the order of the type's members is another one.
fn progress_context(progress: &SqliteMigrationProgress) -> LogContext {
    let mut members = serde_json::to_value(progress).unwrap_or_default();
    let mut context = LogContext::default();
    for key in [
        "phase",
        "elapsedMs",
        "migration",
        "errorCode",
        "migrationId",
        "sqliteCode",
        "systemCode",
        "completed",
        "total",
    ] {
        if let Some(value) = members.get_mut(key) {
            context.extra.insert(key.to_string(), value.take());
        }
    }
    context
}

/// `openStartupZCodeProtocolSessionStore(configResult, startupTimer)`: the opening of the
/// protocol server, which marks the beginning and the end only.
pub fn open_startup_zcode_protocol_session_store(
    config_result: &ConfigResult,
    home: &str,
    startup_timer: &Arc<StartupTimer>,
) -> Result<SqliteSessionStore, String> {
    open_for_the_protocol(config_result, home, startup_timer, None)
}

fn open_for_the_protocol(
    config_result: &ConfigResult,
    home: &str,
    startup_timer: &Arc<StartupTimer>,
    clock: Option<Arc<dyn Clock>>,
) -> Result<SqliteSessionStore, String> {
    open_with_marks(
        &get_session_db_path(config_result, None, home),
        startup_timer,
        clock,
        [
            "ZCode Protocol SQLite migration started",
            "zcode_protocol.startup.sqlite_migration.started",
            "ZCode Protocol SQLite migration completed",
            "zcode_protocol.startup.sqlite_migration.completed",
        ],
        None,
    )
}

/// `closeSessionStore(store)`.
pub fn close_session_store(store: &SqliteSessionStore) -> Result<(), String> {
    store.close().map_err(|error| error.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::Duration;

    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_adapters::storage::session_store::rows::SqliteDb;
    use zc_adapters::storage::session_store::sqlite_session_store::open_startup_sqlite_session_store;
    use zc_rt::{CancelToken, RtResult, Scheduled, SystemClock};

    use super::*;
    use crate::app::runtime_config::tests::scratch;
    use crate::startup_logging::tests::{Recorder, assert_events, stepped};

    /// The probe's time: only a sleep moves it, by its own length. At 10,000 the lock that
    /// another connection holds on the database goes away.
    pub(crate) struct LockClock {
        pub(crate) waited: AtomicI64,
        lock: Mutex<Option<SqliteDb>>,
    }

    impl LockClock {
        pub(crate) fn new(locked: Option<&str>) -> Arc<LockClock> {
            let lock = locked.map(|db_path| {
                let other = SqliteDb::open(db_path, 0, false).expect("another connection");
                other.exec("begin immediate").expect("the write lock");
                other
            });
            Arc::new(LockClock {
                waited: AtomicI64::new(0),
                lock: Mutex::new(lock),
            })
        }
    }

    impl Clock for LockClock {
        fn now_ms(&self) -> u64 {
            self.wall_ms().unsigned_abs()
        }
        fn wall_ms(&self) -> i64 {
            1_700_000_000_000 + self.waited.load(Ordering::SeqCst)
        }
        fn sleep(&self, duration: Duration, _cancel: &CancelToken) -> RtResult<()> {
            let ms = i64::try_from(duration.as_millis()).expect("a short sleep");
            if self.waited.fetch_add(ms, Ordering::SeqCst) + ms >= 10_000 {
                self.lock.lock().expect("the lock").take();
            }
            Ok(())
        }
        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            SystemClock::new().schedule(after, task)
        }
    }

    /// The rows of `kind` in lanes/t23/startup_store_probe.out.
    pub(crate) fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/startup_store_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    /// The place of a case with its database as `setup` describes it, and its configuration.
    pub(crate) fn prepare(name: &str, setup: &Value) -> (String, String, ConfigResult) {
        let place = scratch(name);
        let db_path = format!("{place}/cli/db/db.sqlite");
        std::fs::create_dir_all(format!("{place}/cli/db")).expect("the directory");
        let mut config = create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(place.clone()),
            home: place.clone(),
            ..ConfigFactoryOptions::default()
        });
        config.config.storage.session_db_path = db_path.clone();
        if setup["opened"] == true {
            let store = open_startup_sqlite_session_store(&SqliteSessionStoreOptions {
                db_path: Some(db_path.clone()),
                ..SqliteSessionStoreOptions::default()
            });
            store.expect("the first opening").close().expect("closed");
        }
        for statement in setup["sql"].as_array().into_iter().flatten() {
            let db = SqliteDb::open(&db_path, 0, false).expect("the database");
            db.exec(statement.as_str().expect("a statement"))
                .expect("executed");
        }
        if let Some(text) = setup["text"].as_str() {
            std::fs::write(&db_path, text).expect("the text");
        }
        if setup["directory"] == true {
            std::fs::create_dir_all(&db_path).expect("the directory in the way");
        }
        (place, db_path, config)
    }

    #[test]
    fn the_openings_log_and_wait_as_the_original() {
        for row in rows("timer", 13) {
            let case = format!("{}-{}", row["call"], row["case"]).replace('"', "");
            let setup = &row["setup"];
            let (place, db_path, config) = prepare(&format!("startup-{case}"), setup);
            let clock = LockClock::new((setup["locked"] == true).then_some(db_path.as_str()));
            let recorder = Arc::new(Recorder::default());
            let base = json!({ "traceId": "t", "sessionId": "s", "module": "bootstrap", "startupKind": "zcode_app" });
            let timer = Arc::new(StartupTimer::new(
                recorder.clone(),
                serde_json::from_value(base).expect("a context"),
                stepped((1..=100).map(f64::from).collect()),
                Some(0.0),
            ));
            let open = match row["call"].as_str() {
                Some("openStartupSessionStore") => open_for_the_app,
                _ => open_for_the_protocol,
            };
            let outcome = match open(&config, &place, &timer, Some(clock.clone())) {
                Ok(store) => {
                    store.close().expect("closed");
                    json!({ "value": "a store" })
                }
                Err(error) => json!({ "error": error.replace(&place, "SCRATCH") }),
            };
            let waited = clock.waited.load(Ordering::SeqCst);
            assert_eq!(
                (waited, &case),
                (row["waited"].as_i64().unwrap_or(-1), &case)
            );
            for key in ["value", "error"] {
                assert_eq!(outcome.get(key), row.get(key), "{case}");
            }
            let events = serde_json::to_string(&*recorder.0.lock().expect("the events"));
            let events = events.expect("JSON").replace(&place, "SCRATCH");
            let events: Vec<Value> = serde_json::from_str(&events).expect("the events");
            assert_events(&events, &row);
            for (own, recorded) in events.iter().zip(row["events"].as_array().expect("events")) {
                let facts = |event: &Value| event[2]["migration"].to_string();
                assert_eq!(facts(own), facts(recorded), "{case}");
            }
        }
    }

    /// The row `sqlite` of lanes/t23/input_history_store_probe.ts: the store of the program is its
    /// own store of the input history, the very same object.
    #[test]
    fn the_programs_store_keeps_the_input_history_as_the_original() {
        let recorded = include_str!("../../../../lanes/t23/input_history_store_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .find(|row| row["case"] == "sqlite")
            .expect("the row");
        let (_, db_path, _) = prepare("input-history-store", &json!({}));
        let store = open_startup_sqlite_session_store(&SqliteSessionStoreOptions {
            db_path: Some(db_path),
            ..SqliteSessionStoreOptions::default()
        });
        let store: Arc<dyn SessionStorePort> = Arc::new(store.expect("the store"));
        let answer = match as_input_history_store(&store) {
            None => "none",
            Some(given) if std::ptr::addr_eq(Arc::as_ptr(&given), Arc::as_ptr(&store)) => {
                "the store"
            }
            Some(_) => "another object",
        };
        assert_eq!(json!(answer), recorded["answer"]);
    }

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
