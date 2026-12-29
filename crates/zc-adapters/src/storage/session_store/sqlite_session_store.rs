//! Port of `apps/zcode-cli/packages/adapters/src/storage/session-store/sqlite-session-store.ts`:
//! the SQLite session store (`SessionStorePort`, `InputHistoryStorePort`,
//! `LocalSettingStorePort`, `ScriptWorkflowStorePort`, `UsageStorePort`) and its startup.
//!
//! Differences from the TypeScript:
//! - The store owns one connection ([`SharedDb`]); every method takes it for its whole duration,
//!   transactions included, which gives the serial order of the single JavaScript thread. The
//!   dwf journal store shares the same connection.
//! - `Date.now()` is the store's clock ([`SqliteSessionStoreOptions::clock`], the system clock by
//!   default).
//! - The fork bundle locality checks and the shared context transitions read the JSON forms of
//!   the contracts values, exactly the property reads of the TypeScript.
//! - `open` creates the database directory with `std::fs::create_dir_all`.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value};
use zc_contracts::interfaces::input_history_port::{
    InputHistoryEntry, InputHistoryStorePort, RecallPreviousInputHistoryInput,
    RecordInputHistoryInput,
};
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_contracts::interfaces::session_store_port::{
    AccountTargetUsageInput, AppUsageQueryInput, AppUsageQueryResult,
    ClaimLegacySessionWorkspaceInput, CommitPermissionFullAccessInput, CopyFrom,
    CreateSessionInput, CreateTargetInput, EntryTime, ExpectedSharedContextImportStatus,
    FinishTargetRunInput, ForkChildSessionMetadata, ForkCommitBundle, ListSessionsInput,
    LocalSettingStorePort, MessageInfo, MessagePart, MessageWithParts, ModelUsageRecord,
    RepairLegacyRemoteSessionWorkspaceInput, RepairRemoteSessionPathsInput, RevertSummary,
    SaveSessionInputRecordInput, SessionEntryInfo, SessionInfo, SessionInputRecord,
    SessionInputStatus, SessionInputUpdate, SessionRevert, SessionStoreOptionalMethod,
    SessionStorePort, SetTargetInput, SettledSessionInputStatus, SharedContextImportCommitBundle,
    SharedContextImportTransition, TargetRunRef, TaskUsageQueryInput, TaskUsageQueryResult,
    ToolUsageRecord, TurnUsageRecord, UpdateSessionInput, UsageStorePort,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, ProjectId, SessionId};
use zc_contracts::tools::target::{GoalStatus, SessionGoal};
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::workflow::script::{
    AppendScriptWorkflowEventInput, CreateScriptWorkflowActivityInput,
    CreateScriptWorkflowRunInput, CreateSessionTaskLinkInput,
    FindCachedScriptWorkflowActivityInput, ListScriptWorkflowActivitiesInput,
    ListScriptWorkflowEventsInput, ListScriptWorkflowRunsInput, ScriptWorkflowActivityRecord,
    ScriptWorkflowDefinitionRecord, ScriptWorkflowEventRecord, ScriptWorkflowRunRecord,
    ScriptWorkflowStorePort, SessionTaskLinkRecord, UpdateScriptWorkflowActivityInput,
    UpdateScriptWorkflowRunInput, UpsertScriptWorkflowDefinitionInput,
};
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::database_startup::DatabaseStartupErrorCode;
use zc_shared::sqlite_migrations::contract::MigrationResult;

use super::super::fs_fault_injection::{
    StorageFsFaultInput, StorageFsFaultOperation, maybe_throw_storage_fs_fault,
};
use super::super::session_target::{
    account_session_target_usage, clear_session_target, clone_session_target_for_fork,
    create_session_target, finish_session_target_run, heartbeat_session_target_run,
    read_session_target, recover_interrupted_session_target_run, set_session_target,
    start_session_target_run, update_session_target_status, update_session_target_summary_title,
};
use super::errors::{
    SqliteSessionMigrationError, SqliteSessionMigrationErrorOptions, StorageError,
};
use super::migration_runner::{
    AsyncSqliteMigrationOptions, DEFAULT_SQLITE_STARTUP_LOCK_TIMEOUT_MS,
    run_sqlite_session_migrations_async,
};
use super::options::{ForkCommitFaultStage, SessionStoreDebugCounts, SqliteSessionStoreOptions};
pub use super::paths::get_default_session_db_path;
use super::repositories::dwf_journal::{SqliteDwfJournalStore, create_dwf_journal_store};
use super::repositories::{
    debug, input_history, local_settings, messages, permission_full_access,
    script_workflow_activities, script_workflow_runs, session_entries, session_inputs, sessions,
    todos, usage,
};
use super::rows::{SharedDb, SqliteDb};

/// `String(value)` of a JSON property read (`undefined` for an absent one).
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number
            .as_f64()
            .map_or_else(|| number.to_string(), zc_json::number::to_js_string),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| js_string(Some(item)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Result<Value, StorageError> {
    serde_json::to_value(value).map_err(|error| StorageError::json(&error))
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn fork_child_session_id(entry: &SessionEntryInfo) -> Option<SessionId> {
    let ack = object(object(Some(&entry.data))?.get("ack"))?;
    let result = object(ack.get("result"))?;
    result
        .get("sessionId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn assert_fork_bundle_child_local(bundle: &ForkCommitBundle) -> Result<(), StorageError> {
    let child_id = bundle.child.id.clone();
    let command_result = to_value(&bundle.command_fact.ack.result)?;
    let result = command_result.as_object();
    let session_id = result
        .and_then(|result| result.get("sessionId"))
        .and_then(Value::as_str)
        .map(|id| js_trim(id).to_string())
        .unwrap_or_default();
    let type_ = result
        .and_then(|result| result.get("type"))
        .and_then(Value::as_str);
    let is_fork_result = type_ == Some("forkAssistant")
        || type_ == Some("createSelectionSideSession")
        || (type_ == Some("editUserQuery")
            && result
                .and_then(|result| result.get("disposition"))
                .and_then(Value::as_str)
                == Some("fork"));
    if !is_fork_result || session_id.is_empty() || session_id != child_id {
        // A missing or non-fork command result would leave an idempotency fact that cannot be
        // replayed onto the child.
        return Err(StorageError::error(
            "Fork bundle command result is missing, invalid, or not child-local",
        ));
    }
    let message_ids: HashSet<String> = bundle
        .messages
        .iter()
        .map(|message| message.info.id().clone())
        .collect();
    let assert_message = |value: Option<&Value>, field: &str| -> Result<(), StorageError> {
        if let Some(Value::String(text)) = value
            && !message_ids.contains(text)
        {
            return Err(StorageError::error(format!(
                "Fork bundle {field} is not child-local: {text}"
            )));
        }
        Ok(())
    };
    let mut target_ids: HashSet<String> = HashSet::new();
    if let Some(goal) = &bundle.goal {
        target_ids.insert(goal.source.target_id.clone());
    }
    for message in &bundle.messages {
        let info = to_value(&message.info)?;
        if js_string(info.get("sessionID")) != child_id {
            return Err(StorageError::error(
                "Fork bundle message session is not child-local",
            ));
        }
        if info.get("role").and_then(Value::as_str) == Some("assistant")
            && !message_ids.contains(&js_string(info.get("parentID")))
        {
            return Err(StorageError::error(
                "Fork bundle assistant parent is not child-local",
            ));
        }
        let anchor = object(info.get("anchor"));
        if let Some(Value::Array(ids)) = anchor.and_then(|anchor| anchor.get("orderedMessageIds")) {
            for id in ids {
                assert_message(Some(id), "anchor orderedMessageId")?;
            }
        }
        assert_message(
            anchor.and_then(|anchor| anchor.get("boundaryMessageId")),
            "anchor boundaryMessageId",
        )?;
        let goal_boundary = object(anchor.and_then(|anchor| anchor.get("goalBoundary")));
        if goal_boundary
            .and_then(|boundary| boundary.get("kind"))
            .and_then(Value::as_str)
            == Some("snapshot")
        {
            let target = goal_boundary.and_then(|boundary| boundary.get("target"));
            if js_string(target.and_then(|target| target.get("sessionID"))) != child_id {
                return Err(StorageError::error(
                    "Fork bundle anchor goal session is not child-local",
                ));
            }
            target_ids.insert(js_string(target.and_then(|target| target.get("targetID"))));
        }
        let info_id = js_string(info.get("id"));
        for part in &message.parts {
            let part = to_value(part)?;
            if js_string(part.get("sessionID")) != child_id
                || js_string(part.get("messageID")) != info_id
            {
                return Err(StorageError::error(
                    "Fork bundle part owner is not child-local",
                ));
            }
            let part_type = part.get("type").and_then(Value::as_str);
            if part_type == Some("timeline") {
                assert_message(part.get("anchorMessageId"), "timeline anchorMessageId")?;
                let timeline_type = part.get("timelineType").and_then(Value::as_str);
                if timeline_type == Some("context_compaction") {
                    assert_message(part.get("summaryMessageId"), "timeline summaryMessageId")?;
                }
                if timeline_type == Some("goal_verification") {
                    target_ids.insert(js_string(part.get("targetId")));
                }
            }
            if part_type == Some("compaction") {
                assert_message(part.get("tail_start_id"), "compaction tail_start_id")?;
                assert_message(part.get("summaryMessageId"), "compaction summaryMessageId")?;
                let boundary = object(part.get("compactBoundary"));
                let field = |name: &str| boundary.and_then(|boundary| boundary.get(name));
                assert_message(
                    field("lastSummarizedMessageId"),
                    "compact lastSummarizedMessageId",
                )?;
                for (list, label) in [
                    ("summaryMessageIds", "compact summaryMessageId"),
                    ("attachmentMessageIds", "compact attachmentMessageId"),
                    ("hookResultMessageIds", "compact hookResultMessageId"),
                ] {
                    if let Some(Value::Array(ids)) = field(list) {
                        for id in ids {
                            assert_message(Some(id), label)?;
                        }
                    }
                }
                let preserved = object(field("preservedSegment"));
                let segment = |name: &str| preserved.and_then(|segment| segment.get(name));
                assert_message(segment("headMessageId"), "compact preserved head")?;
                assert_message(segment("anchorMessageId"), "compact preserved anchor")?;
                assert_message(segment("tailMessageId"), "compact preserved tail")?;
            }
            let state = object(part.get("state"));
            if part_type == Some("tool")
                && state
                    .and_then(|state| state.get("status"))
                    .and_then(Value::as_str)
                    == Some("completed")
                && let Some(Value::Array(attachments)) =
                    state.and_then(|state| state.get("attachments"))
            {
                for attachment in attachments {
                    if js_string(attachment.get("sessionID")) != child_id
                        || js_string(attachment.get("messageID")) != info_id
                    {
                        return Err(StorageError::error(
                            "Fork bundle tool attachment owner is not child-local",
                        ));
                    }
                }
            }
        }
    }
    if let Some(goal) = &bundle.goal
        && goal.source.session_id != child_id
    {
        return Err(StorageError::error(
            "Fork bundle goal session is not child-local",
        ));
    }
    for entry in &bundle.entries {
        if entry.session_id != child_id {
            return Err(StorageError::error(
                "Fork bundle verifier entry session is not child-local",
            ));
        }
        let payload = object(object(Some(&entry.data)).and_then(|data| data.get("payload")));
        assert_message(
            payload.and_then(|payload| payload.get("anchorAssistantMessageId")),
            "verifier assistant anchor",
        )?;
        if let Some(Value::String(target_id)) = payload.and_then(|payload| payload.get("targetId"))
            && !target_ids.contains(target_id)
        {
            return Err(StorageError::error(
                "Fork bundle verifier target is not child-local",
            ));
        }
    }
    Ok(())
}

/// The SQLite session store.
pub struct SqliteSessionStore {
    db: Arc<SharedDb>,
    db_path: String,
    fork_commit_fault_at: Option<ForkCommitFaultStage>,
    dwf_journal_store: OnceLock<Arc<SqliteDwfJournalStore>>,
    clock: Arc<dyn Clock>,
    /// What the startup migration did.
    pub migration_result: MigrationResult,
}

impl std::fmt::Debug for SqliteSessionStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteSessionStore")
            .field("db_path", &self.db_path)
            .field("migration_result", &self.migration_result)
            .finish_non_exhaustive()
    }
}

fn parent_dir(path: &str) -> &Path {
    match Path::new(path).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

impl SqliteSessionStore {
    /// Opens (creating the directory and the file when needed) and migrates the database.
    pub fn open(
        options: &SqliteSessionStoreOptions,
        migration_options: Option<&AsyncSqliteMigrationOptions>,
    ) -> Result<SqliteSessionStore, StorageError> {
        let db_path = match &options.db_path {
            Some(path) => path.clone(),
            None => get_default_session_db_path()?,
        };
        let startup_lock_timeout_ms = options
            .startup_lock_timeout_ms
            .unwrap_or(DEFAULT_SQLITE_STARTUP_LOCK_TIMEOUT_MS);
        let clock: Arc<dyn Clock> = options
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(SystemClock::new()));
        let opened = (|| -> Result<SqliteDb, Value> {
            if db_path != ":memory:" {
                let directory = parent_dir(&db_path).to_string_lossy().into_owned();
                maybe_throw_storage_fs_fault(&StorageFsFaultInput {
                    operation: StorageFsFaultOperation::Mkdir,
                    path: &directory,
                })
                .map_err(|error| error.to_error_value())?;
                std::fs::create_dir_all(&directory).map_err(|error| io_error_value(&error))?;
            }
            maybe_throw_storage_fs_fault(&StorageFsFaultInput {
                operation: StorageFsFaultOperation::SqliteOpen,
                path: &db_path,
            })
            .map_err(|error| error.to_error_value())?;
            SqliteDb::open(&db_path, startup_lock_timeout_ms, false)
                .map_err(|error| error.to_error_value())
        })();
        let db = opened.map_err(|cause| {
            StorageError::from(SqliteSessionMigrationError::new(
                format!("Failed to open SQLite session database at {db_path}"),
                SqliteSessionMigrationErrorOptions {
                    cause: Some(cause),
                    db_path: db_path.clone(),
                    kind: DatabaseStartupErrorCode::OpenFailed,
                    migration_id: None,
                },
            ))
        })?;
        let default_migration_options = AsyncSqliteMigrationOptions {
            lock_wait_timeout_ms: Some(startup_lock_timeout_ms),
            clock: Some(clock.clone()),
            ..AsyncSqliteMigrationOptions::default()
        };
        let migration_options = migration_options.unwrap_or(&default_migration_options);
        match run_sqlite_session_migrations_async(&db, &db_path, migration_options) {
            Ok(migration_result) => Ok(SqliteSessionStore {
                db: Arc::new(SharedDb::new(db)),
                db_path,
                fork_commit_fault_at: options.fork_commit_fault_at,
                dwf_journal_store: OnceLock::new(),
                clock,
                migration_result,
            }),
            Err(error) => {
                // A failing close must not mask the migration error.
                drop(db);
                Err(error)
            }
        }
    }

    /// `openStartup`: the same as [`SqliteSessionStore::open`].
    pub fn open_startup(
        options: &SqliteSessionStoreOptions,
        migration_options: &AsyncSqliteMigrationOptions,
    ) -> Result<SqliteSessionStore, StorageError> {
        SqliteSessionStore::open(options, Some(migration_options))
    }

    /// The database path.
    pub fn get_database_path(&self) -> &str {
        &self.db_path
    }

    /// Closes the connection.
    pub fn close(&self) -> Result<(), StorageError> {
        self.db.close()
    }

    fn now(&self) -> i64 {
        self.clock.wall_ms()
    }

    fn throw_before_write(&self) -> Result<(), StorageError> {
        maybe_throw_storage_fs_fault(&StorageFsFaultInput {
            operation: StorageFsFaultOperation::SqliteRun,
            path: &self.db_path,
        })
    }

    fn maybe_throw_fork_commit_fault(
        &self,
        stage: ForkCommitFaultStage,
    ) -> Result<(), StorageError> {
        if self.fork_commit_fault_at == Some(stage) {
            return Err(StorageError::error(format!(
                "injected fork commit fault: {}",
                stage.as_str()
            )));
        }
        Ok(())
    }

    fn with_db<T>(
        &self,
        body: impl FnOnce(&SqliteDb, &dyn Clock) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        let guard = self.db.lock()?;
        body(&guard, self.clock.as_ref())
    }

    fn write<T>(
        &self,
        body: impl FnOnce(&SqliteDb, &dyn Clock) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        self.throw_before_write()?;
        self.with_db(body)
    }

    /// Creates a session.
    pub fn create_session(&self, input: &CreateSessionInput) -> Result<SessionInfo, StorageError> {
        self.write(|db, clock| sessions::create_session(db, input, clock))
    }

    /// Legacy fork primitive: the child session and its command fact in one transaction.
    pub fn create_forked_session_with_metadata(
        &self,
        input: &CreateSessionInput,
        metadata: &ForkChildSessionMetadata,
    ) -> Result<SessionInfo, StorageError> {
        self.throw_before_write()?;
        let Some(parent_id) = input
            .parent_id
            .as_ref()
            .filter(|id| !id.is_empty() && **id == metadata.parent_session_id)
        else {
            return Err(StorageError::error(
                "Fork child metadata parent does not match session parentID",
            ));
        };
        let ordered_message_ids = &metadata.fork_target.ordered_message_ids;
        // When a compaction covers the first query, the stable prefix before the input is
        // legitimately empty; boundaryMessageId still records the edited input for the fact's
        // location, but it is not copied into the child.
        let valid_boundary = !js_trim(&metadata.fork_target.boundary_message_id).is_empty()
            && (ordered_message_ids.is_empty()
                || ordered_message_ids.last() == Some(&metadata.fork_target.boundary_message_id));
        if js_trim(&metadata.source_command_id).is_empty() || !valid_boundary {
            return Err(StorageError::error("Fork child metadata is invalid"));
        }

        // The command key is (parentSessionId, sourceCommandId); session_entry.id is a
        // database-wide key, so the parent is part of the id and two sessions reusing a
        // commandId cannot overwrite each other's facts.
        let entry_id = format!(
            "v4_command_fact:child:{}:{}",
            metadata.parent_session_id, metadata.source_command_id
        );
        let metadata_value = to_value(metadata)?;
        self.with_db(|db, clock| {
            db.immediate(|| {
                let existing =
                    session_entries::session_entries(db, parent_id, Some("v4/command_fact"))?
                        .into_iter()
                        .find(|entry| entry.id == entry_id);
                if let Some(existing) = existing {
                    let Some(child_session_id) = fork_child_session_id(&existing) else {
                        return Err(StorageError::error(format!(
                            "Fork child command fact is corrupt: {entry_id}"
                        )));
                    };
                    let Some(child) = sessions::get_session(db, &child_session_id)? else {
                        return Err(StorageError::error(format!(
                            "Fork child session is missing: {child_session_id}"
                        )));
                    };
                    return Ok(child);
                }

                let child = sessions::create_session(db, input, clock)?;
                let now = clock.wall_ms();
                let data = serde_json::json!({
                    "source": "child",
                    "ack": {
                        "commandId": metadata.source_command_id,
                        "status": "accepted",
                        "revisionAtDecision": 0,
                        "result": { "type": "forkAssistant", "sessionId": child.id },
                    },
                    "metadata": metadata_value,
                });
                session_entries::save_session_entry(
                    db,
                    &SessionEntryInfo {
                        id: entry_id.clone(),
                        session_id: parent_id.clone(),
                        type_: "v4/command_fact".to_string(),
                        touch_session: None,
                        time: EntryTime {
                            created: now,
                            updated: now,
                        },
                        data,
                    },
                )?;
                Ok(child)
            })
        })
    }

    /// The single transactional entry of V4 stable / compact-edit forks.
    pub fn commit_fork_bundle(
        &self,
        bundle: &ForkCommitBundle,
    ) -> Result<SessionInfo, StorageError> {
        self.throw_before_write()?;
        let child = &bundle.child;
        let command_fact = &bundle.command_fact;
        let Some(parent_id) = child.parent_id.as_ref().filter(|id| !id.is_empty()) else {
            return Err(StorageError::error(
                "Fork commit bundle identity is invalid",
            ));
        };
        if *parent_id != command_fact.parent_session_id
            || bundle
                .initial_input
                .as_ref()
                .is_some_and(|input| input.session_id != child.id)
            || command_fact.ack.command_id != command_fact.source_command_id
        {
            return Err(StorageError::error(
                "Fork commit bundle identity is invalid",
            ));
        }
        let entry_id = format!(
            "v4_command_fact:child:{}:{}",
            command_fact.parent_session_id, command_fact.source_command_id
        );
        self.with_db(|db, clock| {
            db.immediate(|| {
                let existing =
                    session_entries::session_entries(db, parent_id, Some("v4/command_fact"))?
                        .into_iter()
                        .find(|entry| entry.id == entry_id);
                if let Some(existing) = existing {
                    let existing_child = match fork_child_session_id(&existing) {
                        Some(id) => sessions::get_session(db, &id)?,
                        None => None,
                    };
                    return existing_child.ok_or_else(|| {
                        StorageError::error(format!(
                            "Fork bundle command fact is corrupt: {entry_id}"
                        ))
                    });
                }

                assert_fork_bundle_child_local(bundle)?;
                let persisted_child = sessions::create_session(db, child, clock)?;
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterChild)?;
                let copy_source = |sources: Option<&Map<String, Value>>, id: &str| {
                    sources
                        .and_then(|sources| sources.get(id))
                        .and_then(Value::as_str)
                        .filter(|source| !source.is_empty())
                        .map(|source| CopyFrom {
                            session_id: parent_id.clone(),
                            id: source.to_string(),
                        })
                };
                for message in &bundle.messages {
                    let message_source = copy_source(
                        bundle
                            .copy_sources
                            .as_ref()
                            .map(|sources| &sources.messages),
                        message.info.id(),
                    );
                    messages::save_message(db, &message.info, message_source.as_ref(), clock)?;
                    for part in &message.parts {
                        let part_source = copy_source(
                            bundle.copy_sources.as_ref().map(|sources| &sources.parts),
                            part.ids().0,
                        );
                        messages::save_part(db, part, part_source.as_ref(), clock)?;
                    }
                }
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterMessages)?;
                if let Some(goal) = &bundle.goal {
                    clone_session_target_for_fork(db, &goal.source, &child.id, goal.status, clock)?;
                }
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterGoal)?;
                for entry in &bundle.entries {
                    session_entries::save_session_entry(db, entry)?;
                }
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterEntries)?;
                if let Some(initial_input) = &bundle.initial_input {
                    session_inputs::save_session_input(
                        db,
                        &initial_input.id,
                        &initial_input.session_id,
                        &initial_input.kind,
                        initial_input.delivery,
                        &initial_input.payload,
                        clock,
                    )?;
                }
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterInput)?;
                let now = clock.wall_ms();
                let mut data = Map::new();
                data.insert("source".to_string(), Value::from("child"));
                data.insert("ack".to_string(), to_value(&command_fact.ack)?);
                data.insert(
                    "metadata".to_string(),
                    Value::Object(command_fact.metadata.clone()),
                );
                session_entries::save_session_entry(
                    db,
                    &SessionEntryInfo {
                        id: entry_id.clone(),
                        session_id: parent_id.clone(),
                        type_: "v4/command_fact".to_string(),
                        touch_session: None,
                        time: EntryTime {
                            created: now,
                            updated: now,
                        },
                        data: Value::Object(data),
                    },
                )?;
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::AfterCommandFact)?;
                self.maybe_throw_fork_commit_fault(ForkCommitFaultStage::BeforeCommit)?;
                Ok(persisted_child)
            })
        })
    }

    /// Commits a share import: the session, its model-only context message and the provenance.
    pub fn commit_shared_context_import_bundle(
        &self,
        bundle: &SharedContextImportCommitBundle,
    ) -> Result<SessionInfo, StorageError> {
        self.throw_before_write()?;
        let session = &bundle.session;
        let context_message = &bundle.context_message;
        let provenance = &bundle.provenance;
        let info = to_value(&context_message.info)?;
        // session_entry.id is a database-wide key and saveSessionEntry's on conflict(id) would
        // move the entry to the later writer; a provenance id without the session namespace
        // would steal the first session's entry when the same share is imported into a second
        // session. The guard sits at the single write entry and covers every caller.
        if *context_message.info.session_id() != session.id
            || provenance.session_id != session.id
            || !provenance.id.contains(session.id.as_str())
            || info.get("role").and_then(Value::as_str) != Some("user")
            || info.get("visibility").and_then(Value::as_str) != Some("model-only")
            || info.get("source").and_then(Value::as_str) != Some("shared_context")
        {
            return Err(StorageError::error(
                "Shared context import bundle identity is invalid",
            ));
        }
        self.with_db(|db, clock| {
            db.immediate(|| {
                if let Some(existing) = sessions::get_session(db, &session.id)? {
                    let entry =
                        session_entries::session_entries(db, &session.id, Some(&provenance.type_))?
                            .into_iter()
                            .find(|candidate| candidate.id == provenance.id);
                    if entry.is_none() {
                        return Err(StorageError::error(
                            "Shared context import session is incomplete",
                        ));
                    }
                    return Ok(existing);
                }
                let persisted = sessions::create_session(db, session, clock)?;
                messages::save_message(db, &context_message.info, None, clock)?;
                for part in &context_message.parts {
                    messages::save_part(db, part, None, clock)?;
                }
                session_entries::save_session_entry(db, provenance)?;
                Ok(persisted)
            })
        })
    }

    /// Compare-and-set of a shared context import's status; `false` when it did not match.
    pub fn transition_shared_context_import(
        &self,
        input: &SharedContextImportTransition,
    ) -> Result<bool, StorageError> {
        self.throw_before_write()?;
        self.with_db(|db, clock| {
            db.exec("begin immediate")?;
            let outcome = (|| -> Result<bool, StorageError> {
                let entry = session_entries::session_entries(
                    db,
                    &input.session_id,
                    Some("v4/shared_context_import"),
                )?
                .into_iter()
                .find(|candidate| {
                    candidate
                        .data
                        .as_object()
                        .and_then(|data| data.get("contextId"))
                        .and_then(Value::as_str)
                        == Some(input.context_id.as_str())
                });
                let Some(entry) = entry else {
                    return Ok(false);
                };
                let mut data = entry.data.as_object().cloned().unwrap_or_default();
                let expected = match &input.expected_status {
                    ExpectedSharedContextImportStatus::One(status) => vec![*status],
                    ExpectedSharedContextImportStatus::Any(statuses) => statuses.clone(),
                };
                let current = data.get("status").cloned().unwrap_or(Value::Null);
                if !expected
                    .iter()
                    .any(|status| to_value(status).ok().as_ref() == Some(&current))
                {
                    return Ok(false);
                }
                data.insert("status".to_string(), to_value(&input.status)?);
                if let Some(source_id) = input.source_id.as_ref().filter(|id| !id.is_empty()) {
                    data.insert("sourceId".to_string(), Value::from(source_id.clone()));
                }
                session_entries::save_session_entry(
                    db,
                    &SessionEntryInfo {
                        time: EntryTime {
                            created: entry.time.created,
                            updated: clock.wall_ms(),
                        },
                        data: Value::Object(data),
                        ..entry
                    },
                )?;
                let context_message =
                    messages::messages(db, &input.session_id)?
                        .into_iter()
                        .find(|message| {
                            to_value(&message.info).ok().and_then(|info| {
                                info.get("metadata")
                                    .and_then(|metadata| metadata.get("contextId"))
                                    .cloned()
                            }) == Some(Value::from(input.context_id.clone()))
                        });
                if let Some(context_message) = context_message {
                    let mut info = match to_value(&context_message.info)? {
                        Value::Object(info) => info,
                        _ => Map::new(),
                    };
                    let mut metadata = info
                        .get("metadata")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    metadata.insert("sharedContextStatus".to_string(), to_value(&input.status)?);
                    info.insert("metadata".to_string(), Value::Object(metadata));
                    let info: MessageInfo = serde_json::from_value(Value::Object(info))
                        .map_err(|error| StorageError::json(&error))?;
                    messages::save_message(db, &info, None, clock)?;
                }
                Ok(true)
            })();
            match outcome {
                Ok(true) => match db.exec("commit") {
                    Ok(()) => Ok(true),
                    Err(error) => {
                        db.exec("rollback")?;
                        Err(error.into())
                    }
                },
                Ok(false) => {
                    db.exec("rollback")?;
                    Ok(false)
                }
                Err(error) => {
                    db.exec("rollback")?;
                    Err(error)
                }
            }
        })
    }

    /// Updates a session.
    pub fn update_session(&self, input: &UpdateSessionInput) -> Result<SessionInfo, StorageError> {
        self.write(|db, clock| sessions::update_session(db, input, clock))
    }

    /// Writes the deletion time once (now when not given).
    pub fn soft_delete_session(
        &self,
        session_id: &SessionId,
        time_deleted: Option<i64>,
    ) -> Result<(), StorageError> {
        let time_deleted = time_deleted.unwrap_or_else(|| self.now());
        self.write(|db, _| sessions::soft_delete_session(db, session_id, time_deleted))
    }

    /// One session.
    pub fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, StorageError> {
        self.with_db(|db, _| sessions::get_session(db, session_id))
    }

    /// Sessions matching the filter.
    pub fn list_sessions(
        &self,
        input: &ListSessionsInput,
    ) -> Result<Vec<SessionInfo>, StorageError> {
        self.with_db(|db, _| sessions::list_sessions(db, input))
    }

    /// The messages of a session with their parts.
    pub fn messages(&self, session_id: &SessionId) -> Result<Vec<MessageWithParts>, StorageError> {
        self.with_db(|db, _| messages::messages(db, session_id))
    }

    /// The entries of a session.
    pub fn session_entries(
        &self,
        session_id: &SessionId,
        type_: Option<&str>,
    ) -> Result<Vec<SessionEntryInfo>, StorageError> {
        self.with_db(|db, _| session_entries::session_entries(db, session_id, type_))
    }

    /// The dynamic workflow engine's durable journal (`dwf_*` tables). The port is synchronous,
    /// so the store object itself is handed out, not a per-method forwarder.
    pub fn workflow_journal_store(&self) -> Arc<SqliteDwfJournalStore> {
        self.dwf_journal_store
            .get_or_init(|| create_dwf_journal_store(self.db.clone(), self.clock.clone()))
            .clone()
    }

    /// The applied migration ids.
    pub fn debug_migration_ids(&self) -> Result<Vec<String>, StorageError> {
        self.with_db(|db, _| debug::debug_migration_ids(db))
    }

    /// Row counts, optionally of one session.
    pub fn debug_counts(
        &self,
        session_id: Option<&SessionId>,
    ) -> Result<SessionStoreDebugCounts, StorageError> {
        self.with_db(|db, _| debug::debug_counts(db, session_id))
    }

    /// The project's permission mode (synchronous in the TypeScript too).
    pub fn get_project_permission_mode_sync(
        &self,
        project_id: &ProjectId,
    ) -> Result<Option<CollaborationMode>, StorageError> {
        self.with_db(|db, _| local_settings::get_project_permission_mode(db, project_id))
    }
}

impl SessionStorePort for SqliteSessionStore {
    fn local_setting_store(self: Arc<Self>) -> Option<Arc<dyn LocalSettingStorePort>> {
        Some(self)
    }

    fn input_history_store(self: Arc<Self>) -> Option<Arc<dyn InputHistoryStorePort>> {
        Some(self)
    }

    fn script_workflow_store(self: Arc<Self>) -> Option<Arc<dyn ScriptWorkflowStorePort>> {
        Some(self)
    }

    fn as_usage_store(&self) -> Option<&dyn UsageStorePort> {
        Some(self)
    }

    fn implements(&self, method: SessionStoreOptionalMethod) -> bool {
        let _ = method;
        true
    }

    fn create_session(&self, input: &CreateSessionInput) -> Result<SessionInfo, PortError> {
        Ok(SqliteSessionStore::create_session(self, input)?)
    }

    fn create_forked_session_with_metadata(
        &self,
        input: &CreateSessionInput,
        metadata: &ForkChildSessionMetadata,
    ) -> Result<SessionInfo, PortError> {
        Ok(SqliteSessionStore::create_forked_session_with_metadata(
            self, input, metadata,
        )?)
    }

    fn commit_fork_bundle(&self, bundle: &ForkCommitBundle) -> Result<SessionInfo, PortError> {
        Ok(SqliteSessionStore::commit_fork_bundle(self, bundle)?)
    }

    fn commit_shared_context_import_bundle(
        &self,
        bundle: &SharedContextImportCommitBundle,
    ) -> Result<SessionInfo, PortError> {
        Ok(SqliteSessionStore::commit_shared_context_import_bundle(
            self, bundle,
        )?)
    }

    fn transition_shared_context_import(
        &self,
        input: &SharedContextImportTransition,
    ) -> Result<bool, PortError> {
        Ok(SqliteSessionStore::transition_shared_context_import(
            self, input,
        )?)
    }

    fn update_session(&self, input: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
        Ok(SqliteSessionStore::update_session(self, input)?)
    }

    fn soft_delete_session(
        &self,
        session_id: &SessionId,
        time_deleted: Option<i64>,
    ) -> Result<(), PortError> {
        Ok(SqliteSessionStore::soft_delete_session(
            self,
            session_id,
            time_deleted,
        )?)
    }

    fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, PortError> {
        Ok(SqliteSessionStore::get_session(self, session_id)?)
    }

    fn list_sessions(&self, input: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
        Ok(SqliteSessionStore::list_sessions(self, input)?)
    }

    fn claim_legacy_session_workspace(
        &self,
        input: &ClaimLegacySessionWorkspaceInput,
    ) -> Result<i64, PortError> {
        Ok(self.write(|db, _| sessions::claim_legacy_session_workspace(db, input))?)
    }

    fn repair_legacy_remote_session_workspace(
        &self,
        input: &RepairLegacyRemoteSessionWorkspaceInput,
    ) -> Result<bool, PortError> {
        Ok(self.write(|db, _| sessions::repair_legacy_remote_session_workspace(db, input))?)
    }

    fn repair_remote_session_paths(
        &self,
        input: &RepairRemoteSessionPathsInput,
    ) -> Result<bool, PortError> {
        Ok(self.write(|db, _| sessions::repair_remote_session_paths(db, input))?)
    }

    fn save_message(
        &self,
        input: &MessageInfo,
        copy_from: Option<&CopyFrom>,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| messages::save_message(db, input, copy_from, clock))?)
    }

    fn remove_message(
        &self,
        session_id: &SessionId,
        message_id: &MessageId,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, _| messages::remove_message(db, session_id, message_id))?)
    }

    fn save_part(
        &self,
        input: &MessagePart,
        copy_from: Option<&CopyFrom>,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| messages::save_part(db, input, copy_from, clock))?)
    }

    fn remove_part(
        &self,
        session_id: &SessionId,
        message_id: &MessageId,
        part_id: &PartId,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, _| messages::remove_part(db, session_id, message_id, part_id))?)
    }

    fn message_with_parts(
        &self,
        session_id: &SessionId,
        message_id: &MessageId,
    ) -> Result<Option<MessageWithParts>, PortError> {
        Ok(self.with_db(|db, _| messages::message_with_parts(db, session_id, message_id))?)
    }

    fn messages(&self, session_id: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
        Ok(SqliteSessionStore::messages(self, session_id)?)
    }

    fn save_session_entry(&self, input: &SessionEntryInfo) -> Result<(), PortError> {
        Ok(self.write(|db, _| session_entries::save_session_entry(db, input))?)
    }

    fn session_entries(
        &self,
        session_id: &SessionId,
        type_: Option<&str>,
    ) -> Result<Vec<SessionEntryInfo>, PortError> {
        Ok(SqliteSessionStore::session_entries(
            self, session_id, type_,
        )?)
    }

    fn save_session_input(&self, input: &SaveSessionInputRecordInput) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            session_inputs::save_session_input(
                db,
                &input.id,
                &input.session_id,
                &input.kind,
                input.delivery,
                &input.payload,
                clock,
            )
        })?)
    }

    fn commit_permission_full_access(
        &self,
        input: &CommitPermissionFullAccessInput,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            permission_full_access::commit_permission_full_access(db, input, cancel, clock)
        })?)
    }

    fn update_session_inputs(
        &self,
        session_id: &SessionId,
        updates: &[SessionInputUpdate],
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            session_inputs::update_session_inputs(db, session_id, updates, clock)
        })?)
    }

    fn promote_session_input(
        &self,
        id: &str,
        session_id: &SessionId,
        message: &MessageInfo,
        parts: &[MessagePart],
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            session_inputs::promote_session_input(db, id, session_id, message, parts, clock)
        })?)
    }

    fn mark_session_input_promoted(
        &self,
        id: &str,
        session_id: &SessionId,
        promoted_message_id: &MessageId,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            session_inputs::mark_session_input_promoted(
                db,
                id,
                session_id,
                promoted_message_id,
                clock,
            )
        })?)
    }

    fn settle_session_input(
        &self,
        id: &str,
        session_id: &SessionId,
        status: SettledSessionInputStatus,
        reason: Option<&str>,
    ) -> Result<(), PortError> {
        Ok(self.write(|db, clock| {
            session_inputs::settle_session_input(db, id, session_id, status, reason, clock)
        })?)
    }

    fn list_session_inputs(
        &self,
        session_id: &SessionId,
        status: Option<SessionInputStatus>,
    ) -> Result<Vec<SessionInputRecord>, PortError> {
        Ok(self.with_db(|db, _| session_inputs::list_session_inputs(db, session_id, status))?)
    }

    fn get_session_input_by_id(&self, id: &str) -> Result<Option<SessionInputRecord>, PortError> {
        Ok(self.with_db(|db, _| session_inputs::get_session_input_by_id(db, id))?)
    }

    fn read_todos(&self, session_id: &SessionId) -> Result<Vec<TodoItem>, PortError> {
        Ok(self.with_db(|db, _| todos::read_todos(db, session_id))?)
    }

    fn update_todos(&self, session_id: &SessionId, todos: &[TodoItem]) -> Result<(), PortError> {
        Ok(self.write(|db, clock| todos::update_todos(db, session_id, todos, clock))?)
    }

    fn read_target(&self, session_id: &SessionId) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, _| read_session_target(db, session_id))?)
    }

    fn set_target(&self, input: &SetTargetInput) -> Result<SessionGoal, PortError> {
        let status = input.status.unwrap_or(GoalStatus::Active);
        Ok(self.with_db(|db, clock| set_session_target(db, input, status, clock))?)
    }

    fn clone_target_for_fork(
        &self,
        source: &SessionGoal,
        session_id: &SessionId,
        status: Option<GoalStatus>,
    ) -> Result<SessionGoal, PortError> {
        let status = status.unwrap_or(source.status);
        Ok(self.write(|db, clock| {
            clone_session_target_for_fork(db, source, session_id, status, clock)
        })?)
    }

    fn create_target(&self, input: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, clock| create_session_target(db, input, clock))?)
    }

    fn update_target_status(
        &self,
        session_id: &SessionId,
        status: GoalStatus,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, clock| update_session_target_status(db, session_id, status, clock))?)
    }

    fn start_target_run(
        &self,
        run: &TargetRunRef,
        started_at_ms: i64,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, _| start_session_target_run(db, run, started_at_ms))?)
    }

    fn heartbeat_target_run(
        &self,
        run: &TargetRunRef,
        seen_at_ms: i64,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, _| heartbeat_session_target_run(db, run, seen_at_ms))?)
    }

    fn finish_target_run(
        &self,
        input: &FinishTargetRunInput,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, _| finish_session_target_run(db, input))?)
    }

    fn recover_interrupted_target_run(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, _| recover_interrupted_session_target_run(db, session_id))?)
    }

    fn account_target_usage(
        &self,
        input: &AccountTargetUsageInput,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, clock| account_session_target_usage(db, input, clock))?)
    }

    fn update_target_summary_title(
        &self,
        session_id: &SessionId,
        target_id: &str,
        summary_title: &str,
    ) -> Result<Option<SessionGoal>, PortError> {
        Ok(self.with_db(|db, clock| {
            update_session_target_summary_title(db, session_id, target_id, summary_title, clock)
        })?)
    }

    fn clear_target(&self, session_id: &SessionId) -> Result<bool, PortError> {
        Ok(self.with_db(|db, clock| clear_session_target(db, session_id, clock))?)
    }

    fn get_project_permission(
        &self,
        project_id: &ProjectId,
    ) -> Result<Option<PermissionRuleset>, PortError> {
        Ok(self.with_db(|db, _| local_settings::get_project_permission(db, project_id))?)
    }

    fn save_project_permission(
        &self,
        project_id: &ProjectId,
        permission: &PermissionRuleset,
    ) -> Result<PermissionRuleset, PortError> {
        Ok(self.with_db(|db, clock| {
            local_settings::save_project_permission(db, project_id, permission, clock)
        })?)
    }

    fn set_revert(
        &self,
        session_id: &SessionId,
        revert: &SessionRevert,
        summary: Option<&RevertSummary>,
    ) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| sessions::set_revert(db, session_id, revert, summary, clock))?)
    }

    fn clear_revert(&self, session_id: &SessionId) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| sessions::clear_revert(db, session_id, clock))?)
    }
}

impl InputHistoryStorePort for SqliteSessionStore {
    fn record_input_history(
        &self,
        input: RecordInputHistoryInput,
    ) -> Result<Option<InputHistoryEntry>, PortError> {
        Ok(self.with_db(|db, clock| input_history::record_input_history(db, &input, clock))?)
    }

    fn recall_previous_input_history(
        &self,
        input: RecallPreviousInputHistoryInput,
    ) -> Result<Option<InputHistoryEntry>, PortError> {
        Ok(self.with_db(|db, _| input_history::recall_previous_input_history(db, &input))?)
    }
}

impl LocalSettingStorePort for SqliteSessionStore {
    fn get_project_permission_mode(
        &self,
        project_id: &ProjectId,
    ) -> Result<Option<CollaborationMode>, PortError> {
        Ok(self.get_project_permission_mode_sync(project_id)?)
    }

    fn save_project_permission_mode(
        &self,
        mode: CollaborationMode,
        project_id: &ProjectId,
    ) -> Result<CollaborationMode, PortError> {
        Ok(self.with_db(|db, clock| {
            local_settings::save_project_permission_mode(db, mode, project_id, clock)
        })?)
    }
}

impl UsageStorePort for SqliteSessionStore {
    fn record_model_usage(&self, input: &ModelUsageRecord) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| usage::record_model_usage(db, input, clock))?)
    }

    fn upsert_turn_usage(&self, input: &TurnUsageRecord) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| usage::upsert_turn_usage(db, input, clock))?)
    }

    fn upsert_tool_usage(&self, input: &ToolUsageRecord) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| usage::upsert_tool_usage(db, input, clock))?)
    }

    fn prune_usage(&self, before_time: Option<i64>) -> Result<(), PortError> {
        Ok(self.with_db(|db, clock| usage::prune_usage(db, before_time, clock))?)
    }

    fn query_app_usage(
        &self,
        input: &AppUsageQueryInput,
    ) -> Result<AppUsageQueryResult, PortError> {
        Ok(self.with_db(|db, _| usage::query_app_usage(db, input))?)
    }

    fn query_task_usage(
        &self,
        input: &TaskUsageQueryInput,
    ) -> Result<TaskUsageQueryResult, PortError> {
        Ok(self.with_db(|db, _| usage::query_task_usage(db, input))?)
    }
}

impl ScriptWorkflowStorePort for SqliteSessionStore {
    fn append_script_workflow_event(
        &self,
        input: AppendScriptWorkflowEventInput,
    ) -> Result<ScriptWorkflowEventRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_activities::append_script_workflow_event(db, &input, clock)
        })?)
    }

    fn create_script_workflow_activity(
        &self,
        input: CreateScriptWorkflowActivityInput,
    ) -> Result<ScriptWorkflowActivityRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_activities::create_script_workflow_activity(db, &input, clock)
        })?)
    }

    fn create_script_workflow_run(
        &self,
        input: CreateScriptWorkflowRunInput,
    ) -> Result<ScriptWorkflowRunRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_runs::create_script_workflow_run(db, &input, clock)
        })?)
    }

    fn create_session_task_link(
        &self,
        input: CreateSessionTaskLinkInput,
    ) -> Result<SessionTaskLinkRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_activities::create_session_task_link(db, &input, clock)
        })?)
    }

    fn find_cached_script_workflow_activity(
        &self,
        input: FindCachedScriptWorkflowActivityInput,
    ) -> Result<Option<ScriptWorkflowActivityRecord>, PortError> {
        Ok(self.with_db(|db, _| {
            script_workflow_activities::find_cached_script_workflow_activity(db, &input)
        })?)
    }

    fn get_script_workflow_run(
        &self,
        run_id: &str,
    ) -> Result<Option<ScriptWorkflowRunRecord>, PortError> {
        Ok(self.with_db(|db, _| script_workflow_runs::get_script_workflow_run(db, run_id))?)
    }

    fn list_script_workflow_activities(
        &self,
        input: ListScriptWorkflowActivitiesInput,
    ) -> Result<Vec<ScriptWorkflowActivityRecord>, PortError> {
        Ok(self.with_db(|db, _| {
            script_workflow_activities::list_script_workflow_activities(db, &input.run_id)
        })?)
    }

    fn list_script_workflow_events(
        &self,
        input: ListScriptWorkflowEventsInput,
    ) -> Result<Vec<ScriptWorkflowEventRecord>, PortError> {
        Ok(self.with_db(|db, _| {
            script_workflow_activities::list_script_workflow_events(db, &input.run_id, input.limit)
        })?)
    }

    fn list_script_workflow_runs(
        &self,
        input: Option<ListScriptWorkflowRunsInput>,
    ) -> Result<Vec<ScriptWorkflowRunRecord>, PortError> {
        Ok(self
            .with_db(|db, _| script_workflow_runs::list_script_workflow_runs(db, input.as_ref()))?)
    }

    fn upsert_script_workflow_definition(
        &self,
        input: UpsertScriptWorkflowDefinitionInput,
    ) -> Result<ScriptWorkflowDefinitionRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_runs::upsert_script_workflow_definition(db, &input, clock)
        })?)
    }

    fn update_script_workflow_activity(
        &self,
        input: UpdateScriptWorkflowActivityInput,
    ) -> Result<ScriptWorkflowActivityRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_activities::update_script_workflow_activity(db, &input, clock)
        })?)
    }

    fn update_script_workflow_run(
        &self,
        input: UpdateScriptWorkflowRunInput,
    ) -> Result<ScriptWorkflowRunRecord, PortError> {
        Ok(self.with_db(|db, clock| {
            script_workflow_runs::update_script_workflow_run(db, &input, clock)
        })?)
    }
}

/// The error object of a failed directory creation (`code` from the OS error).
fn io_error_value(error: &std::io::Error) -> Value {
    let mut map = Map::new();
    map.insert("name".into(), Value::from("Error"));
    map.insert("message".into(), Value::from(error.to_string()));
    if let Some(code) = zc_libs::fsx::io_error_code(error) {
        map.insert("code".into(), Value::from(code));
    }
    Value::Object(map)
}

/// Opens the store with the default migration options.
pub fn create_sqlite_session_store(
    options: &SqliteSessionStoreOptions,
) -> Result<SqliteSessionStore, StorageError> {
    SqliteSessionStore::open(options, None)
}

/// Opens the store for startup with the default migration options.
pub fn open_startup_sqlite_session_store(
    options: &SqliteSessionStoreOptions,
) -> Result<SqliteSessionStore, StorageError> {
    SqliteSessionStore::open(options, None)
}

/// On-disk compatibility with the database the TypeScript program wrote
/// (`ref/home/.zcodium/cli/db/db.sqlite`): the reference file is only ever copied, every test
/// works on a copy beside the test executable.
#[cfg(test)]
mod reference_tests {
    use std::path::PathBuf;

    use super::super::codecs::{decode_stored_message, decode_stored_part};
    use super::super::json::parse_json;
    use super::super::repositories::messages::{message_storage_data, part_storage_data};
    use super::super::rows::SqlValue;
    use super::*;

    /// The database the reference build wrote; it lives beside the repository, not in it.
    const REFERENCE_DB: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../ref/home/",
        zc_shared::original_data_root_dir_name!(),
        "/cli/db/db.sqlite"
    );

    /// A fresh scratch directory beside the test executable (never `/tmp`).
    pub(super) fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable lives in a directory")
            .join(format!("a1-scratch-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    /// A copy of the reference database (`cli/db/db.sqlite` under the scratch directory).
    fn reference_copy(name: &str) -> Option<String> {
        // A public clone has no reference tree: the caller skips its comparison, except when
        // `ZC_REF_REQUIRED` is set, where a missing tree fails.
        if let Err(error) = std::fs::metadata(REFERENCE_DB) {
            assert!(
                std::env::var_os("ZC_REF_REQUIRED").is_none(),
                "ZC_REF_REQUIRED is set and the reference database is missing: {REFERENCE_DB}: {error}"
            );
            eprintln!("skipped: no reference tree ({REFERENCE_DB}: {error})");
            return None;
        }
        let dir = scratch(name).join("cli").join("db");
        std::fs::create_dir_all(&dir).expect("copy directory");
        let target = dir.join("db.sqlite");
        std::fs::copy(REFERENCE_DB, &target).expect("the reference database is readable");
        Some(target.to_string_lossy().into_owned())
    }

    fn rows_as_text(path: &str, sql: &str) -> Vec<String> {
        let db = SqliteDb::open(path, 0, true).expect("read-only open");
        db.all(sql, &[])
            .expect("query")
            .iter()
            .map(|row| {
                row.columns()
                    .iter()
                    .map(|(name, value)| match value {
                        SqlValue::Null => format!("{name}=NULL"),
                        SqlValue::Integer(value) => format!("{name}={value}"),
                        SqlValue::Real(value) => format!("{name}={value}"),
                        SqlValue::Text(text) => format!("{name}={text}"),
                        SqlValue::Blob(bytes) => format!("{name}=<{} bytes>", bytes.len()),
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .collect()
    }

    const SCHEMA_SQL: &str = "SELECT type, name, tbl_name, sql FROM sqlite_master";
    const LEDGER_SQL: &str =
        "SELECT id, checksum, app_version FROM schema_migration ORDER BY rowid";

    fn open_store(path: &str) -> SqliteSessionStore {
        SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(path.to_string()),
                ..Default::default()
            },
            None,
        )
        .expect("the store opens")
    }

    /// Test 1: a fresh database created by the port has the reference schema and ledger.
    #[test]
    fn fresh_database_schema_equals_the_reference() {
        let fresh = scratch("fresh").join("cli").join("db").join("db.sqlite");
        let fresh = fresh.to_string_lossy().into_owned();
        let phases = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = phases.clone();
        let store = SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(fresh.clone()),
                ..Default::default()
            },
            Some(&AsyncSqliteMigrationOptions {
                on_progress: Some(Arc::new(move |progress| {
                    seen.lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push(progress.phase);
                    Ok(())
                })),
                ..Default::default()
            }),
        )
        .expect("fresh database opens");
        assert_eq!(store.migration_result.applied.len(), 24);
        store.close().expect("close");
        if let Some(reference) = reference_copy("reference-schema") {
            assert_eq!(
                rows_as_text(&fresh, SCHEMA_SQL),
                rows_as_text(&reference, SCHEMA_SQL)
            );
            assert_eq!(
                rows_as_text(&fresh, LEDGER_SQL),
                rows_as_text(&reference, LEDGER_SQL)
            );
        }
        let phases = phases.lock().unwrap_or_else(|p| p.into_inner()).clone();
        use super::super::migration_runner::SqliteMigrationPhase as P;
        assert_eq!(phases.first(), Some(&P::Checking));
        assert_eq!(
            phases
                .iter()
                .filter(|phase| **phase == P::Migrating)
                .count(),
            24
        );
        assert_eq!(phases.last(), Some(&P::Ready));
        // A second open finds nothing to do.
        let again = open_store(&fresh);
        assert!(again.migration_result.applied.is_empty());
    }

    /// Test 2: the reference database opens without a change and decodes into the contracts
    /// shapes; re-saving what was read gives the text the TypeScript transformation gives.
    #[test]
    fn reference_database_reads_back_without_changes() {
        let Some(path) = reference_copy("reference-read") else {
            return;
        };
        let schema_before = rows_as_text(&path, SCHEMA_SQL);
        let ledger_before = rows_as_text(&path, "SELECT * FROM schema_migration ORDER BY rowid");
        let store = open_store(&path);
        assert!(
            store.migration_result.applied.is_empty(),
            "{:?}",
            store.migration_result
        );
        let sessions = store
            .list_sessions(&ListSessionsInput::default())
            .expect("sessions decode");
        assert_eq!(sessions.len(), 1);
        let session = &sessions[0];
        let messages = store.messages(&session.id).expect("messages decode");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages.iter().map(|m| m.parts.len()).sum::<usize>(), 5);
        let entries = store
            .session_entries(&session.id, None)
            .expect("entries decode");
        assert_eq!(entries.len(), 3);
        let usage = UsageStorePort::query_task_usage(
            &store,
            &TaskUsageQueryInput {
                session_id: session.id.clone(),
            },
        )
        .expect("usage");
        assert_eq!(usage.model_request_count, 1);
        let history = InputHistoryStorePort::recall_previous_input_history(
            &store,
            RecallPreviousInputHistoryInput {
                project_id: session.project_id.clone(),
                skip: None,
            },
        )
        .expect("history");
        assert!(history.is_some());
        store.close().expect("close");
        assert_eq!(rows_as_text(&path, SCHEMA_SQL), schema_before);
        assert_eq!(
            rows_as_text(&path, "SELECT * FROM schema_migration ORDER BY rowid"),
            ledger_before
        );

        // The JavaScript-semantics text of every message and part: decode the stored object,
        // assign the ids, then apply the save transformation, all on JSON objects.
        let db = SqliteDb::open(&path, 0, true).expect("read-only open");
        let mut mismatches = Vec::new();
        // Key order only: the typed `UserMessageInfo` (zc-contracts) writes its fields in
        // declaration order, while the TypeScript writers of the reference database put them in
        // two different orders; values are equal (see lanes/a1/REQUESTS.md).
        let mut order_only = Vec::new();
        for message in &messages {
            let row = db
                .get(
                    "select data from message where id = ?",
                    &[SqlValue::Text(message.info.id().clone())],
                )
                .expect("row")
                .expect("present");
            let stored = row.text("data").expect("text");
            let mut js = decode_stored_message(parse_json(&stored).expect("json"));
            js.insert("id".into(), Value::from(message.info.id().clone()));
            js.insert(
                "sessionID".into(),
                Value::from(message.info.session_id().clone()),
            );
            let js_text = zc_json::stringify::to_string(&Value::Object(message_storage_data(js)));
            let typed = match serde_json::to_value(&message.info).expect("serializes") {
                Value::Object(object) => object,
                _ => Map::new(),
            };
            let rust_text =
                zc_json::stringify::to_string(&Value::Object(message_storage_data(typed)));
            if js_text != rust_text {
                let same_values =
                    parse_json(&js_text).expect("json") == parse_json(&rust_text).expect("json");
                if same_values && message.info.role() == "user" {
                    order_only.push(message.info.id().clone());
                } else {
                    mismatches.push(format!(
                        "message {}:\n  js:   {js_text}\n  rust: {rust_text}",
                        message.info.id()
                    ));
                }
            }
            for part in &message.parts {
                let row = db
                    .get(
                        "select data from part where id = ?",
                        &[SqlValue::Text(part.ids().0.clone())],
                    )
                    .expect("row")
                    .expect("present");
                let stored = row.text("data").expect("text");
                let mut js = decode_stored_part(parse_json(&stored).expect("json"));
                let (id, session_id, message_id) = part.ids();
                js.insert("id".into(), Value::from(id.clone()));
                js.insert("sessionID".into(), Value::from(session_id.clone()));
                js.insert("messageID".into(), Value::from(message_id.clone()));
                let js_text = zc_json::stringify::to_string(&Value::Object(part_storage_data(js)));
                let typed = match serde_json::to_value(part).expect("serializes") {
                    Value::Object(object) => object,
                    _ => Map::new(),
                };
                let rust_text =
                    zc_json::stringify::to_string(&Value::Object(part_storage_data(typed)));
                if js_text != rust_text {
                    mismatches.push(format!(
                        "part {id}:\n  js:   {js_text}\n  rust: {rust_text}"
                    ));
                }
                // A part without legacy members stores exactly what was read.
                if js_text != stored
                    && part.type_str() != "timeline"
                    && part.type_str() != "subtask"
                {
                    mismatches.push(format!("part {id} does not re-save as stored:\n  stored: {stored}\n  js:     {js_text}"));
                }
            }
        }
        for entry in &entries {
            let row = db
                .get(
                    "select data from session_entry where id = ?",
                    &[SqlValue::Text(entry.id.clone())],
                )
                .expect("row")
                .expect("present");
            let stored = row.text("data").expect("text");
            let resaved = if entry.type_ == "runtime/model_selection" {
                let mut wrapper = Map::new();
                wrapper.insert("modelSelection".into(), entry.data.clone());
                zc_json::stringify::to_string(&Value::Object(wrapper))
            } else {
                zc_json::stringify::to_string(&entry.data)
            };
            if resaved != stored {
                mismatches.push(format!(
                    "entry {}:\n  stored: {stored}\n  rust:   {resaved}",
                    entry.id
                ));
            }
        }
        assert!(
            mismatches.is_empty(),
            "re-serialisation differs:\n{}",
            mismatches.join("\n")
        );
        // Measured: both user messages differ in key order only; the assistant message, every
        // part and every entry re-save byte for byte.
        assert_eq!(order_only.len(), 2, "{order_only:?}");
    }
}

/// Test 3: round trips through every store method on fresh databases, two connections on one
/// file, the lock wait.
#[cfg(test)]
mod round_trip_tests {
    use std::time::Duration;

    use serde::de::DeserializeOwned;
    use serde_json::json;
    use zc_dwf::{
        ActorRecord, Caps, GetNodeOptions, JournalStorePort, ListActorsOptions, ListEventsOptions,
        ListFilter, ListNodesOptions, NodeKind, NodeRecord, NodeRecordStatus, ReportItems,
        RunEvent, RunRecord, RunSettlementRecord, RunStatus, RunStopReason,
    };
    use zc_rt::FakeClock;

    use super::super::repositories::dwf_journal::{DwfListRunsQuery, DwfRunIntrospectionQueries};
    use super::super::repositories::dwf_journal_artifacts::DwfArtifactItemsQuery;
    use super::super::repositories::dwf_journal_pages::DwfEventPageQuery;
    use super::super::rows::SqlValue;
    use super::reference_tests::scratch;
    use super::*;

    const T0: i64 = 1_795_000_000_000;

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("the fixture matches the contracts shape")
    }

    fn fresh_store(name: &str, clock: &FakeClock) -> (SqliteSessionStore, String) {
        let path = scratch(name)
            .join("db.sqlite")
            .to_string_lossy()
            .into_owned();
        let store = SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(path.clone()),
                clock: Some(Arc::new(clock.clone())),
                ..Default::default()
            },
            None,
        )
        .expect("fresh store");
        (store, path)
    }

    fn session_input(id: &str) -> CreateSessionInput {
        typed(json!({
            "id": id, "projectID": "proj_1", "slug": "s", "directory": "/w", "title": "T",
            "version": "0.1.0", "permission": {"allow": [{"toolName": "Read"}]}, "time": {"created": T0}
        }))
    }

    fn user_message(id: &str, session: &str, created: i64) -> MessageInfo {
        typed(json!({
            "id": id, "sessionID": session, "role": "user", "time": {"created": created},
            "agent": "build",
            "modelSelection": {"providerId": "p", "modelId": "m", "options": {"reasoningLevel": "high"}}
        }))
    }

    fn assistant_message(id: &str, session: &str, parent: &str) -> MessageInfo {
        typed(json!({
            "id": id, "sessionID": session, "role": "assistant",
            "time": {"created": T0 + 2, "completed": T0 + 3}, "parentID": parent,
            "mode": "build", "agent": "build", "path": {"cwd": "/w", "root": "/w"}, "cost": 0.5,
            "tokens": {"input": 1, "output": 2, "reasoning": 0, "cache": {"read": 0, "write": 0}}
        }))
    }

    fn text_part(id: &str, session: &str, message: &str, start: i64) -> MessagePart {
        typed(json!({
            "id": id, "sessionID": session, "messageID": message, "type": "text", "text": "hi",
            "time": {"start": start}
        }))
    }

    fn stored_text(path: &str, sql: &str, id: &str) -> String {
        let db = SqliteDb::open(path, 0, true).expect("read-only");
        db.get(sql, &[SqlValue::Text(id.to_string())])
            .expect("query")
            .expect("row")
            .text("data")
            .expect("text")
    }

    #[test]
    fn sessions_messages_parts_and_entries_round_trip() {
        let clock = FakeClock::new(T0);
        let (store, path) = fresh_store("sessions", &clock);
        let created = store
            .create_session(&session_input("ses_1"))
            .expect("create");
        assert_eq!(created.time.created, T0);
        assert_eq!(
            created.title_source,
            Some(zc_contracts::interfaces::session_store_port::SessionTitleSource::FirstInput)
        );
        assert_eq!(
            created
                .permission
                .as_ref()
                .and_then(|p| p.allow.as_ref())
                .map(Vec::len),
            Some(1)
        );
        store
            .create_session(&session_input("ses_2"))
            .expect("create second");

        clock.advance(Duration::from_millis(10));
        let updated = store
            .update_session(&typed(
                json!({"id": "ses_1", "title": "Renamed", "timeUpdated": T0 + 50}),
            ))
            .expect("update");
        assert_eq!(updated.title, "Renamed");
        assert_eq!(updated.time.updated, T0 + 50);
        assert_eq!(updated.time.title_updated, Some(T0 + 10));
        // The title guard refuses a write whose expected sources do not match.
        let guarded = store
            .update_session(&typed(
                json!({"id": "ses_1", "title": "X", "expectedTitleSources": ["custom"]}),
            ))
            .expect("guarded update");
        assert_eq!(guarded.title, "Renamed");

        let listed = store
            .list_sessions(&ListSessionsInput::default())
            .expect("list");
        assert_eq!(
            listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["ses_1", "ses_2"]
        );
        let limited = store
            .list_sessions(&typed(json!({"limit": 1, "workspaceID": null})))
            .expect("list");
        assert_eq!(limited.len(), 1);

        // Messages: the user message stores the legacy `model` object; reads drop it again.
        let user = user_message("msg_1", "ses_1", T0 + 1);
        SessionStorePort::save_message(&store, &user, None).expect("save user");
        let data = stored_text(&path, "select data from message where id = ?", "msg_1");
        assert!(
            data.ends_with(r#""model":{"providerID":"p","modelID":"m","variant":"high"}}"#),
            "{data}"
        );
        assert!(!data.contains("\"id\""), "{data}");
        let assistant = assistant_message("msg_2", "ses_1", "msg_1");
        SessionStorePort::save_message(&store, &assistant, None).expect("save assistant");
        SessionStorePort::save_part(&store, &text_part("prt_1", "ses_1", "msg_1", T0 + 1), None)
            .expect("part");
        SessionStorePort::save_part(&store, &text_part("prt_2", "ses_1", "msg_2", T0 + 2), None)
            .expect("part");
        let messages = store.messages(&"ses_1".to_string()).expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].info, user);
        assert_eq!(messages[1].info, assistant);
        assert_eq!(messages[0].parts.len(), 1);
        // The assistant's completion time is its activity time.
        assert_eq!(
            store
                .get_session(&"ses_1".to_string())
                .expect("get")
                .expect("present")
                .time
                .updated,
            T0 + 50
        );
        let one = SessionStorePort::message_with_parts(
            &store,
            &"ses_1".to_string(),
            &"msg_2".to_string(),
        )
        .expect("one")
        .expect("present");
        assert_eq!(one.parts.len(), 1);
        // Re-saving keeps the sequence.
        SessionStorePort::save_message(&store, &user, None).expect("resave");
        let sequences = rows(&path, "select sequence from message order by sequence");
        assert_eq!(sequences, vec!["sequence=0", "sequence=1"]);
        // A copy carries the source's legacy members.
        let copy = user_message("msg_3", "ses_2", T0 + 4);
        SessionStorePort::save_message(
            &store,
            &copy,
            Some(&CopyFrom {
                session_id: "ses_1".into(),
                id: "msg_1".into(),
            }),
        )
        .expect("copy");
        assert!(
            stored_text(&path, "select data from message where id = ?", "msg_3")
                .contains(r#""model":{"providerID":"p""#)
        );
        let missing = SessionStorePort::save_message(
            &store,
            &copy,
            Some(&CopyFrom {
                session_id: "ses_1".into(),
                id: "nope".into(),
            }),
        )
        .expect_err("missing source");
        assert!(
            matches!(&missing, PortError::Failed { name, message } if name == "Error" && message == "Storage copy source missing: message/nope"),
            "{missing:?}"
        );
        SessionStorePort::remove_part(
            &store,
            &"ses_1".to_string(),
            &"msg_1".to_string(),
            &"prt_1".to_string(),
        )
        .expect("remove part");
        SessionStorePort::remove_message(&store, &"ses_1".to_string(), &"msg_2".to_string())
            .expect("remove");
        let messages = store.messages(&"ses_1".to_string()).expect("messages");
        assert_eq!(messages.len(), 1);
        assert!(messages[0].parts.is_empty());
        assert_eq!(
            rows(
                &path,
                "select count(*) as n from part where message_id = 'msg_2'"
            ),
            vec!["n=0"],
            "cascade"
        );

        // Entries: the model selection is wrapped on disk and unwrapped on read.
        let entry: SessionEntryInfo = typed(json!({
            "id": "e1", "sessionID": "ses_1", "type": "runtime/model_selection",
            "time": {"created": T0, "updated": T0 + 60},
            "data": {"providerId": "p", "modelId": "m"}
        }));
        SessionStorePort::save_session_entry(&store, &entry).expect("entry");
        assert_eq!(
            stored_text(&path, "select data from session_entry where id = ?", "e1"),
            r#"{"modelSelection":{"providerId":"p","modelId":"m"}}"#
        );
        let entries = store
            .session_entries(&"ses_1".to_string(), Some("runtime/model_selection"))
            .expect("entries");
        assert_eq!(entries[0].data, json!({"providerId": "p", "modelId": "m"}));
        assert_eq!(
            store
                .get_session(&"ses_1".to_string())
                .expect("get")
                .expect("present")
                .time
                .updated,
            T0 + 60
        );
        let quiet: SessionEntryInfo = typed(json!({
            "id": "e2", "sessionID": "ses_1", "type": "x", "touchSession": false,
            "time": {"created": T0, "updated": T0 + 999}, "data": {"a": 1}
        }));
        SessionStorePort::save_session_entry(&store, &quiet).expect("entry");
        assert_eq!(
            store
                .get_session(&"ses_1".to_string())
                .expect("get")
                .expect("present")
                .time
                .updated,
            T0 + 60
        );
        let null_data: SessionEntryInfo = typed(json!({
            "id": "e3", "sessionID": "ses_1", "type": "x", "time": {"created": T0, "updated": T0}, "data": null
        }));
        assert!(SessionStorePort::save_session_entry(&store, &null_data).is_err());

        // Todos.
        let todos: Vec<TodoItem> = typed(json!([
            {"content": "a", "status": "pending", "priority": "high"},
            {"content": "b", "status": "completed", "priority": "low"}
        ]));
        SessionStorePort::update_todos(&store, &"ses_1".to_string(), &todos).expect("todos");
        assert_eq!(
            SessionStorePort::read_todos(&store, &"ses_1".to_string()).expect("read"),
            todos
        );

        // Revert, soft delete, legacy workspace claims.
        let revert: SessionRevert = typed(json!({"messageID": "msg_1"}));
        SessionStorePort::set_revert(
            &store,
            &"ses_1".to_string(),
            &revert,
            Some(&RevertSummary {
                additions: 1,
                deletions: 2,
                files: 3,
                diffs: None,
            }),
        )
        .expect("revert");
        let reverted = store
            .get_session(&"ses_1".to_string())
            .expect("get")
            .expect("present");
        assert_eq!(reverted.revert, Some(revert));
        assert_eq!(reverted.summary_files, Some(3));
        SessionStorePort::clear_revert(&store, &"ses_1".to_string()).expect("clear");
        let cleared = store
            .get_session(&"ses_1".to_string())
            .expect("get")
            .expect("present");
        assert_eq!((cleared.revert, cleared.summary_files), (None, None));
        let claimed = SessionStorePort::claim_legacy_session_workspace(
            &store,
            &typed(
                json!({"sessionIDs": ["ses_2", "ses_2"], "directory": "/w", "workspaceID": "ws_1"}),
            ),
        )
        .expect("claim");
        assert_eq!(claimed, 1);
        let repaired = SessionStorePort::repair_remote_session_paths(
            &store,
            &typed(json!({
                "sessionID": "ses_2", "workspaceID": "ws_1", "expectedDirectory": "/w",
                "expectedPath": null, "directory": "/w2", "path": "sub", "timeUpdated": T0
            })),
        )
        .expect("repair");
        assert!(repaired);
        store
            .soft_delete_session(&"ses_2".to_string(), Some(T0 + 5))
            .expect("soft delete");
        store
            .soft_delete_session(&"ses_2".to_string(), Some(T0 + 9))
            .expect("idempotent");
        assert_eq!(
            store
                .list_sessions(&ListSessionsInput::default())
                .expect("list")
                .len(),
            1
        );
        assert_eq!(
            store
                .get_session(&"ses_2".to_string())
                .expect("get")
                .expect("kept")
                .time
                .deleted,
            Some(T0 + 5)
        );
        let counts = store
            .debug_counts(Some(&"ses_1".to_string()))
            .expect("counts");
        assert_eq!((counts.sessions, counts.messages, counts.todos), (1, 1, 2));
        assert_eq!(store.debug_migration_ids().expect("ids").len(), 24);
    }

    fn rows(path: &str, sql: &str) -> Vec<String> {
        let db = SqliteDb::open(path, 0, true).expect("read-only");
        db.all(sql, &[])
            .expect("query")
            .iter()
            .map(|row| {
                row.columns()
                    .iter()
                    .map(|(name, value)| match value {
                        SqlValue::Integer(value) => format!("{name}={value}"),
                        SqlValue::Text(text) => format!("{name}={text}"),
                        other => format!("{name}={other:?}"),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    #[test]
    fn inputs_targets_usage_history_and_settings_round_trip() {
        let clock = FakeClock::new(T0);
        let (store, _path) = fresh_store("ledger", &clock);
        store
            .create_session(&session_input("ses_1"))
            .expect("create");
        let sid = "ses_1".to_string();

        // Session input ledger.
        let save = |id: &str| -> SaveSessionInputRecordInput {
            typed(
                json!({"id": id, "sessionID": "ses_1", "kind": "prompt", "delivery": "queue",
                "payload": {"text": "hello", "intent": {"queuePosition": 0}}}),
            )
        };
        SessionStorePort::save_session_input(&store, &save("q1")).expect("admit");
        SessionStorePort::save_session_input(&store, &save("q2")).expect("admit");
        SessionStorePort::save_session_input(&store, &save("q1")).expect("idempotent");
        let listed = SessionStorePort::list_session_inputs(&store, &sid, None).expect("list");
        assert_eq!(
            listed
                .iter()
                .map(|r| (r.id.as_str(), r.admitted_sequence))
                .collect::<Vec<_>>(),
            vec![("q1", 0), ("q2", 1)]
        );
        SessionStorePort::update_session_inputs(
            &store,
            &sid,
            &[typed(
                json!({"id": "q2", "text": "edited", "queuePosition": 5}),
            )],
        )
        .expect("update");
        let q2 = SessionStorePort::get_session_input_by_id(&store, "q2")
            .expect("get")
            .expect("present");
        assert_eq!(q2.payload.text, "edited");
        assert_eq!(q2.payload.extra["intent"], json!({"queuePosition": 5}));
        SessionStorePort::promote_session_input(
            &store,
            "q1",
            &sid,
            &user_message("msg_q1", "ses_1", T0),
            &[],
        )
        .expect("promote");
        let q1 = SessionStorePort::get_session_input_by_id(&store, "q1")
            .expect("get")
            .expect("present");
        assert_eq!(q1.status, SessionInputStatus::Promoted);
        assert_eq!(q1.promoted_message_id.as_deref(), Some("msg_q1"));
        assert_eq!(store.messages(&sid).expect("messages").len(), 1);
        SessionStorePort::settle_session_input(
            &store,
            "q1",
            &sid,
            SettledSessionInputStatus::Discarded,
            None,
        )
        .expect("late settle");
        assert_eq!(
            SessionStorePort::get_session_input_by_id(&store, "q1")
                .expect("get")
                .expect("present")
                .status,
            SessionInputStatus::Promoted,
            "a late discard does not move a promoted input back"
        );
        SessionStorePort::settle_session_input(
            &store,
            "q2",
            &sid,
            SettledSessionInputStatus::Cancelled,
            Some("user_removed"),
        )
        .expect("settle");
        let cancelled = SessionStorePort::list_session_inputs(
            &store,
            &sid,
            Some(SessionInputStatus::Cancelled),
        )
        .expect("list");
        assert_eq!(cancelled[0].status_reason.as_deref(), Some("user_removed"));

        // Goals.
        let goal = SessionStorePort::set_target(
            &store,
            &SetTargetInput {
                objective: "ship".into(),
                session_id: sid.clone(),
                status: None,
                token_budget: zc_json::Maybe::Value(100),
            },
        )
        .expect("set");
        assert!(goal.target_id.starts_with("target_"));
        assert!(
            SessionStorePort::create_target(
                &store,
                &CreateTargetInput {
                    objective: "x".into(),
                    session_id: sid.clone(),
                    token_budget: zc_json::Maybe::Absent
                },
            )
            .expect("create")
            .is_none()
        );
        let run = TargetRunRef {
            session_id: sid.clone(),
            target_id: goal.target_id.clone(),
            input_id: "in_1".into(),
        };
        SessionStorePort::start_target_run(&store, &run, T0 + 1_000)
            .expect("start")
            .expect("goal");
        SessionStorePort::heartbeat_target_run(&store, &run, T0 + 2_500)
            .expect("beat")
            .expect("goal");
        let finished = SessionStorePort::finish_target_run(
            &store,
            &FinishTargetRunInput {
                run: run.clone(),
                ended_at_ms: T0 + 3_001,
                status: None,
                tokens_used_delta: Some(120),
            },
        )
        .expect("finish")
        .expect("goal");
        assert_eq!((finished.tokens_used, finished.time_used_seconds), (120, 3));
        assert_eq!(finished.status, GoalStatus::BudgetLimited);
        let titled =
            SessionStorePort::update_target_summary_title(&store, &sid, &goal.target_id, "Ship it")
                .expect("title")
                .expect("goal");
        assert_eq!(titled.summary_title.as_deref(), Some("Ship it"));
        let accounted = SessionStorePort::account_target_usage(
            &store,
            &AccountTargetUsageInput {
                session_id: sid.clone(),
                target_id: goal.target_id.clone(),
                tokens_used_delta: None,
                time_used_seconds_delta: Some(7),
            },
        )
        .expect("account")
        .expect("goal");
        assert_eq!(accounted.time_used_seconds, 10);
        let resumed = SessionStorePort::update_target_status(&store, &sid, GoalStatus::Active)
            .expect("status")
            .expect("goal");
        SessionStorePort::start_target_run(
            &store,
            &TargetRunRef {
                input_id: "in_2".into(),
                ..run.clone()
            },
            T0 + 10_000,
        )
        .expect("start");
        let recovered = SessionStorePort::recover_interrupted_target_run(&store, &sid)
            .expect("recover")
            .expect("goal");
        assert_eq!(recovered.status, GoalStatus::Paused);
        assert_eq!(recovered.time_used_seconds, resumed.time_used_seconds);
        assert!(SessionStorePort::clear_target(&store, &sid).expect("clear"));
        assert!(
            SessionStorePort::read_target(&store, &sid)
                .expect("read")
                .is_none()
        );

        // Usage.
        clock.advance(Duration::from_millis(1));
        UsageStorePort::record_model_usage(&store, &typed(json!({
            "id": "mu_1", "logicalRequestId": "lr_1", "sessionID": "ses_1", "querySource": "main_turn",
            "providerId": "p", "modelId": "m", "status": "completed", "startedAt": T0,
            "inputTokens": 100, "outputTokens": 10, "timeToFirstTokenMs": 30
        })))
        .expect("model usage");
        UsageStorePort::record_model_usage(&store, &typed(json!({
            "id": "mu_2", "logicalRequestId": "lr_2", "sessionID": "ses_1", "querySource": "main_turn",
            "providerId": "p", "modelId": "m", "status": "error", "startedAt": T0 + 1,
            "inputTokens": 150, "outputTokens": 5
        })))
        .expect("model usage");
        UsageStorePort::upsert_turn_usage(&store, &typed(json!({
            "sessionID": "ses_1", "turnID": "turn_1", "status": "completed", "startedAt": T0, "durationMs": 400
        })))
        .expect("turn");
        UsageStorePort::upsert_tool_usage(
            &store,
            &typed(json!({
                "id": "tu_1", "sessionID": "ses_1", "toolCallID": "call_1", "toolName": "Read",
                "status": "completed", "startedAt": T0, "durationMs": 9
            })),
        )
        .expect("tool");
        UsageStorePort::upsert_tool_usage(
            &store,
            &typed(json!({
                "id": "tu_1", "sessionID": "ses_1", "toolCallID": "call_1", "toolName": "unknown",
                "status": "running", "startedAt": T0 + 5
            })),
        )
        .expect("late running");
        let task = UsageStorePort::query_task_usage(
            &store,
            &TaskUsageQueryInput {
                session_id: sid.clone(),
            },
        )
        .expect("task");
        assert_eq!(
            (task.input_tokens, task.total_tokens, task.model_error_count),
            (150, 165, 1)
        );
        assert_eq!(
            task.input_baseline_by_source,
            typed::<Map<String, Value>>(json!({"main_turn": 150}))
        );
        let app = UsageStorePort::query_app_usage(
            &store,
            &AppUsageQueryInput {
                since: T0 - 1,
                until: T0 + 10,
                tz_offset_ms: 0,
            },
        )
        .expect("app");
        assert_eq!(app.totals.model_request_count, 2);
        assert_eq!(app.totals.avg_time_to_first_token_ms, Some(30.0));
        assert_eq!(
            app.tools[0].tool_name, "Read",
            "an unknown tool name keeps the stored one"
        );
        assert_eq!(app.tool_totals.tool_call_count, 1);
        assert_eq!(app.turn_totals.avg_turn_duration_ms, Some(400.0));
        assert_eq!(app.days.len(), 1);
        UsageStorePort::prune_usage(&store, Some(T0 + 1)).expect("prune");
        assert_eq!(
            UsageStorePort::query_task_usage(
                &store,
                &TaskUsageQueryInput {
                    session_id: sid.clone()
                }
            )
            .expect("task")
            .model_request_count,
            1
        );

        // Input history.
        let record = |text: &str| -> RecordInputHistoryInput {
            typed(
                json!({"projectID": "proj_1", "text": text, "kind": "prompt",
                "attachments": [{"type": "image", "path": " /a.png ", "content": "data:x"}]}),
            )
        };
        let first = InputHistoryStorePort::record_input_history(&store, record("  hello "))
            .expect("record")
            .expect("kept");
        assert_eq!(first.text, "hello");
        assert_eq!(
            first
                .attachments
                .as_ref()
                .and_then(|a| a[0].path.clone())
                .as_deref(),
            Some("/a.png")
        );
        assert!(
            InputHistoryStorePort::record_input_history(&store, record("hello"))
                .expect("dedupe")
                .is_none()
        );
        assert!(
            InputHistoryStorePort::record_input_history(&store, record("  "))
                .expect("blank")
                .is_none()
        );
        let recalled = InputHistoryStorePort::recall_previous_input_history(
            &store,
            RecallPreviousInputHistoryInput {
                project_id: "proj_1".into(),
                skip: None,
            },
        )
        .expect("recall")
        .expect("present");
        assert_eq!(recalled, first);

        // Local settings.
        let ruleset: PermissionRuleset =
            typed(json!({"version": 1, "allow": [{"toolName": "Bash", "ruleContent": "ls"}]}));
        let saved =
            SessionStorePort::save_project_permission(&store, &"proj_1".to_string(), &ruleset)
                .expect("save");
        assert_eq!(saved, ruleset);
        assert_eq!(
            SessionStorePort::get_project_permission(&store, &"proj_1".to_string()).expect("get"),
            Some(ruleset)
        );
        assert_eq!(
            LocalSettingStorePort::get_project_permission_mode(&store, &"proj_1".to_string())
                .expect("mode"),
            None
        );
        LocalSettingStorePort::save_project_permission_mode(
            &store,
            CollaborationMode::Guarded,
            &"proj_1".to_string(),
        )
        .expect("save mode");
        assert_eq!(
            LocalSettingStorePort::get_project_permission_mode(&store, &"proj_1".to_string())
                .expect("mode"),
            Some(CollaborationMode::Guarded)
        );
    }

    #[test]
    fn fork_bundles_commit_atomically_and_idempotently() {
        let clock = FakeClock::new(T0);
        let (store, _path) = fresh_store("fork", &clock);
        store
            .create_session(&session_input("ses_parent"))
            .expect("parent");
        let bundle = |child: &str| -> ForkCommitBundle {
            typed(json!({
                "child": {"id": child, "projectID": "proj_1", "parentID": "ses_parent", "slug": "c",
                    "directory": "/w", "title": "Child", "version": "0.1.0", "taskType": "fork"},
                "messages": [{"info": {"id": "msg_c1", "sessionID": child, "role": "user",
                    "time": {"created": T0}, "agent": "build"},
                    "parts": [{"id": "prt_c1", "sessionID": child, "messageID": "msg_c1", "type": "text", "text": "q"}]}],
                "entries": [],
                "commandFact": {"parentSessionId": "ses_parent", "sourceCommandId": "cmd_1",
                    "ack": {"commandId": "cmd_1", "status": "accepted", "revisionAtDecision": 3,
                        "result": {"type": "forkAssistant", "sessionId": child}},
                    "metadata": {"kind": "fork"}}
            }))
        };
        let faulty = SqliteSessionStore {
            fork_commit_fault_at: Some(ForkCommitFaultStage::BeforeCommit),
            db: store.db.clone(),
            db_path: store.db_path.clone(),
            dwf_journal_store: OnceLock::new(),
            clock: store.clock.clone(),
            migration_result: store.migration_result.clone(),
        };
        let error = faulty
            .commit_fork_bundle(&bundle("ses_child"))
            .expect_err("injected");
        assert_eq!(error.message(), "injected fork commit fault: beforeCommit");
        assert!(
            store
                .get_session(&"ses_child".to_string())
                .expect("get")
                .is_none(),
            "rolled back"
        );
        let child = store
            .commit_fork_bundle(&bundle("ses_child"))
            .expect("commit");
        assert_eq!(child.parent_id.as_deref(), Some("ses_parent"));
        assert_eq!(
            store.messages(&"ses_child".to_string()).expect("messages")[0]
                .parts
                .len(),
            1
        );
        let again = store
            .commit_fork_bundle(&bundle("ses_child"))
            .expect("idempotent");
        assert_eq!(again.id, "ses_child");
        let facts = store
            .session_entries(&"ses_parent".to_string(), Some("v4/command_fact"))
            .expect("facts");
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].id, "v4_command_fact:child:ses_parent:cmd_1");
        assert_eq!(facts[0].data["ack"]["revisionAtDecision"], json!(3));
        let mut foreign = bundle("ses_other");
        foreign.messages[0].parts[0] = text_part("prt_x", "ses_parent", "msg_c1", T0);
        foreign.command_fact.source_command_id = "cmd_2".into();
        foreign.command_fact.ack.command_id = "cmd_2".into();
        let error = store
            .commit_fork_bundle(&foreign)
            .expect_err("not child-local");
        assert_eq!(error.message(), "Fork bundle part owner is not child-local");
    }

    /// The session store answers for its own store of the script workflows: what goes in through the
    /// answer is found by the store itself.
    #[test]
    fn the_sqlite_session_store_is_reachable_as_its_script_workflow_store() {
        let store = Arc::new(
            SqliteSessionStore::open(
                &SqliteSessionStoreOptions {
                    db_path: Some(":memory:".to_string()),
                    ..Default::default()
                },
                None,
            )
            .expect("the store opens"),
        );
        store
            .create_session(&session_input("ses_1"))
            .expect("session");
        let port: Arc<dyn SessionStorePort> = store.clone();
        let workflows = port
            .script_workflow_store()
            .expect("a store of script workflows");
        workflows
            .create_script_workflow_run(typed(json!({
                "id": "run_1", "name": "wf", "cwd": "/w", "scriptHash": "h", "args": null,
                "parentSessionId": "ses_1"
            })))
            .expect("run");
        let listed = ScriptWorkflowStorePort::list_script_workflow_runs(&*store, None);
        assert_eq!(listed.expect("list").len(), 1);
    }

    #[test]
    fn script_workflow_tables_round_trip() {
        let clock = FakeClock::new(T0);
        let (store, _path) = fresh_store("script", &clock);
        store
            .create_session(&session_input("ses_1"))
            .expect("session");
        let definition = ScriptWorkflowStorePort::upsert_script_workflow_definition(
            &store,
            typed(json!({
                "id": "def_1", "name": "wf", "source": "builtin", "scriptHash": "h",
                "meta": {"description": "d", "name": "wf", "phases": []}
            })),
        )
        .expect("definition");
        assert!(definition.enabled && !definition.trusted);
        let run = ScriptWorkflowStorePort::create_script_workflow_run(&store, typed(json!({
            "id": "run_1", "name": "wf", "cwd": "/w", "scriptHash": "h", "args": null, "parentSessionId": "ses_1"
        })))
        .expect("run");
        assert_eq!(
            run.args,
            zc_json::Maybe::Absent,
            "encodeJson(null) stores NULL"
        );
        let updated = ScriptWorkflowStorePort::update_script_workflow_run(
            &store,
            typed(json!({
                "id": "run_1", "status": "running", "currentPhase": "p1", "failure": {"code": "x"}
            })),
        )
        .expect("update");
        assert_eq!(updated.current_phase.as_deref(), Some("p1"));
        assert_eq!(updated.failure, zc_json::Maybe::Value(json!({"code": "x"})));
        let listed = ScriptWorkflowStorePort::list_script_workflow_runs(
            &store,
            Some(typed(json!({"statuses": ["running"]}))),
        )
        .expect("list");
        assert_eq!(listed.len(), 1);
        let activity = |id: &str| -> CreateScriptWorkflowActivityInput {
            typed(
                json!({"id": id, "runId": "run_1", "callIndex": 0, "callPath": "a/0", "inputHash": "ih", "type": "agent"}),
            )
        };
        let first =
            ScriptWorkflowStorePort::create_script_workflow_activity(&store, activity("act_1"))
                .expect("activity");
        let second =
            ScriptWorkflowStorePort::create_script_workflow_activity(&store, activity("act_2"))
                .expect("activity");
        assert_eq!((first.attempt, second.attempt), (1, 2));
        ScriptWorkflowStorePort::update_script_workflow_activity(
            &store,
            typed(json!({
                "id": "act_2", "status": "completed", "result": {"ok": true}
            })),
        )
        .expect("update activity");
        let cached = ScriptWorkflowStorePort::find_cached_script_workflow_activity(
            &store,
            typed(json!({"callPath": "a/0", "inputHash": "ih", "runId": "run_1"})),
        )
        .expect("find")
        .expect("cached");
        assert_eq!(cached.id, "act_2");
        for index in 0..3 {
            let event = ScriptWorkflowStorePort::append_script_workflow_event(&store, typed(json!({
                "id": format!("ev_{index}"), "runId": "run_1", "type": "log", "payload": {"i": index}
            })))
            .expect("event");
            assert_eq!(event.sequence, index + 1);
        }
        let tail = ScriptWorkflowStorePort::list_script_workflow_events(
            &store,
            typed(json!({"runId": "run_1", "limit": 2})),
        )
        .expect("events");
        assert_eq!(
            tail.iter().map(|e| e.sequence).collect::<Vec<_>>(),
            vec![2, 3]
        );
        let link = ScriptWorkflowStorePort::create_session_task_link(&store, typed(json!({
            "id": "link_1", "childSessionId": "ses_1", "path": "0", "role": "child", "status": "running"
        })))
        .expect("link");
        assert_eq!(link.depth, 0);
    }

    #[test]
    fn dwf_journal_round_trips() {
        let clock = FakeClock::new(T0);
        let (store, path) = fresh_store("journal", &clock);
        let journal = store.workflow_journal_store();
        let run: RunRecord = typed(json!({
            "runId": "run_1", "parentSessionId": "ses_x", "cwd": "/w", "name": "wf",
            "args": {"b": 1, "a": 2}, "caps": {"maxConcurrency": 4}, "spentTokens": 0, "status": "running"
        }));
        journal.create_run(&run).expect("create");
        let duplicate = journal.create_run(&run).expect_err("duplicate");
        assert_eq!(duplicate.message, "dwf journal: run already exists: run_1");
        assert_eq!(journal.get_run("run_1").expect("get"), Some(run.clone()));
        journal.update_run_usage("run_1", 42).expect("usage");
        journal
            .update_run_caps("run_1", Caps { max_concurrency: 2 })
            .expect("caps");
        journal
            .update_run_script("run_1", "text", "hash")
            .expect("script");
        assert_eq!(
            journal
                .update_run_usage("nope", 1)
                .expect_err("unknown")
                .message,
            "dwf journal: unknown run: nope"
        );
        journal
            .update_run_status(
                "run_1",
                RunStatus::Stopped,
                Some(&RunSettlementRecord {
                    stop_reason: Some(RunStopReason::Superseded),
                    superseded_by: Some("run_2".into()),
                    failure: None,
                    result: Some(Value::Null),
                }),
            )
            .expect("settle");
        let settled = journal.get_run("run_1").expect("get").expect("present");
        assert_eq!(settled.status, RunStatus::Stopped);
        assert_eq!(settled.superseded_by.as_deref(), Some("run_2"));
        assert_eq!(settled.result, Some(Value::Null), "a null result is kept");
        assert_eq!(
            (settled.spent_tokens, settled.caps.max_concurrency),
            (42, 2)
        );
        assert_eq!(
            rows(&path, "select args_json, status from dwf_run"),
            vec![r#"args_json={"b":1,"a":2} status=cancelled"#]
        );

        let actor: ActorRecord = typed(
            json!({"runId": "run_1", "siteId": "actor#1", "ordinal": 1, "name": "critic", "persona": {"name": "critic"}}),
        );
        journal.put_actor(&actor).expect("actor");
        assert_eq!(
            journal.get_actor("run_1", "actor#1", 1).expect("get"),
            Some(actor.clone())
        );
        let without_persona = journal
            .list_actors(
                "run_1",
                &ListActorsOptions {
                    name: Some("critic".into()),
                    with_persona: false,
                },
            )
            .expect("list");
        assert_eq!(without_persona[0].persona, None);

        let node = |site: &str, kind: &str, result: Value| -> NodeRecord {
            typed(
                json!({"runId": "run_1", "siteId": site, "ordinal": 1, "kind": kind,
                "inputHash": "h", "status": "completed", "result": result}),
            )
        };
        journal
            .put_node(&node("ask#1", "ask", json!({"answer": "x".repeat(50)})))
            .expect("node");
        journal
            .put_node(&node("report#1", "report", json!({"v": 1})))
            .expect("node");
        let mut world = node("files.grep#1", "world-read", json!(["a", "b"]));
        world.input = Some(typed(json!({"op": "files.grep", "args": ["x"]})));
        journal.put_node(&world).expect("node");
        let running: NodeRecord = typed(
            json!({"runId": "run_1", "siteId": "ask#2", "ordinal": 1, "kind": "ask", "inputHash": "h", "status": "running"}),
        );
        journal.put_node(&running).expect("node");
        let hashed = journal
            .get_node(
                "run_1",
                "ask#1",
                1,
                Some(&GetNodeOptions { with_result: false }),
            )
            .expect("get")
            .expect("present");
        assert_eq!(hashed.result, None);
        assert_eq!(
            journal.count_nodes("run_1", NodeKind::Ask).expect("count"),
            2
        );
        assert_eq!(
            journal
                .sum_result_bytes("run_1", NodeKind::Report)
                .expect("sum"),
            7
        );
        let kinds = journal
            .list_nodes(
                "run_1",
                &ListNodesOptions {
                    kinds: ListFilter::Only(vec![NodeKind::Report, NodeKind::WorldRead]),
                    with_result: true,
                    limit: None,
                    max_result_bytes: None,
                },
            )
            .expect("list");
        assert_eq!(kinds.len(), 2);
        let bounded = journal
            .list_nodes(
                "run_1",
                &ListNodesOptions {
                    kinds: ListFilter::All,
                    with_result: true,
                    limit: None,
                    max_result_bytes: Some(10),
                },
            )
            .expect("bounded");
        assert_eq!(
            bounded.len(),
            1,
            "the first row always enters, the second would exceed the bytes"
        );
        assert!(
            journal
                .list_nodes(
                    "run_1",
                    &ListNodesOptions {
                        kinds: ListFilter::Only(vec![]),
                        with_result: true,
                        limit: None,
                        max_result_bytes: None
                    }
                )
                .expect("empty")
                .is_empty()
        );

        let event = |value: Value| RunEvent::from_value(value).expect("object");
        journal
            .append_event(
                "run_1",
                &event(
                    json!({"type": "run-started", "runId": "run_1", "caps": {"maxConcurrency": 2}}),
                ),
            )
            .expect("event");
        for index in 0..3 {
            clock.advance(Duration::from_millis(5));
            let stored = journal
                .append_event("run_1", &event(json!({"type": "report", "instance": {"siteId": "report#1", "ordinal": index}, "item": {"n": index}, "artifactId": "perf"})))
                .expect("event");
            assert_eq!(stored.sequence, index + 1);
        }
        journal
            .append_event("run_1", &event(json!({"type": "log", "message": "done"})))
            .expect("event");
        let all = journal
            .list_events("run_1", &zc_dwf::ALL_EVENTS)
            .expect("all");
        assert_eq!(all.len(), 5);
        assert_eq!(all[1].time_created, Some(T0 + 5));
        let stripped = journal
            .list_events(
                "run_1",
                &ListEventsOptions {
                    types: ListFilter::Only(vec!["report".into()]),
                    report_items: ReportItems::Limit(1),
                    after_sequence: Some(1),
                    limit: Some(10),
                },
            )
            .expect("stripped");
        assert_eq!(stripped.len(), 2);
        assert!(
            stripped
                .iter()
                .all(|event| !event.event.0.contains_key("item"))
        );
        assert_eq!(
            stripped[0].event.0.keys().collect::<Vec<_>>(),
            vec!["type", "instance", "artifactId"]
        );

        // Introspection.
        let listed = journal
            .list_runs(&DwfListRunsQuery {
                cwd: Some("/w".into()),
                limit: 10,
                statuses: Some(vec![RunStatus::Stopped]),
                name: None,
            })
            .expect("runs");
        assert_eq!(listed.len(), 1);
        assert!(
            journal
                .list_runs(&DwfListRunsQuery {
                    statuses: Some(vec![RunStatus::Errored]),
                    limit: 10,
                    ..Default::default()
                })
                .expect("runs")
                .is_empty()
        );
        let detail = journal.get_run_row("run_1").expect("row").expect("present");
        assert_eq!(detail.time_created, T0);
        let counts = journal.count_nodes_by_status("run_1").expect("counts");
        assert_eq!((counts.completed, counts.running, counts.failed), (3, 1, 0));
        let spans = journal.list_run_life_spans("run_1").expect("spans");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].last_activity_at - spans[0].started_at, 15);
        assert_eq!(
            journal
                .list_recent_log_events("run_1", 5)
                .expect("logs")
                .len(),
            1
        );
        let worlds = journal.list_world_nodes("run_1").expect("world");
        assert_eq!(
            (worlds[0].result_count, worlds[0].result_bytes),
            (Some(2), Some(9))
        );
        let (items, has_more) = journal
            .list_artifact_items(
                "run_1",
                "perf",
                &DwfArtifactItemsQuery {
                    after_sequence: None,
                    limit: 2,
                    max_bytes: 1_000_000,
                    fields: None,
                },
            )
            .expect("items");
        assert_eq!((items.len(), has_more), (2, true));
        assert_eq!(items[0].item, Some(json!({"n": 0})));
        let (fields, _) = journal
            .list_artifact_items(
                "run_1",
                "perf",
                &DwfArtifactItemsQuery {
                    after_sequence: Some(1),
                    limit: 10,
                    max_bytes: 1_000_000,
                    fields: Some(
                        super::super::repositories::dwf_journal_artifacts::DwfArtifactItemsFields {
                            paths: vec!["n".into(), "missing".into()],
                            max_value_bytes: 100,
                        },
                    ),
                },
            )
            .expect("fields");
        assert_eq!(fields.len(), 2);
        assert_eq!(
            fields[0]
                .fields
                .as_ref()
                .map(|f| f.keys().cloned().collect::<Vec<_>>()),
            Some(vec!["n".to_string()])
        );
        let (page, more) = journal
            .list_event_page(
                "run_1",
                &DwfEventPageQuery {
                    after_sequence: None,
                    limit: 10,
                    max_bytes: 1,
                },
            )
            .expect("page");
        assert_eq!(
            (page.len(), more),
            (1, true),
            "the first row always enters the page"
        );
        assert_eq!(journal.count_tagged_reports("run_1").expect("tags"), vec![]);
        assert!(
            journal
                .list_non_terminal_runs("ses_x")
                .expect("orphans")
                .is_empty()
        );
        journal
            .update_run_status("run_1", RunStatus::Running, None)
            .expect("resume");
        assert_eq!(
            journal
                .list_non_terminal_runs("ses_x")
                .expect("orphans")
                .len(),
            1
        );
        assert_eq!(
            journal
                .get_run("run_1")
                .expect("get")
                .expect("present")
                .result,
            None,
            "resume clears the result"
        );
        assert_eq!(
            journal
                .list_runs_by_parent_session("ses_x", 10)
                .expect("by parent")
                .len(),
            1
        );
        let status = journal
            .get_node("run_1", "ask#2", 1, None)
            .expect("get")
            .expect("present")
            .status;
        assert_eq!(status, NodeRecordStatus::Running);
    }

    #[test]
    fn two_connections_share_one_file_in_wal_mode() {
        let clock = FakeClock::new(T0);
        let (first, path) = fresh_store("two", &clock);
        let second = SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(path.clone()),
                ..Default::default()
            },
            None,
        )
        .expect("second connection");
        assert!(second.migration_result.applied.is_empty());
        assert_eq!(rows(&path, "pragma journal_mode"), vec!["journal_mode=wal"]);
        first
            .create_session(&session_input("ses_a"))
            .expect("write on the first");
        assert!(
            second
                .get_session(&"ses_a".to_string())
                .expect("read on the second")
                .is_some()
        );
        SessionStorePort::save_message(&second, &user_message("msg_a", "ses_a", T0), None)
            .expect("write on the second");
        assert_eq!(
            first
                .messages(&"ses_a".to_string())
                .expect("read on the first")
                .len(),
            1
        );

        // A writer holding the lock: the startup migration waits up to its bound, then reports
        // a lock timeout.
        let holder = SqliteDb::open(&path, 0, false).expect("holder");
        holder.exec("begin immediate").expect("hold the write lock");
        let started = std::time::Instant::now();
        let error = SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(path.clone()),
                startup_lock_timeout_ms: Some(150),
                ..Default::default()
            },
            None,
        )
        .expect_err("locked");
        let waited = started.elapsed();
        match &error {
            StorageError::Migration(migration) => {
                assert_eq!(migration.kind, DatabaseStartupErrorCode::LockTimeout);
                assert_eq!(
                    migration.message,
                    format!("Timed out waiting for SQLite migration lock at {path}")
                );
            }
            other => panic!("expected a migration error, got {other:?}"),
        }
        assert!(
            waited >= Duration::from_millis(140) && waited < Duration::from_secs(3),
            "{waited:?}"
        );
        // A store write meets the busy timeout of the connection (5 s after startup); a writer
        // that releases in time lets it through.
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            holder.exec("commit").expect("release");
        });
        let started = std::time::Instant::now();
        first
            .create_session(&session_input("ses_b"))
            .expect("waits for the lock");
        assert!(
            started.elapsed() >= Duration::from_millis(80),
            "{:?}",
            started.elapsed()
        );
        release.join().expect("holder thread");
        assert!(
            second
                .get_session(&"ses_b".to_string())
                .expect("read")
                .is_some()
        );
    }
}

#[cfg(test)]
mod usage_store_reach_tests {
    use super::*;

    /// The session store answers for its own usage store, as the original finds the four usage
    /// methods on the same object.
    #[test]
    fn the_sqlite_session_store_is_reachable_as_its_usage_store() {
        let path = reference_tests::scratch("usage-store-reach")
            .join("cli")
            .join("db")
            .join("db.sqlite");
        let store = SqliteSessionStore::open(
            &SqliteSessionStoreOptions {
                db_path: Some(path.to_string_lossy().into_owned()),
                ..Default::default()
            },
            None,
        )
        .expect("the store opens");
        let port: &dyn SessionStorePort = &store;
        assert!(port.as_usage_store().is_some());
    }
}
