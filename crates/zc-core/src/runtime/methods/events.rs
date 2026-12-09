//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/events.ts` (697 lines): creating and
//! appending session events, the durable side effects of an appended event (session outcome,
//! checkpoint and rewind entries, the user-input auto-resolution entry, the session input
//! ledger, the goal verification timeline), the event sinks, and the session's first
//! persistence.
//!
//! Compiles: `create_event`, `notify_event_sinks`, `is_session_persisted`. Gated in place, each
//! with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON
//! `record_tool_usage_from_event`, methods/usage_observability.rs, lane t5 part 5, skeleton;
//! and `persist_durable_session_event`); `persist_durable_session_event` and its helpers (WAITS
//! ON `persist_workspace_checkpoint_entry`, `persist_workspace_file_rewind_entry`,
//! methods/workspace_checkpoint_persistence.rs, lane t2, not ported there, request R-T5-11; and
//! `persist_assistant_timeline_part_for_session`, methods/timeline_persistence.rs);
//! `ensure_session_persisted` / `persist_session` (WAITS ON `persist_runtime_model_selection`,
//! methods/turn_model.rs; `get_session_model_selection`, methods/config.rs, lane t4, written
//! over its own host trait; `append_event` above); the two process-wide maps and
//! `session_event_state_delete` (their writers are the gated functions; the caller is
//! `AgentRuntime`'s gated `Drop`).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`; a synchronous
//! stretch is one lock, released before every port call, every sink and every call of another
//! runtime method. The two module-level `WeakMap`s keyed by the runtime are process-wide maps
//! keyed by the runtime's address (as permission_grant_recovery.rs), emptied by
//! [`session_event_state_delete`] from `AgentRuntime`'s `Drop`. The stored promise of
//! `pendingSessionPersistence` is a `SharedPromise` (types.rs) every waiter clones once it is
//! settled. `Date.now()` and `event.timestamp.getTime()` are epoch milliseconds; an optional
//! store method called with `?.` runs only when the store implements it. The payload casts of
//! the original (`event.payload as {...}`) are serde reads with defaults, as a cast never fails.
//! `Buffer.byteLength(JSON.stringify(value))` is the byte length of the serialized JSON.

use zc_contracts::events::session_events::{
    CreateSessionEventOptions, SessionEvent, SessionEventType, create_session_event,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::SystemClock;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::types::RuntimeError;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use zc_contracts::events::session_events::{
    TargetCompletionVerificationPayload, TargetCompletionVerificationStatus,
    UserInputAutoResolutionState, UserInputAutoResolutionUpdatedPayload,
};
use zc_contracts::interfaces::session_port::TurnInputIntentMetadata;
use zc_contracts::interfaces::session_store_port::{
    EntryTime, MessagePart, SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION,
    SESSION_ENTRY_USER_INPUT_AUTO_RESOLUTION, SaveSessionInputRecordInput, SessionEntryInfo,
    SessionInputDelivery, SessionInputPayload, SessionInputUpdate, SessionLastOutcome,
    SessionStoreOptionalMethod, SettledSessionInputStatus, TimelinePartDraft, UpdateSessionInput,
};
use zc_contracts::interfaces::shared::{
    MessageId, PartId, SessionId, create_message_id, create_part_id,
};
use zc_json::value::Value;
use zc_json::value::{Map, json};
use zc_rt::Clock;

use crate::runtime::deps::trace_log_context;
use crate::runtime::internal_turn_methods::PersistAssistantTimelinePartOptions;
use crate::runtime::methods::input_intent_persistence::{
    InputDispatchState, build_persisted_conversation_input_intent,
};
use crate::runtime::methods::timeline_persistence::persist_assistant_timeline_part_for_session;

use crate::runtime::execution_state::{build_execution_state_entry, read_runtime_execution_state};
use crate::runtime::helpers::project::{project_id_from_directory, slugify, title_from_input};
use crate::runtime::methods::config::on_runtime::get_session_model_selection;
use crate::runtime::methods::dynamic_workflow_activation::write_dynamic_workflow_activation_entry_if_activated;
use crate::runtime::methods::session_shell_environment::persist_session_shell_environment_snapshot;
use crate::runtime::methods::turn_model::persist_runtime_model_selection;
use crate::runtime::methods::usage_observability::record_tool_usage_from_event;
use crate::runtime::methods::workspace_checkpoint_persistence::{
    persist_workspace_checkpoint_entry, persist_workspace_file_rewind_entry,
};
use crate::runtime::types::SharedPromise;
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{CreateSessionInput, SessionTitleSource};
use zc_rt::CancelToken;

/// `SESSION_EVENT_APPEND_SUMMARY_FLUSH_COUNT`.
const SESSION_EVENT_APPEND_SUMMARY_FLUSH_COUNT: i64 = 100;

/// `SUMMARY_SESSION_EVENT_TYPES`.
const SUMMARY_SESSION_EVENT_TYPES: [SessionEventType; 4] = [
    SessionEventType::ModelStreaming,
    SessionEventType::ModelNetworkStatus,
    SessionEventType::StreamingToolLedgerUpdated,
    SessionEventType::ToolCallProgress,
];

/// `LIFECYCLE_SESSION_EVENT_TYPES`: in production only the low-frequency events that change
/// the turn / session lifecycle are logged; stream / progress stay covered by the existing
/// debug aggregate log, so the diagnostic log is not flushed at the message stream's rate.
const LIFECYCLE_SESSION_EVENT_TYPES: [SessionEventType; 6] = [
    SessionEventType::SessionTitleUpdated,
    SessionEventType::TurnStarted,
    SessionEventType::ModelRequest,
    SessionEventType::ModelComplete,
    SessionEventType::TurnComplete,
    SessionEventType::TurnError,
];

/// `SessionEventAppendAggregate`.
#[derive(Debug, Clone)]
struct SessionEventAppendAggregate {
    event_count: i64,
    event_type: SessionEventType,
    first_event_id: String,
    first_session_event_sequence_number: i64,
    last_event_id: String,
    last_session_event_sequence_number: i64,
    payload_bytes: i64,
    /// `Record<string, number>`, in insertion order.
    payload_kinds: Map<String, Value>,
}

/// The reason of an aggregate flush.
#[derive(Debug, Clone, Copy)]
enum FlushReason {
    CountThreshold,
    LowFrequencyEvent,
}

impl FlushReason {
    fn as_str(self) -> &'static str {
        match self {
            FlushReason::CountThreshold => "count_threshold",
            FlushReason::LowFrequencyEvent => "low_frequency_event",
        }
    }
}

/// The key of a runtime in the process-wide maps below (the original's `WeakMap` key).
fn runtime_key(runtime: &AgentRuntime) -> usize {
    runtime as *const AgentRuntime as usize
}

/// The aggregates of one runtime by key, in insertion order (the original's inner `Map`).
type AggregateMap = Vec<(String, SessionEventAppendAggregate)>;

/// `sessionEventAppendAggregates`: per runtime, the aggregates by key in insertion order.
fn session_event_append_aggregates() -> &'static Mutex<HashMap<usize, AggregateMap>> {
    static AGGREGATES: OnceLock<Mutex<HashMap<usize, AggregateMap>>> = OnceLock::new();
    AGGREGATES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The stored `persistSession` promise of a runtime.
type SessionPersistenceOutcome = SharedPromise<Result<(), RuntimeError>>;

/// `pendingSessionPersistence`.
fn pending_session_persistence() -> &'static Mutex<HashMap<usize, SessionPersistenceOutcome>> {
    static PENDING: OnceLock<Mutex<HashMap<usize, SessionPersistenceOutcome>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Removes the runtime's entries of both maps (the `WeakMap`s forget a collected runtime).
pub fn session_event_state_delete(runtime: &AgentRuntime) {
    let key = runtime_key(runtime);
    session_event_append_aggregates()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
    pending_session_persistence()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
}

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

/// `createEvent(type, payload, traceContext)`.
pub fn create_event(
    runtime: &AgentRuntime,
    type_: SessionEventType,
    payload: Value,
    trace_context: &TraceContext,
) -> SessionEvent {
    let session_id = runtime.lock().session_id.clone();
    create_session_event(
        &SystemClock::new(),
        type_,
        &session_id,
        &payload,
        CreateSessionEventOptions {
            turn_id: trace_context.turn_id.clone(),
            trace_id: Some(trace_context.trace_id.clone()),
            sequence_number: None,
        },
    )
}

/// `appendEvent(event, traceContext)`.
pub fn append_event(
    runtime: &AgentRuntime,
    event: SessionEvent,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    // The live sink used to get the default sequenceNumber=0 of createSessionEvent, while
    // the replay / read path got the event the event store had numbered, so one session had
    // two orders of truth. Only stored events are published here, so live, replay and
    // snapshot all take eventSeq from the same event store.
    let should_log_lifecycle = LIFECYCLE_SESSION_EVENT_TYPES.contains(&event.type_);
    let started_at = now_ms();
    let (logger, event_store) = {
        let internal = runtime.lock();
        (internal.logger.clone(), internal.event_store.clone())
    };
    if should_log_lifecycle && let Some(logger) = &logger {
        logger.info(
            "Session event persistence started",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session.event.persistence.started",
                    "module": "core.runtime",
                    "sessionEventType": event.type_.as_str(),
                    "status": "started",
                }),
            )),
        );
    }

    let mut phase = "event_store.append";
    let event_type = event.type_;
    let result = (|| -> Result<(), RuntimeError> {
        let stored_event = event_store.append(event)?;
        phase = "session_event.persist_durable";
        persist_durable_session_event(runtime, &stored_event, trace_context)?;
        // The original sets phase "session_event.record_usage" here; that call never rejects,
        // so the value is never read (the next assignment replaces it).
        record_tool_usage_from_event(runtime, &stored_event, trace_context);
        phase = "session_event.notify_sinks";
        notify_event_sinks(runtime, &stored_event, trace_context)?;
        if should_log_lifecycle && let Some(logger) = &logger {
            logger.info(
                "Session event persistence completed",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "durationMs": now_ms() - started_at,
                        "event": "session.event.persistence.completed",
                        "module": "core.runtime",
                        "sessionEventSequenceNumber": stored_event.sequence_number,
                        "sessionEventType": stored_event.type_.as_str(),
                        "status": "completed",
                    }),
                )),
            );
        }
        if record_session_event_append_aggregate(runtime, &stored_event, trace_context) {
            return Ok(());
        }
        flush_session_event_append_aggregates(
            runtime,
            trace_context,
            FlushReason::LowFrequencyEvent,
        );
        if let Some(logger) = &logger {
            logger.debug(
                "Session event appended",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "event_store.appended",
                        "module": "core.runtime",
                        "sessionEventSequenceNumber": stored_event.sequence_number,
                        "sessionEventType": stored_event.type_.as_str(),
                    }),
                )),
            );
        }
        Ok(())
    })();
    if let Err(error) = &result
        && should_log_lifecycle
        && let Some(logger) = &logger
    {
        logger.warn(
            "Session event persistence failed",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "durationMs": now_ms() - started_at,
                    "errorMessage": error.message(),
                    "event": "session.event.persistence.failed",
                    "module": "core.runtime",
                    "phase": phase,
                    "sessionEventType": event_type.as_str(),
                    "status": "failed",
                }),
            )),
        );
    }
    result
}

/// `recordSessionEventAppendAggregate(event, traceContext)`.
fn record_session_event_append_aggregate(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    trace_context: &TraceContext,
) -> bool {
    if !SUMMARY_SESSION_EVENT_TYPES.contains(&event.type_) {
        return false;
    }

    let aggregate_key = format!(
        "{}:{}",
        trace_context.turn_id.as_deref().unwrap_or("session"),
        event.type_.as_str()
    );
    let payload_kind = get_payload_kind(&event.payload);
    let key = runtime_key(runtime);
    let flush = {
        let mut maps = session_event_append_aggregates()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let aggregate_map = maps.entry(key).or_default();
        match aggregate_map
            .iter_mut()
            .find(|(existing_key, _)| *existing_key == aggregate_key)
        {
            Some((_, existing)) => {
                existing.event_count += 1;
                existing.last_event_id = event.id.clone();
                existing.last_session_event_sequence_number = event.sequence_number;
                existing.payload_bytes += measure_json_bytes(&event.payload);
                let count = existing
                    .payload_kinds
                    .get(&payload_kind)
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                existing
                    .payload_kinds
                    .insert(payload_kind.clone(), json!(count + 1));
                (existing.event_count >= SESSION_EVENT_APPEND_SUMMARY_FLUSH_COUNT)
                    .then(|| existing.clone())
            }
            None => {
                let mut payload_kinds = Map::new();
                payload_kinds.insert(payload_kind, json!(1));
                aggregate_map.push((
                    aggregate_key.clone(),
                    SessionEventAppendAggregate {
                        event_count: 1,
                        event_type: event.type_,
                        first_event_id: event.id.clone(),
                        first_session_event_sequence_number: event.sequence_number,
                        last_event_id: event.id.clone(),
                        last_session_event_sequence_number: event.sequence_number,
                        payload_bytes: measure_json_bytes(&event.payload),
                        payload_kinds,
                    },
                ));
                None
            }
        }
    };
    if let Some(existing) = flush {
        flush_session_event_append_aggregate(
            runtime,
            &aggregate_key,
            &existing,
            trace_context,
            FlushReason::CountThreshold,
        );
    }
    true
}

/// `flushSessionEventAppendAggregates(traceContext, reason)`.
fn flush_session_event_append_aggregates(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    reason: FlushReason,
) {
    let aggregates = session_event_append_aggregates()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&runtime_key(runtime))
        .cloned()
        .unwrap_or_default();
    if aggregates.is_empty() {
        return;
    }
    for (aggregate_key, aggregate) in &aggregates {
        flush_session_event_append_aggregate(
            runtime,
            aggregate_key,
            aggregate,
            trace_context,
            reason,
        );
    }
}

/// `flushSessionEventAppendAggregate(aggregateKey, aggregate, traceContext, reason)`.
fn flush_session_event_append_aggregate(
    runtime: &AgentRuntime,
    aggregate_key: &str,
    aggregate: &SessionEventAppendAggregate,
    trace_context: &TraceContext,
    reason: FlushReason,
) {
    if let Some(aggregate_map) = session_event_append_aggregates()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get_mut(&runtime_key(runtime))
    {
        aggregate_map.retain(|(key, _)| key != aggregate_key);
    }
    // Log governance: model streaming / progress events come at the token stream's rate;
    // writing each to the default log would copy the eventStore index into a huge daily
    // log. The sequence range and the kind distribution are kept for locating.
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.debug(
                "Session event append summary",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "event_store.appended.summary",
                        "eventCount": aggregate.event_count,
                        "firstEventId": aggregate.first_event_id,
                        "firstSessionEventSequenceNumber": aggregate.first_session_event_sequence_number,
                        "flushReason": reason.as_str(),
                        "lastEventId": aggregate.last_event_id,
                        "lastSessionEventSequenceNumber": aggregate.last_session_event_sequence_number,
                        "module": "core.runtime",
                        "payloadBytes": aggregate.payload_bytes,
                        "payloadKinds": aggregate.payload_kinds,
                        "sessionEventType": aggregate.event_type.as_str(),
                    }),
                )),
            );
    }
}

/// `getPayloadKind(payload)`: the payload's non-empty string `kind`, else `"<missing>"`.
fn get_payload_kind(payload: &Value) -> String {
    if let Some(Value::String(kind)) = payload.as_object().and_then(|object| object.get("kind"))
        && !kind.is_empty()
    {
        return kind.clone();
    }
    "<missing>".to_string()
}

/// `measureJsonBytes(value)`: the UTF-8 byte length of the value's JSON text.
fn measure_json_bytes(value: &Value) -> i64 {
    serde_json::to_string(value).map_or(0, |text| text.len() as i64)
}

/// The payload of `turn_steer_queued` as the ledger reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TurnSteerQueuedLedgerPayload {
    pending_input_id: String,
    input: String,
    command_kind: Option<String>,
    delivery: Option<SessionInputDelivery>,
    intent: Option<TurnInputIntentMetadata>,
}

/// The payload of `turn_steer_delivery_changed` as the ledger reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TurnSteerDeliveryChangedLedgerPayload {
    admitted_delivery: Option<SessionInputDelivery>,
    intent: Option<TurnInputIntentMetadata>,
    pending_input_id: String,
}

/// The payload of `turn_steer_discarded` as the ledger reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TurnSteerDiscardedLedgerPayload {
    pending_input_ids: Vec<String>,
    reason: Option<String>,
}

fn read_payload<T: for<'de> Deserialize<'de> + Default>(payload: &Value) -> T {
    serde_json::from_value(payload.clone()).unwrap_or_default()
}

/// `persistDurableSessionEvent(event, traceContext)`.
fn persist_durable_session_event(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (session_store, logger) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.logger.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(());
    };

    if event.type_ == SessionEventType::TurnComplete || event.type_ == SessionEventType::TurnError {
        let result_type = event.payload.get("resultType").and_then(Value::as_str);
        // The terminal state is persisted by the CLI before the event is published; a cold
        // start of the host must not take every historical task for a success.
        session_store.update_session(&UpdateSessionInput {
            id: event.session_id.clone(),
            last_outcome: Some(if event.type_ == SessionEventType::TurnError {
                SessionLastOutcome::Error
            } else if result_type == Some("cancelled") {
                SessionLastOutcome::Interrupted
            } else {
                SessionLastOutcome::Completed
            }),
            time_updated: Some(event.timestamp),
            ..UpdateSessionInput::default()
        })?;
        return Ok(());
    }

    if event.type_ == SessionEventType::CheckpointCreated {
        persist_workspace_checkpoint_entry(runtime, event, trace_context);
        return Ok(());
    }

    if event.type_ == SessionEventType::RewindTriggered {
        persist_workspace_file_rewind_entry(runtime, event, trace_context)?;
        return Ok(());
    }

    if event.type_ == SessionEventType::UserInputAutoResolutionUpdated {
        let payload: UserInputAutoResolutionUpdatedPayload =
            serde_json::from_value(event.payload.clone())
                .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
        let started_at = match payload.auto_resolution {
            UserInputAutoResolutionState::HiddenGrace { started_at, .. }
            | UserInputAutoResolutionState::VisibleCountdown { started_at, .. }
            | UserInputAutoResolutionState::Snoozed { started_at, .. } => started_at,
        };
        let mut data = Map::new();
        data.insert("interactionId".to_string(), json!(payload.interaction_id));
        data.insert("toolCallId".to_string(), json!(payload.tool_call_id));
        data.insert("autoResolution".to_string(), json!(payload.auto_resolution));
        data.insert("eventId".to_string(), json!(event.id));
        data.insert("sequenceNumber".to_string(), json!(event.sequence_number));
        data.insert("traceId".to_string(), json!(event.trace_id));
        if let Some(turn_id) = event.turn_id.as_ref().filter(|turn_id| !turn_id.is_empty()) {
            data.insert("turnId".to_string(), json!(turn_id));
        }
        let saved = if session_store.implements(SessionStoreOptionalMethod::SaveSessionEntry) {
            session_store.save_session_entry(&SessionEntryInfo {
                id: format!("user-input-auto-resolution:{}", payload.interaction_id),
                session_id: event.session_id.clone(),
                type_: SESSION_ENTRY_USER_INPUT_AUTO_RESOLUTION.to_string(),
                touch_session: None,
                time: EntryTime {
                    created: started_at,
                    updated: event.timestamp,
                },
                data: Value::Object(data),
            })
        } else {
            Ok(())
        };
        if let Err(error) = saved
            && let Some(logger) = &logger
        {
            // Why: an absolute auto-resolution time kept only in the in-memory eventStore
            // would reopen the five-minute window wrongly after a CLI restart. The session
            // entry is overwritten under the stable interactionId with the latest stage; a
            // resume reads only the final state.
            logger.warn(
                "Failed to persist user input auto-resolution state",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "errorMessage": RuntimeError::from(error).message(),
                        "event": "user_input_auto_resolution.persist_failed",
                        "interactionId": payload.interaction_id,
                        "module": "core.runtime",
                        "status": "failed",
                    }),
                )),
            );
        }
        return Ok(());
    }

    // The session_input ledger: the queue / steer lifecycle is booked in one place. It is
    // handled at the event sink (not at each emitter): TurnSteerQueued / Discarded have 5+
    // emitters (steer, edit and resend, single removal, clear, resume sweep), and one wiring
    // point guarantees none is missed. Promotion completes atomically where the drain
    // persists (the sessionInputId path of persistUserPrompt), not here.
    if event.type_ == SessionEventType::TurnSteerQueued {
        let payload: TurnSteerQueuedLedgerPayload = read_payload(&event.payload);
        let conversation_input_intent = build_persisted_conversation_input_intent(
            &payload.input,
            payload.intent.as_ref(),
            InputDispatchState::Queued,
        );
        let kind = match &payload.intent {
            Some(intent) => serde_json::to_value(intent.kind)
                .ok()
                .and_then(|kind| kind.as_str().map(str::to_string))
                .unwrap_or_default(),
            None => payload
                .command_kind
                .clone()
                .unwrap_or_else(|| "sendText".to_string()),
        };
        let mut extra = Map::new();
        if let Some(intent) = &payload.intent {
            extra.insert(
                "intent".to_string(),
                serde_json::to_value(intent).unwrap_or(Value::Null),
            );
        }
        if let Some(conversation_input_intent) = conversation_input_intent {
            extra.insert(
                "conversationInputIntent".to_string(),
                Value::Object(conversation_input_intent),
            );
        }
        let saved = if session_store.implements(SessionStoreOptionalMethod::SaveSessionInput) {
            session_store.save_session_input(&SaveSessionInputRecordInput {
                id: payload.pending_input_id.clone(),
                session_id: event.session_id.clone(),
                kind,
                delivery: payload.delivery.unwrap_or(SessionInputDelivery::Queue),
                payload: SessionInputPayload {
                    text: payload.input.clone(),
                    extra,
                },
            })
        } else {
            Ok(())
        };
        if let Err(error) = saved
            && let Some(logger) = &logger
        {
            logger.warn(
                "Failed to admit session input to ledger",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "errorMessage": RuntimeError::from(error).message(),
                        "event": "session_input.admit_failed",
                        "module": "core.runtime",
                        "pendingInputId": payload.pending_input_id,
                        "status": "failed",
                    }),
                )),
            );
        }
        return Ok(());
    }
    if event.type_ == SessionEventType::TurnSteerDeliveryChanged {
        let payload: TurnSteerDeliveryChangedLedgerPayload = read_payload(&event.payload);
        let updated = if session_store.implements(SessionStoreOptionalMethod::UpdateSessionInputs) {
            session_store.update_session_inputs(
                &event.session_id,
                &[SessionInputUpdate {
                    delivery: payload.admitted_delivery,
                    id: payload.pending_input_id.clone(),
                    intent: payload.intent.clone(),
                    text: None,
                    queue_position: None,
                }],
            )
        } else {
            Ok(())
        };
        if let Err(error) = updated
            && let Some(logger) = &logger
        {
            logger.warn(
                "Failed to persist session input delivery fallback",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "errorMessage": RuntimeError::from(error).message(),
                        "event": "session_input.delivery_change_failed",
                        "module": "core.runtime",
                        "pendingInputId": payload.pending_input_id,
                        "status": "failed",
                    }),
                )),
            );
        }
        return Ok(());
    }
    if event.type_ == SessionEventType::TurnSteerDiscarded {
        let payload: TurnSteerDiscardedLedgerPayload = read_payload(&event.payload);
        // sendQueuedNow only takes the item out of the queue projection once the execution
        // right is reserved; marking the ledger cancelled here would open a crash-loss window
        // between the removal and the background user message promotion. It stays admitted,
        // and persistUserPrompt then sets promoted atomically; if the process exits first, the
        // resume sweep sets it discarded/session_resumed explicitly.
        if payload.reason.as_deref() == Some("promoted") {
            return Ok(());
        }
        // session_resumed = a restart keeps no queue (a ruling, recorded, not silent); every
        // other user action is cancelled.
        let status = if payload.reason.as_deref() == Some("session_resumed") {
            SettledSessionInputStatus::Discarded
        } else {
            SettledSessionInputStatus::Cancelled
        };
        for pending_input_id in &payload.pending_input_ids {
            let settled =
                if session_store.implements(SessionStoreOptionalMethod::SettleSessionInput) {
                    session_store.settle_session_input(
                        pending_input_id,
                        &event.session_id,
                        status,
                        payload.reason.as_deref(),
                    )
                } else {
                    Ok(())
                };
            if let Err(error) = settled
                && let Some(logger) = &logger
            {
                logger.warn(
                    "Failed to settle session input in ledger",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "errorMessage": RuntimeError::from(error).message(),
                            "event": "session_input.settle_failed",
                            "module": "core.runtime",
                            "pendingInputId": pending_input_id,
                            "status": "failed",
                        }),
                    )),
                );
            }
        }
        return Ok(());
    }

    if event.type_ != SessionEventType::TargetCompletionVerification {
        return Ok(());
    }

    let persisted = (|| -> Result<(), RuntimeError> {
        let timestamp = event.timestamp;
        let payload: TargetCompletionVerificationPayload =
            serde_json::from_value(event.payload.clone())
                .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
        let timeline_part_id = target_completion_verification_timeline_part_id(&payload);
        let existing_timeline =
            read_existing_timeline_timing(runtime, &timeline_part_id, &event.session_id)?;
        let created = existing_timeline
            .and_then(|timing| timing.message_created)
            .unwrap_or(timestamp);
        let started_at = existing_timeline
            .and_then(|timing| timing.part_started)
            .unwrap_or(timestamp);
        if session_store.implements(SessionStoreOptionalMethod::SaveSessionEntry) {
            let mut data = Map::new();
            data.insert("eventId".to_string(), json!(event.id));
            data.insert("payload".to_string(), event.payload.clone());
            data.insert("sequenceNumber".to_string(), json!(event.sequence_number));
            data.insert("traceId".to_string(), json!(event.trace_id));
            if let Some(turn_id) = event.turn_id.as_ref().filter(|turn_id| !turn_id.is_empty()) {
                data.insert("turnId".to_string(), json!(turn_id));
            }
            // The goal verifier's lifecycle is the business fact that restores the UI's
            // rounds and separators; written only into the in-memory eventStore, a cold
            // start would lose the goal iteration / todo grouping.
            session_store.save_session_entry(&SessionEntryInfo {
                id: event.id.clone(),
                session_id: event.session_id.clone(),
                type_: SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION.to_string(),
                touch_session: None,
                time: EntryTime {
                    created: timestamp,
                    updated: timestamp,
                },
                data: Value::Object(data),
            })?;
        }
        let started = payload.status == TargetCompletionVerificationStatus::Started;
        let timeline: TimelinePartDraft = serde_json::from_value(json!({
            "timelineType": "goal_verification",
            "display": "separator",
            "status": payload.status,
            "anchorMessageId": payload.anchor_assistant_message_id,
            "anchorTurnId": payload.anchor_turn_id,
            "targetId": payload.target_id,
            "verificationId": payload.verification_id,
            "goalIteration": payload.goal_iteration,
            "verification": payload.verification,
            "time": {
                "start": started_at,
                "end": if started { None } else { Some(timestamp) },
            },
        }))
        .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
        persist_assistant_timeline_part_for_session(
            runtime,
            PersistAssistantTimelinePartOptions {
                session_id: event.session_id.clone(),
                message_id: Some(target_completion_verification_timeline_message_id(&payload)),
                part_id: Some(timeline_part_id),
                parent_id: payload.anchor_assistant_message_id.clone(),
                created: Some(created),
                completed: if started { None } else { Some(timestamp) },
                finish: serde_json::to_value(payload.status)
                    .ok()
                    .and_then(|status| status.as_str().map(str::to_string)),
                timeline,
                trace_context: trace_context.clone(),
            },
        )?;
        Ok(())
    })();
    if let Err(error) = persisted
        && let Some(logger) = &logger
    {
        logger.warn(
            "Failed to persist target completion verification event",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "session_entry.target_completion_verification.persist_failed",
                    "module": "core.runtime",
                    "sessionEventType": event.type_.as_str(),
                    "status": "failed",
                }),
            )),
        );
    }
    Ok(())
}

/// `targetCompletionVerificationTimelineMessageId(payload)`.
fn target_completion_verification_timeline_message_id(
    payload: &TargetCompletionVerificationPayload,
) -> MessageId {
    create_message_id(Some(&format!(
        "goal_verify_{}",
        target_completion_verification_timeline_key(payload)
    )))
}

/// `targetCompletionVerificationTimelinePartId(payload)`.
fn target_completion_verification_timeline_part_id(
    payload: &TargetCompletionVerificationPayload,
) -> PartId {
    create_part_id(Some(&format!(
        "goal_verify_{}_timeline",
        target_completion_verification_timeline_key(payload)
    )))
}

/// `targetCompletionVerificationTimelineKey(payload)`.
fn target_completion_verification_timeline_key(
    payload: &TargetCompletionVerificationPayload,
) -> String {
    match payload.goal_iteration {
        Some(goal_iteration) => format!("{}_{goal_iteration}", payload.target_id),
        None => payload.verification_id.clone(),
    }
}

/// The timing `readExistingTimelineTiming` answers.
#[derive(Debug, Clone, Copy)]
struct ExistingTimelineTiming {
    message_created: Option<i64>,
    part_started: Option<i64>,
}

/// `readExistingTimelineTiming({ partID, sessionID })`.
fn read_existing_timeline_timing(
    runtime: &AgentRuntime,
    part_id: &PartId,
    session_id: &SessionId,
) -> Result<Option<ExistingTimelineTiming>, RuntimeError> {
    let session_store = runtime.lock().session_store.clone();
    let Some(session_store) = session_store else {
        return Ok(None);
    };
    let messages = session_store.messages(session_id)?;
    for message in &messages {
        let Some(part) = message
            .parts
            .iter()
            .find(|candidate| candidate.ids().0 == part_id)
        else {
            continue;
        };
        let MessagePart::Timeline(timeline) = part else {
            continue;
        };
        return Ok(Some(ExistingTimelineTiming {
            message_created: Some(message.info.created()),
            part_started: serde_json::to_value(timeline).ok().and_then(|timeline| {
                timeline
                    .get("time")
                    .and_then(|time| time.get("start"))
                    .and_then(Value::as_i64)
            }),
        }));
    }
    Ok(None)
}

/// `notifyEventSinks(event, traceContext)`: each sink in insertion order, called with the
/// lock released. The contracts' `SessionEventSink::on_session_event` cannot fail (it
/// returns nothing), so the original's `catch` that logs "Session event sink failed" and goes
/// on with the next sink has no Rust input.
pub fn notify_event_sinks(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    _trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let event_sinks = runtime.lock().event_sinks.clone();
    for sink in &event_sinks {
        sink.on_session_event(event);
    }
    Ok(())
}

/// Whether the session is in the persistent store (the first input, external activity, the
/// launch turn of a direct start, or a cold resume has written a row). The protocol layer's
/// session record takes it as the fact of "draft" (bootstrap's `onSessionEvent` aligns it
/// once per event), instead of each command handler reading `record.persistence`.
pub fn is_session_persisted(runtime: &AgentRuntime) -> bool {
    runtime.lock().session_persisted
}

/// `ensureSessionPersisted(input, traceContext)`.
pub fn ensure_session_persisted(
    runtime: &AgentRuntime,
    input: &str,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    {
        let internal = runtime.lock();
        if internal.session_store.is_none() || internal.session_persisted {
            return Ok(());
        }
    }
    let key = runtime_key(runtime);
    let created = {
        let mut pending = pending_session_persistence()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(outcome) = pending.get(&key) {
            let outcome = outcome.clone();
            drop(pending);
            return outcome.wait(&CancelToken::new())?;
        }
        // App sampling can run beside the first turn; the creation of one task must be
        // merged, so no row is inserted twice and no model configuration overwritten.
        let outcome = SessionPersistenceOutcome::new();
        pending.insert(key, outcome.clone());
        outcome
    };
    let result = persist_session(runtime, input, trace_context);
    pending_session_persistence()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
    created.resolve(result.clone());
    result
}

/// `persistSession(input, traceContext)`.
fn persist_session(
    runtime: &AgentRuntime,
    input: &str,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (session_store, logger, session_id) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.logger.clone(),
            internal.session_id.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return Ok(());
    };
    if runtime.lock().session_persisted {
        return Ok(());
    }

    let started_at = now_ms();
    let mut phase = "session_store.create";
    if let Some(logger) = &logger {
        logger.info(
            "Session persistence started",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session.persistence.started",
                    "module": "core.runtime",
                    "sessionId": session_id,
                    "status": "started",
                }),
            )),
        );
    }

    let result = (|| -> Result<(), RuntimeError> {
        let create_input = {
            let internal = runtime.lock();
            let directory = internal.working_directory.clone();
            // bootstrap normalizes the execution cwd with path.resolve; that value used to
            // be written into session.path/directory as well, losing the trailing `/` of a
            // local workspacePath. A cold resume then looked up the provider registry by the
            // exact workspaceKey and landed on another identity. Persistence must keep the
            // protocol's entry path.
            let persisted_workspace_path = internal
                .config
                .workspace_path
                .clone()
                .unwrap_or_else(|| directory.clone());
            let workspace_identity = internal
                .config
                .memory
                .as_ref()
                .and_then(|memory| memory.workspace_identity.as_deref())
                .map(|identity| {
                    identity
                        .trim_matches(zc_json::number::is_js_whitespace)
                        .to_string()
                });
            CreateSessionInput {
                id: internal.session_id.clone(),
                project_id: project_id_from_directory(&directory),
                // The memory workspaceIdentity is an opaque isolation key given from
                // upstream. It is only branded here; an id generator that rewrites the
                // string must not be called, or the memory root drifts after a resume.
                workspace_id: internal
                    .config
                    .workspace_identity
                    .clone()
                    .or(workspace_identity),
                parent_id: internal.config.parent_session_id.clone(),
                trace_id: Some(trace_context.trace_id.clone()),
                task_type: internal.config.task_type,
                slug: slugify(&internal.session_id),
                directory: persisted_workspace_path.clone(),
                path: Some(persisted_workspace_path),
                title: title_from_input(input),
                title_source: Some(SessionTitleSource::FirstInput),
                title_message_id: None,
                version: internal.app_version.clone(),
                share_url: None,
                permission: Some(PermissionRuleset {
                    mode: Some(internal.config.mode.unwrap_or(CollaborationMode::Build)),
                    ..PermissionRuleset::default()
                }),
                time: None,
            }
        };
        let title = create_input.title.clone();
        session_store.create_session(&create_input)?;
        // The initial model used to be written only into the first user message, never as
        // a stable session selection. A cold resume reading back from the last assistant
        // got only provider/model, the required reasoning was lost, and a subagent could not
        // create its Model before hydration. The full selection is fixed when the session is
        // created; later explicit switches overwrite the same stable entry.
        phase = "session_model_selection";
        if let Some(initial_selection) = get_session_model_selection(runtime) {
            persist_runtime_model_selection(runtime, &initial_selection)?;
        }
        phase = "session_shell_snapshot";
        persist_session_shell_environment_snapshot(runtime, trace_context);
        phase = "session_execution_state";
        if session_store.implements(SessionStoreOptionalMethod::SaveSessionEntry) {
            let state = read_runtime_execution_state(runtime);
            session_store.save_session_entry(&build_execution_state_entry(
                &session_id,
                &state,
                now_ms(),
            ))?;
        }
        // When `/workflow` is the first turn, activation precedes persistence (launch.md,
        // "On demand: activation"); the entry is written here.
        write_dynamic_workflow_activation_entry_if_activated(runtime)?;
        runtime.lock().session_persisted = true;
        if let Some(logger) = &logger {
            logger.debug(
                "Session persisted",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "session.persisted",
                        "module": "core.runtime",
                        "status": "completed",
                    }),
                )),
            );
        }
        // The first_input title used to be written into the sessionStore without an
        // appendEvent, so downstream (the task index sqlite syncer of the z-code services
        // layer) never got session.titleUpdated and the sidebar showed "New session" until
        // the background LLM generated a title. This event with source="first_input" lets
        // the syncers of desktop / web / mobile take the same converging path.
        phase = "session_title_event";
        let event = create_event(
            runtime,
            SessionEventType::SessionTitleUpdated,
            json!({
                "previousTitle": "",
                "source": "first_input",
                "title": title,
            }),
            trace_context,
        );
        append_event(runtime, event, trace_context)?;
        if let Some(logger) = &logger {
            logger.info(
                "Session persistence completed",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "durationMs": now_ms() - started_at,
                        "event": "session.persistence.completed",
                        "module": "core.runtime",
                        "sessionId": session_id,
                        "status": "completed",
                    }),
                )),
            );
        }
        Ok(())
    })();
    if let Err(error) = &result
        && let Some(logger) = &logger
    {
        logger.warn(
            "Session persistence failed",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "durationMs": now_ms() - started_at,
                    "errorMessage": error.message(),
                    "event": "session.persistence.failed",
                    "module": "core.runtime",
                    "phase": phase,
                    "sessionId": session_id,
                    "status": "failed",
                }),
            )),
        );
    }
    result
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `events.*`).
#[cfg(test)]
mod runtime_tests {
    use serde_json::json;
    use zc_contracts::events::session_events::SessionEventType;

    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn a_new_session_is_not_persisted() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert!(!is_session_persisted(&runtime));
    }

    #[test]
    fn create_event_carries_the_session_and_the_trace() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let event = create_event(
            &runtime,
            SessionEventType::ModelNetworkStatus,
            json!({ "status": "idle" }),
            &test_trace(),
        );
        assert_eq!(event.type_, SessionEventType::ModelNetworkStatus);
        assert_eq!(
            event.session_id,
            "sess_00000000-0000-4000-8000-000000000001"
        );
        assert_eq!(event.trace_id, "trace-1");
        assert_eq!(event.turn_id.as_deref(), Some("turn-1"));
        assert_eq!(event.sequence_number, 0);
        assert_eq!(event.payload, json!({ "status": "idle" }));
    }
}
