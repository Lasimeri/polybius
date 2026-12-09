//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-checkpoint-persistence.ts`
//! (266 lines): the session entry that keeps a workspace checkpoint (`runtime/workspace_checkpoint`,
//! id `workspace-checkpoint:<event id>`, data `{ eventId, payload, sequenceNumber, traceId,
//! turnId? }`), and reading it back. Pinned by lanes/t2/checkpoint_probe.ts run 1796137418613.
//!
//! The screen has no session event log: the store builds the entry from the checkpoint it takes
//! (polybius `chat_store.rs`), and the `sequenceNumber` is the session's next checkpoint number
//! there (the original's is the event's place in the log).
//!
//! The runtime's functions over `runtime: &AgentRuntime` (lane t5, seventh run), one to one
//! with the original and in its order: `persist_workspace_checkpoint_entry`,
//! `persist_workspace_file_rewind_entry`, `restore_workspace_checkpoint_entries`,
//! `restore_workspace_file_rewind_entries`, with the private reader `PersistedWorkspaceEvent`.
//! Mapping (lanes/t5/STATUS.md section 2): the fields are read under one lock released before
//! every store call; `sessionStore?.saveSessionEntry` / `sessionEntries` run only when the
//! store implements them; a `try { } catch` that logs is an `if let Err` that logs and goes on;
//! the `ZodError` a payload parse throws outside a `try` is `RuntimeError` named `ZodError`.
//! The entry data is built by [`workspace_event_entry_data`], the same core the screen's
//! [`workspace_checkpoint_entry_data`] uses.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{
    CreateSessionEventOptions, SessionEvent, SessionEventType, create_session_event,
};
use zc_contracts::interfaces::session_store_port::{
    EntryTime, SESSION_ENTRY_WORKSPACE_FILE_REWIND, SessionEntryInfo, SessionStoreOptionalMethod,
};
use zc_contracts::logging::logger::Logger;
use zc_contracts::rewind::index::{
    CheckpointCreatedPayload, RewindScope, parse_checkpoint_created_payload,
    parse_rewind_triggered_payload,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::SystemClock;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::types::RuntimeError;

/// `SESSION_ENTRY_WORKSPACE_CHECKPOINT`.
pub const SESSION_ENTRY_WORKSPACE_CHECKPOINT: &str = "runtime/workspace_checkpoint";

/// The entry id of a checkpoint event (`persistWorkspaceCheckpointEntry`).
pub fn workspace_checkpoint_entry_id(event_id: &str) -> String {
    format!("workspace-checkpoint:{event_id}")
}

/// `PersistedWorkspaceEvent` of a checkpoint, in the original's key order.
pub fn workspace_checkpoint_entry_data(
    event_id: &str,
    payload: &CheckpointCreatedPayload,
    sequence_number: i64,
    trace_id: &str,
    turn_id: Option<&str>,
) -> Value {
    workspace_event_entry_data(
        event_id,
        serde_json::to_value(payload).unwrap_or(Value::Null),
        sequence_number,
        trace_id,
        turn_id,
    )
}

/// `PersistedWorkspaceEvent` of any workspace event (checkpoint or file rewind), in the
/// original's key order: `{ eventId, payload, sequenceNumber, traceId, turnId? }`.
pub fn workspace_event_entry_data(
    event_id: &str,
    payload: Value,
    sequence_number: i64,
    trace_id: &str,
    turn_id: Option<&str>,
) -> Value {
    let mut data = Map::new();
    data.insert("eventId".to_string(), json!(event_id));
    data.insert("payload".to_string(), payload);
    data.insert("sequenceNumber".to_string(), json!(sequence_number));
    data.insert("traceId".to_string(), json!(trace_id));
    if let Some(turn_id) = turn_id {
        data.insert("turnId".to_string(), json!(turn_id));
    }
    Value::Object(data)
}

/// A saved checkpoint entry read back (`readPersistedWorkspaceCheckpoint`): its payload and
/// sequence number; `None` for an entry of another shape.
pub fn read_persisted_workspace_checkpoint(
    data: &Value,
) -> Option<(CheckpointCreatedPayload, i64)> {
    let data = data.as_object()?;
    data.get("eventId")?.as_str()?;
    let sequence = data.get("sequenceNumber")?.as_f64()? as i64;
    let payload = parse_checkpoint_created_payload(data.get("payload")?).ok()?;
    Some((payload, sequence))
}

/// The session store (when it implements the method asked for) and the logger.
type StoreAndLogger = (
    Option<Arc<dyn zc_contracts::interfaces::session_store_port::SessionStorePort>>,
    Option<Arc<dyn Logger>>,
);

/// The session store when it implements `method`, with the logger (one lock).
fn store_and_logger(runtime: &AgentRuntime, method: SessionStoreOptionalMethod) -> StoreAndLogger {
    let internal = runtime.lock();
    (
        internal
            .session_store
            .clone()
            .filter(|store| store.implements(method)),
        internal.logger.clone(),
    )
}

/// Logs a warning with the trace context and the given fields (the original's
/// `runtime.logger?.warn(message, { ...traceContextToLogContext(traceContext), ...fields })`).
fn warn(
    logger: &Option<Arc<dyn Logger>>,
    message: &str,
    trace_context: &TraceContext,
    fields: Value,
) {
    if let Some(logger) = logger {
        logger.warn(message, Some(&trace_log_context(trace_context, fields)));
    }
}

/// The entry that keeps one workspace event (`saveSessionEntry` input).
fn workspace_event_entry(
    id: String,
    type_: &str,
    event: &SessionEvent,
    payload: Value,
) -> SessionEntryInfo {
    SessionEntryInfo {
        id,
        session_id: event.session_id.clone(),
        type_: type_.to_string(),
        touch_session: None,
        time: EntryTime {
            created: event.timestamp,
            updated: event.timestamp,
        },
        data: workspace_event_entry_data(
            &event.id,
            payload,
            event.sequence_number,
            &event.trace_id,
            event
                .turn_id
                .as_deref()
                .filter(|turn_id| !turn_id.is_empty()),
        ),
    }
}

/// `persistWorkspaceCheckpointEntry(runtime, event, traceContext)`: never rejects.
pub fn persist_workspace_checkpoint_entry(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    trace_context: &TraceContext,
) {
    let (Some(session_store), logger) =
        store_and_logger(runtime, SessionStoreOptionalMethod::SaveSessionEntry)
    else {
        return;
    };

    // The checkpoint artifact is on disk, but the in-memory eventStore is released with a
    // child runtime; keeping only the artifact without persisting its payload leaves the
    // preview / apply after a cold restore unable to find that artifact.
    let result = parse_checkpoint_created_payload(&event.payload)
        .map_err(|error| error.to_string())
        .and_then(|payload| {
            let entry = workspace_event_entry(
                workspace_checkpoint_entry_id(&event.id),
                SESSION_ENTRY_WORKSPACE_CHECKPOINT,
                event,
                serde_json::to_value(&payload).unwrap_or(Value::Null),
            );
            session_store
                .save_session_entry(&entry)
                .map_err(|error| error.to_string())
        });
    if let Err(error_message) = result {
        warn(
            &logger,
            "Failed to persist workspace checkpoint",
            trace_context,
            json!({
                "errorMessage": error_message,
                "event": "checkpoint.persist.failed",
                "module": "core.runtime",
                "status": "failed",
            }),
        );
    }
}

/// `persistWorkspaceFileRewindEntry(runtime, event, traceContext)`: rejects only when the
/// payload is not a rewind payload (the parse stands outside the original's `try`).
pub fn persist_workspace_file_rewind_entry(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (Some(session_store), logger) =
        store_and_logger(runtime, SessionStoreOptionalMethod::SaveSessionEntry)
    else {
        return Ok(());
    };

    let payload = parse_rewind_triggered_payload(&event.payload)
        .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
    if payload.scope != RewindScope::Workspace
        || payload.reason.as_deref() != Some("file_summary_rewind")
    {
        return Ok(());
    }

    // That the files were reverted is the child turn's durable state. Broadcasting only the
    // in-memory event would show "revert" again after the details close or a restart, and let
    // the already restored files enter the preview again.
    let entry = workspace_event_entry(
        format!("workspace-file-rewind:{}", payload.rewind_id),
        SESSION_ENTRY_WORKSPACE_FILE_REWIND,
        event,
        serde_json::to_value(&payload).unwrap_or(Value::Null),
    );
    if let Err(error) = session_store.save_session_entry(&entry) {
        warn(
            &logger,
            "Failed to persist workspace file rewind",
            trace_context,
            json!({
                "errorMessage": error.to_string(),
                "event": "workspace_file_rewind.persist.failed",
                "module": "core.runtime",
                "status": "failed",
            }),
        );
    }
    Ok(())
}

/// `restoreWorkspaceCheckpointEntries(runtime, traceContext)`.
pub fn restore_workspace_checkpoint_entries(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    restore_workspace_event_entries(runtime, trace_context, RestoreKind::Checkpoint)
}

/// `restoreWorkspaceFileRewindEntries(runtime, traceContext)`.
pub fn restore_workspace_file_rewind_entries(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    restore_workspace_event_entries(runtime, trace_context, RestoreKind::FileRewind)
}

/// Which of the two restore functions runs (their bodies differ only in these texts, the entry
/// type, the event type and the payload check).
#[derive(Clone, Copy, PartialEq, Eq)]
enum RestoreKind {
    Checkpoint,
    FileRewind,
}

/// The shared body of the two restore functions, in the original's statement order.
fn restore_workspace_event_entries(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    kind: RestoreKind,
) -> Result<(), RuntimeError> {
    let (entry_type, read_failed, read_failed_event, invalid, invalid_event) = match kind {
        RestoreKind::Checkpoint => (
            SESSION_ENTRY_WORKSPACE_CHECKPOINT,
            "Failed to read persisted workspace checkpoints",
            "checkpoint.restore.read_failed",
            "Skipped invalid persisted workspace checkpoint",
            "checkpoint.restore.invalid_entry",
        ),
        RestoreKind::FileRewind => (
            SESSION_ENTRY_WORKSPACE_FILE_REWIND,
            "Failed to read persisted workspace file rewinds",
            "workspace_file_rewind.restore.read_failed",
            "Skipped invalid persisted workspace file rewind",
            "workspace_file_rewind.restore.invalid_entry",
        ),
    };
    let (Some(session_store), logger) =
        store_and_logger(runtime, SessionStoreOptionalMethod::SessionEntries)
    else {
        return Ok(());
    };
    let (session_id, event_store) = {
        let internal = runtime.lock();
        (internal.session_id.clone(), internal.event_store.clone())
    };

    let entries = match session_store.session_entries(&session_id, Some(entry_type)) {
        Ok(entries) => entries,
        Err(error) => {
            warn(
                &logger,
                read_failed,
                trace_context,
                json!({
                    "errorMessage": error.to_string(),
                    "event": read_failed_event,
                    "module": "core.runtime",
                    "status": "failed",
                }),
            );
            return Ok(());
        }
    };

    let mut existing_ids: Vec<String> = event_store
        .get_events(&session_id)?
        .iter()
        .filter_map(|event| match kind {
            RestoreKind::Checkpoint if event.type_ == SessionEventType::CheckpointCreated => {
                parse_checkpoint_created_payload(&event.payload)
                    .ok()
                    .map(|payload| payload.checkpoint_id)
            }
            RestoreKind::FileRewind if event.type_ == SessionEventType::RewindTriggered => {
                parse_rewind_triggered_payload(&event.payload)
                    .ok()
                    .map(|payload| payload.rewind_id)
            }
            _ => None,
        })
        .collect();
    let mut ordered_entries = entries;
    ordered_entries.sort_by(|left, right| {
        let left_sequence = PersistedWorkspaceEvent::read(&left.data).map_or(0, |d| d.sequence);
        let right_sequence = PersistedWorkspaceEvent::read(&right.data).map_or(0, |d| d.sequence);
        left_sequence
            .cmp(&right_sequence)
            .then(left.time.created.cmp(&right.time.created))
    });

    for entry in &ordered_entries {
        let Some(data) = PersistedWorkspaceEvent::read(&entry.data) else {
            continue;
        };
        let restored = (|| -> Result<(), String> {
            let (event_type, id, payload) = match kind {
                RestoreKind::Checkpoint => {
                    let payload = parse_checkpoint_created_payload(&data.payload)
                        .map_err(|error| error.to_string())?;
                    (
                        SessionEventType::CheckpointCreated,
                        payload.checkpoint_id.clone(),
                        serde_json::to_value(&payload).unwrap_or(Value::Null),
                    )
                }
                RestoreKind::FileRewind => {
                    let payload = parse_rewind_triggered_payload(&data.payload)
                        .map_err(|error| error.to_string())?;
                    if payload.scope != RewindScope::Workspace
                        || payload.reason.as_deref() != Some("file_summary_rewind")
                        || existing_ids.contains(&payload.rewind_id)
                    {
                        return Ok(());
                    }
                    (
                        SessionEventType::RewindTriggered,
                        payload.rewind_id.clone(),
                        serde_json::to_value(&payload).unwrap_or(Value::Null),
                    )
                }
            };
            if existing_ids.contains(&id) {
                return Ok(());
            }
            let mut event = create_session_event(
                &SystemClock::new(),
                event_type,
                &session_id,
                &payload,
                CreateSessionEventOptions {
                    turn_id: data.turn_id.clone().filter(|turn_id| !turn_id.is_empty()),
                    trace_id: Some(data.trace_id.clone()),
                    sequence_number: None,
                },
            );
            event.timestamp = entry.time.created;
            event.sequence_number = data.sequence;
            event_store
                .append(event)
                .map_err(|error| error.to_string())?;
            existing_ids.push(id);
            Ok(())
        })();
        if let Err(error_message) = restored {
            warn(
                &logger,
                invalid,
                trace_context,
                json!({
                    "entryId": entry.id,
                    "errorMessage": error_message,
                    "event": invalid_event,
                    "module": "core.runtime",
                    "status": "failed",
                }),
            );
        }
    }
    Ok(())
}

/// `PersistedWorkspaceEvent` as `readPersistedWorkspaceEvent` accepts it.
struct PersistedWorkspaceEvent {
    payload: Value,
    sequence: i64,
    trace_id: String,
    turn_id: Option<String>,
}

impl PersistedWorkspaceEvent {
    /// `readPersistedWorkspaceEvent(value)` (and `readPersistedWorkspaceCheckpoint`, which
    /// only calls it).
    fn read(value: &Value) -> Option<PersistedWorkspaceEvent> {
        let data = value.as_object()?;
        data.get("eventId")?.as_str()?;
        let sequence = data.get("sequenceNumber")?.as_f64()?;
        let trace_id = data.get("traceId")?.as_str()?;
        let payload = data.get("payload")?;
        let turn_id = match data.get("turnId") {
            None => None,
            Some(Value::String(turn_id)) => Some(turn_id.clone()),
            Some(_) => return None,
        };
        Some(PersistedWorkspaceEvent {
            payload: payload.clone(),
            sequence: sequence as i64,
            trace_id: trace_id.to_string(),
            turn_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entry of lanes/t2/checkpoint_probe.ts (ids replaced by placeholders).
    #[test]
    fn the_entry_is_written_and_read_as_the_original() {
        let payload: CheckpointCreatedPayload = serde_json::from_value(json!({
            "checkpointId": "checkpoint_c1", "messageId": "msg_p", "targetMessageId": "msg_p",
            "toolMessageId": "msg_t", "scope": "workspace", "snapshotRef": "zcode-artifact://sess_a/tool-result-x",
            "diffRef": "zcode-artifact://sess_a/tool-result-x", "fileCount": 1,
        }))
        .expect("a payload");
        let data = workspace_checkpoint_entry_data("e1", &payload, 37, "t1", Some("turn_1"));
        assert_eq!(
            zc_json::stringify::to_string(&data),
            r#"{"eventId":"e1","payload":{"checkpointId":"checkpoint_c1","messageId":"msg_p","targetMessageId":"msg_p","toolMessageId":"msg_t","scope":"workspace","snapshotRef":"zcode-artifact://sess_a/tool-result-x","diffRef":"zcode-artifact://sess_a/tool-result-x","fileCount":1},"sequenceNumber":37,"traceId":"t1","turnId":"turn_1"}"#
        );
        assert_eq!(
            read_persisted_workspace_checkpoint(&data),
            Some((payload, 37))
        );
        assert_eq!(
            read_persisted_workspace_checkpoint(&json!({ "mode": "build" })),
            None
        );
        assert_eq!(
            workspace_checkpoint_entry_id("e1"),
            "workspace-checkpoint:e1"
        );
    }
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// row `workspace.restore_checkpoint_entries.no_store`: resolves without a session store).
/// WAITS ON: AgentRuntime::new (agent_runtime.rs, gated; fixture `test_support::test_runtime`).
#[cfg(any())]
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn restoring_without_a_session_store_succeeds() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        restore_workspace_checkpoint_entries(&runtime, &test_trace()).unwrap();
        restore_workspace_file_rewind_entries(&runtime, &test_trace()).unwrap();
    }
}
