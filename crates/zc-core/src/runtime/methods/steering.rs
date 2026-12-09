//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/steering.ts` (1445 lines): the
//! active turn's steering state (begin, reserve, release, finish), steer and deferred inputs,
//! the pending-input queue (reserve, promote, remove, edit, reorder, clear, discard), the queue
//! settings events, `emitModelSelected` / `emitModeChanged`, and the inline guide drain.
//!
//! Differences from the TypeScript (each one forced by the promise rule of
//! `lanes/t5/STATUS.md` section 2):
//! - The active turn lives by value inside the runtime's lock (`internal.active_turn`). The
//!   original's object identity `this.activeTurn === activeTurn` is the equality of the turn
//!   id (`is_current_active_turn`); a mutation of a captured `activeTurn` after an await is a
//!   mutation of `internal.active_turn` when it is still the same turn (when it is not, the
//!   original mutates a detached object nobody reads again, so nothing is lost).
//! - `beginActiveTurn` and `reserveTurnStart` throw in the original; here they return
//!   `Result<_, RuntimeError>`. The trait declarations in `internal_methods.rs` return the bare
//!   value; request R-T11-3 asks for the `Result`.
//! - `steerTurn` calls `acceptSubmissionModelSelection` (an async function whose synchronous
//!   prefix runs before the push, its remainder awaited after `appendEvent`) as one blocking
//!   call before the push; the push happens only while the turn is still active (otherwise
//!   the original pushes into a detached object), and its result is returned after
//!   `appendEvent`, as the original's `await selectionAccepted`.
//! - `pendingInputReservations` is an insertion-ordered `Vec<(id, reservation)>` (internal.rs).
//! - The runtime's `PendingTurnAttachment` (queue) and `TurnAttachment` (resolver) have the same
//!   eight fields; the original passes one for the other structurally, the port converts
//!   field by field (`pending_to_turn_attachments`).

// Unwrapped whole (third run, 2026-12-08): every function of steering.ts compiles; only the
// test over the runtime runs over the fixture runtime (tenth run).

use serde_json::{Map, Value, json};
use zc_contracts::TurnId;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{
    CreateSessionEventOptions, SessionEvent, SessionEventType, create_session_event,
};
use zc_contracts::interfaces::session_port::{TurnSteerRejectReason, TurnSteerResult};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::SystemClock;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::internal::AgentRuntimeInternal;
use crate::runtime::internal_methods::{
    BeginActiveTurnOptions, EmitModelSelectedOptions, FollowupMode, RejectTurnSteerOptions,
    SetFollowupModeOptions, SetQueueAutoDrainOptions,
};
use crate::runtime::methods::events::append_event;
use crate::runtime::methods::runtime_model::{CreateRuntimeModelInput, create_runtime_model};
use crate::runtime::methods::turn_model::record_published_model_selection;
use crate::runtime::model_selection::clone_model_selection;
use crate::runtime::types::{
    ActiveTurnKind, ActiveTurnStartReservation, ActiveTurnSteeringState, RuntimeError,
};

use crate::runtime::deps::create_query_id;
use crate::runtime::helpers::steering::{
    MAX_TURN_STEER_INPUT_BYTES, measure_utf8_bytes, preview_input,
};
use crate::runtime::internal_methods::SteerInputArg;
use crate::runtime::internal_turn_methods::{PersistUserPromptOptions, SteerDelivery};
use crate::runtime::methods::turn_model::{
    AcceptSubmissionModelExecution, accept_submission_model_selection,
};
use crate::runtime::types::ModelExecutionSelectionScope;
use zc_contracts::QueryId;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::{
    AdmittedDelivery, PendingTurnInput, TurnSteerInput, TurnSteerModelSelectionScope,
};

use crate::agent::message_history::{
    RuntimeMessageEntry, create_runtime_user_entry, real_user_runtime_metadata,
};
use crate::agent::runtime_input_presentation::runtime_input_metadata;
use crate::agent::turn_state::{TurnAttachment, TurnAttachmentSourceKind, TurnAttachmentType};
use crate::runtime::deps::create_message_id;
use crate::runtime::helpers::attachments::{ResolveAttachmentOptions, resolve_turn_attachments};
use crate::runtime::helpers::conversation::build_user_content_from_turn;
use crate::runtime::helpers::conversation_quotes::with_conversation_quotes;
use crate::runtime::internal_methods::EmitModeChangedOptions;
use crate::runtime::internal_methods::{
    DiscardPendingInputOptions, DiscardPendingInputReason, DrainPendingInputOptions,
    EditPendingInputByIdOptions, FallbackPendingGuidesToQueueOptions, PendingInputRemovalReason,
    PendingInputReservationOptions, RemovePendingInputByIdOptions, ReorderPendingInputOptions,
};
use crate::runtime::methods::config::on_runtime::{get_mode, get_plan_enabled};
use crate::runtime::methods::events::create_event;
use crate::runtime::methods::message_persistence::{persist_user_prompt, rebuild_projection};
use crate::runtime::permission_grant_recovery::{
    recover_pending_permission_grant, unpublished_permission_grants_has,
};
use crate::runtime::types::DrainedPendingInputDiagnostics;
use zc_contracts::MessageId;
use zc_contracts::interfaces::session_port::{
    AttachmentSourceKind, PendingSteerInputInfo, PendingTurnAttachment, PendingTurnAttachmentType,
    TurnSteerCommandKind, TurnSteerDeliveryMode,
};
use zc_contracts::interfaces::session_store_port::{
    SessionInputStatus, SessionInputUpdate, SettledSessionInputStatus,
};

// ---------------------------------------------------------------------------------------
// Local helpers of the port.
// ---------------------------------------------------------------------------------------

/// `this.activeTurn === activeTurn` (identity by turn id, see the header).
fn is_current_active_turn(
    internal: &AgentRuntimeInternal,
    active_turn: &ActiveTurnSteeringState,
) -> bool {
    internal
        .active_turn
        .as_ref()
        .is_some_and(|current| current.turn_id == active_turn.turn_id)
}

/// The current active turn when it is the captured one (for a mutation after an await).
fn current_active_turn_mut<'a>(
    internal: &'a mut AgentRuntimeInternal,
    turn_id: &TurnId,
) -> Option<&'a mut ActiveTurnSteeringState> {
    internal
        .active_turn
        .as_mut()
        .filter(|current| &current.turn_id == turn_id)
}

/// `createSessionEvent(type, this.sessionId, payload, { traceId, turnId })`.
fn new_session_event(
    runtime: &AgentRuntime,
    type_: SessionEventType,
    payload: Value,
    trace_id: &str,
    turn_id: Option<TurnId>,
) -> SessionEvent {
    let session_id = runtime.lock().session_id.clone();
    create_session_event(
        &SystemClock::new(),
        type_,
        &session_id,
        &payload,
        CreateSessionEventOptions {
            turn_id,
            trace_id: Some(trace_id.to_owned()),
            sequence_number: None,
        },
    )
}

/// `this.logger?.debug(message, { ...traceContextToLogContext(trace), ...fields })`.
fn log_debug(runtime: &AgentRuntime, message: &str, trace_context: &TraceContext, fields: Value) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.debug(message, Some(&trace_log_context(trace_context, fields)));
    }
}

/// `this.logger?.warn(...)`.
fn log_warn(runtime: &AgentRuntime, message: &str, trace_context: &TraceContext, fields: Value) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.warn(message, Some(&trace_log_context(trace_context, fields)));
    }
}

/// Inserts `key: value` when `value` is `Some` (the original's `...(x ? { x } : {})`).
fn put_opt<T: serde::Serialize>(map: &mut Map<String, Value>, key: &str, value: Option<&T>) {
    if let Some(value) = value {
        map.insert(key.to_owned(), json!(value));
    }
}

/// `pendingInputReservations.get(id)`.
fn reservation_of(internal: &AgentRuntimeInternal, pending_input_id: &str) -> Option<String> {
    internal
        .pending_input_reservations
        .iter()
        .find(|(id, _)| id == pending_input_id)
        .map(|(_, reservation)| reservation.clone())
}

/// `pendingInputReservations.set(id, reservation)` (keeps the insertion slot of an id).
fn set_reservation(internal: &mut AgentRuntimeInternal, pending_input_id: &str, reservation: &str) {
    if let Some(slot) = internal
        .pending_input_reservations
        .iter_mut()
        .find(|(id, _)| id == pending_input_id)
    {
        slot.1 = reservation.to_owned();
    } else {
        internal
            .pending_input_reservations
            .push((pending_input_id.to_owned(), reservation.to_owned()));
    }
}

/// `pendingInputReservations.delete(id)`.
fn delete_reservation(internal: &mut AgentRuntimeInternal, pending_input_id: &str) {
    internal
        .pending_input_reservations
        .retain(|(id, _)| id != pending_input_id);
}

/// The structural use of `PendingTurnAttachment[]` as `TurnAttachment[]` (same fields).
fn pending_to_turn_attachments(attachments: &[PendingTurnAttachment]) -> Vec<TurnAttachment> {
    attachments
        .iter()
        .map(|attachment| TurnAttachment {
            type_: match attachment.type_ {
                PendingTurnAttachmentType::File => TurnAttachmentType::File,
                PendingTurnAttachmentType::Image => TurnAttachmentType::Image,
                PendingTurnAttachmentType::Video => TurnAttachmentType::Video,
                PendingTurnAttachmentType::Pdf => TurnAttachmentType::Pdf,
                PendingTurnAttachmentType::Url => TurnAttachmentType::Url,
            },
            path: attachment.path.clone(),
            content: attachment.content.clone(),
            source_kind: attachment.source_kind.map(|kind| match kind {
                AttachmentSourceKind::ClipboardText => TurnAttachmentSourceKind::ClipboardText,
                AttachmentSourceKind::TopicHistory => TurnAttachmentSourceKind::TopicHistory,
            }),
            message_count: attachment.message_count,
            filename: attachment.filename.clone(),
            mime_type: attachment.mime_type.clone(),
            size_bytes: attachment.size_bytes,
        })
        .collect()
}

/// The wire value of `"user_removed" | "promoted"`.
fn removal_reason_str(reason: PendingInputRemovalReason) -> &'static str {
    match reason {
        PendingInputRemovalReason::UserRemoved => "user_removed",
        PendingInputRemovalReason::Promoted => "promoted",
    }
}

/// `admittedDelivery: delivery` (the two literal unions share their "guide" / "queue" members).
fn admitted_of(delivery: TurnSteerDeliveryMode) -> AdmittedDelivery {
    match delivery {
        TurnSteerDeliveryMode::Guide => AdmittedDelivery::Guide,
        TurnSteerDeliveryMode::Queue => AdmittedDelivery::Queue,
    }
}

/// `typeof input === "string" ? { input } : input`.
fn steer_request(input: SteerInputArg) -> TurnSteerInput {
    match input {
        SteerInputArg::Text(input) => TurnSteerInput {
            model_selection_scope: None,
            highspeed_fallback_selection: None,
            input,
            input_id: None,
            query_id: None,
            expected_turn_id: None,
            command_kind: None,
            source: None,
            input_presentation: None,
            delivery: None,
            intent: None,
            attachments: None,
            pending_input_id: None,
            trace_context: None,
            tool_disallowlist: None,
        },
        SteerInputArg::Input(request) => *request,
    }
}

/// The `modelExecution` argument of `acceptSubmissionModelSelection`.
fn submission_model_execution(request: &TurnSteerInput) -> Option<AcceptSubmissionModelExecution> {
    request
        .model_selection_scope
        .map(|scope| AcceptSubmissionModelExecution {
            selection_scope: Some(match scope {
                TurnSteerModelSelectionScope::Execution => ModelExecutionSelectionScope::Execution,
            }),
            selection_fallback: None,
            highspeed_fallback_selection: request.highspeed_fallback_selection.clone(),
        })
}

// ---------------------------------------------------------------------------------------
// The original, in its order.
// ---------------------------------------------------------------------------------------

/// `hasSteerInput(request)`.
fn has_steer_input(request: &TurnSteerInput) -> bool {
    !request.input.trim().is_empty()
        || request
            .attachments
            .as_ref()
            .is_some_and(|items| !items.is_empty())
        || request
            .intent
            .as_ref()
            .and_then(|intent| intent.conversation_quotes.as_ref())
            .is_some_and(|quotes| !quotes.is_empty())
}

/// `steerTurn(input)`.
pub fn steer_turn(
    runtime: &AgentRuntime,
    input: SteerInputArg,
) -> Result<TurnSteerResult, RuntimeError> {
    let request = steer_request(input);
    let active_turn = runtime.lock().active_turn.clone();
    let input_size = measure_utf8_bytes(&request.input);
    let input_preview = preview_input(&request.input);

    // An attachment input may have no text; the old check looked only at `input`, so an
    // accepted attachment could not reach the authoritative queue.
    if !has_steer_input(&request) {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::EmptyInput,
            RejectTurnSteerOptions {
                active_turn: active_turn.as_ref(),
                expected_turn_id: request.expected_turn_id.clone(),
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: request.trace_context.clone(),
            },
        );
    }

    if input_size > MAX_TURN_STEER_INPUT_BYTES {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::InputTooLarge,
            RejectTurnSteerOptions {
                active_turn: active_turn.as_ref(),
                expected_turn_id: request.expected_turn_id.clone(),
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: request.trace_context.clone(),
            },
        );
    }

    let Some(active_turn) = active_turn else {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::NoActiveTurn,
            RejectTurnSteerOptions {
                active_turn: None,
                expected_turn_id: request.expected_turn_id.clone(),
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: request.trace_context.clone(),
            },
        );
    };

    if request
        .expected_turn_id
        .as_ref()
        .is_some_and(|expected| expected != &active_turn.turn_id)
    {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::ExpectedTurnMismatch,
            RejectTurnSteerOptions {
                active_turn: Some(&active_turn),
                expected_turn_id: request.expected_turn_id.clone(),
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: request.trace_context.clone(),
            },
        );
    }

    if !active_turn.steerable {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::TurnNotSteerable,
            RejectTurnSteerOptions {
                active_turn: Some(&active_turn),
                expected_turn_id: request.expected_turn_id.clone(),
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: request.trace_context.clone(),
            },
        );
    }

    let query_id: QueryId = request
        .query_id
        .clone()
        .or_else(|| request.input_id.clone())
        .unwrap_or_else(create_query_id);
    let command_kind = request.command_kind;
    let source = request.source;
    let delivery = request.delivery;
    let tool_disallowlist = request.tool_disallowlist.clone();
    let queue_position = active_turn.pending_inputs.len();
    let intent = request.intent.clone().map(|mut intent| {
        intent.admitted_delivery = request
            .delivery
            .map(admitted_of)
            .unwrap_or(intent.admitted_delivery);
        intent.queue_position = Some(queue_position as i64);
        intent
    });
    let pending_input_id = match request.pending_input_id.clone().or_else(|| {
        request
            .intent
            .as_ref()
            .map(|intent| intent.queue_item_id.clone())
    }) {
        Some(id) => id,
        None => create_pending_input_id(runtime, &active_turn.turn_id),
    };
    let pending_input = PendingTurnInput {
        id: pending_input_id,
        input: request.input.clone(),
        queued_at: zc_rt::Clock::wall_ms(&SystemClock::new()),
        trace_id: active_turn.trace_context.trace_id.clone(),
        query_id: Some(query_id.clone()),
        command_kind,
        source,
        input_presentation: request.input_presentation,
        delivery,
        intent: intent.clone(),
        attachments: request.attachments.clone(),
        tool_disallowlist: tool_disallowlist.clone(),
        turn_id: active_turn.turn_id.clone(),
    };
    let selection_accepted = accept_submission_model_selection(
        runtime,
        intent.as_ref(),
        &active_turn.trace_context,
        submission_model_execution(&request).as_ref(),
    );
    let (queue_length, workflow_blocked_reminder) = {
        let mut internal = runtime.lock();
        let reminder = internal.workflow_blocked_reminder.clone();
        match current_active_turn_mut(&mut internal, &active_turn.turn_id) {
            Some(current) => {
                current.pending_inputs.push(pending_input.clone());
                (current.pending_inputs.len(), reminder)
            }
            None => (active_turn.pending_inputs.len() + 1, reminder),
        }
    };
    // A steer the user typed (coordinator, mailbox and tool follow-ups also come through
    // here and do not count): as with a prompt, every run owing a decision gets a fresh
    // pair of reminders.
    if request.input_presentation == Some(RuntimeInputPresentation::UserSteer)
        && let Some(reminder) = workflow_blocked_reminder
    {
        reminder.user_spoke();
    }
    let mut payload = Map::new();
    put_opt(&mut payload, "inputId", request.input_id.as_ref());
    payload.insert("queryId".into(), json!(query_id));
    payload.insert("pendingInputId".into(), json!(pending_input.id));
    payload.insert("input".into(), json!(pending_input.input));
    payload.insert("inputPreview".into(), json!(input_preview));
    payload.insert("inputSize".into(), json!(input_size));
    put_opt(&mut payload, "commandKind", command_kind.as_ref());
    put_opt(&mut payload, "source", source.as_ref());
    put_opt(
        &mut payload,
        "inputPresentation",
        request.input_presentation.as_ref(),
    );
    put_opt(&mut payload, "delivery", delivery.as_ref());
    put_opt(&mut payload, "intent", intent.as_ref());
    put_opt(&mut payload, "toolDisallowlist", tool_disallowlist.as_ref());
    payload.insert("targetTurnId".into(), json!(active_turn.turn_id));
    payload.insert("queueLength".into(), json!(queue_length));
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerQueued,
        Value::Object(payload),
        &active_turn.trace_context.trace_id,
        Some(active_turn.turn_id.clone()),
    );
    append_event(runtime, event, &active_turn.trace_context)?;
    selection_accepted?;
    let mut fields = json!({
        "activeTurnKind": active_turn_kind_str(active_turn.kind),
        "activeTurnSteerable": active_turn.steerable,
        "inputId": request.input_id,
        "queryId": query_id,
        "event": "turn.steer.queued",
        "expectedTurnId": request.expected_turn_id,
        "inputPreview": input_preview,
        "inputSize": input_size,
        "module": "core.runtime",
        "pendingInputId": pending_input.id,
        "queueLength": queue_length,
        "status": "waiting",
        "targetTurnId": active_turn.turn_id,
    });
    if let Some(object) = fields.as_object_mut() {
        put_opt(object, "source", source.as_ref());
        put_opt(
            object,
            "inputPresentation",
            request.input_presentation.as_ref(),
        );
    }
    log_debug(
        runtime,
        "Turn steer queued",
        &active_turn.trace_context,
        fields,
    );

    Ok(TurnSteerResult::Queued {
        pending_input_id: pending_input.id,
        queue_length: queue_length as i64,
        turn_id: active_turn.turn_id,
    })
}

/// `enqueueDeferredInput(input)`.
pub fn enqueue_deferred_input(
    runtime: &AgentRuntime,
    input: SteerInputArg,
) -> Result<TurnSteerResult, RuntimeError> {
    let request = steer_request(input);
    let input_size = measure_utf8_bytes(&request.input);
    let input_preview = preview_input(&request.input);
    let trace_context = request
        .trace_context
        .clone()
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());

    if !has_steer_input(&request) {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::EmptyInput,
            RejectTurnSteerOptions {
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: Some(trace_context),
                ..RejectTurnSteerOptions::default()
            },
        );
    }

    if input_size > MAX_TURN_STEER_INPUT_BYTES {
        return reject_turn_steer(
            runtime,
            TurnSteerRejectReason::InputTooLarge,
            RejectTurnSteerOptions {
                input_preview: Some(input_preview),
                input_size: Some(input_size),
                trace_context: Some(trace_context),
                ..RejectTurnSteerOptions::default()
            },
        );
    }

    let target_turn_id: TurnId = {
        let internal = runtime.lock();
        internal
            .active_turn
            .as_ref()
            .map(|turn| turn.turn_id.clone())
            .or_else(|| internal.latest_assistant_turn_id.clone())
            .or_else(|| trace_context.turn_id.clone())
            .unwrap_or_else(|| TurnId::from("deferred"))
    };
    let query_id: QueryId = request
        .query_id
        .clone()
        .or_else(|| request.input_id.clone())
        .unwrap_or_else(create_query_id);
    let command_kind = request.command_kind;
    let source = request.source;
    let delivery = request.delivery.unwrap_or(TurnSteerDeliveryMode::Queue);
    let tool_disallowlist = request.tool_disallowlist.clone();
    let pending_input_id = match request.pending_input_id.clone().or_else(|| {
        request
            .intent
            .as_ref()
            .map(|intent| intent.queue_item_id.clone())
    }) {
        Some(id) => id,
        None => create_pending_input_id(runtime, &target_turn_id),
    };
    let projection = rebuild_projection(runtime)?;
    let queue_length = projection.pending_steer_inputs.len() + 1;
    let intent = request.intent.clone().map(|mut intent| {
        intent.admitted_delivery = admitted_of(delivery);
        intent.queue_position = Some((queue_length - 1) as i64);
        intent
    });
    let mut payload = Map::new();
    put_opt(&mut payload, "inputId", request.input_id.as_ref());
    payload.insert("queryId".into(), json!(query_id));
    payload.insert("pendingInputId".into(), json!(pending_input_id));
    payload.insert("input".into(), json!(request.input));
    payload.insert("inputPreview".into(), json!(input_preview));
    payload.insert("inputSize".into(), json!(input_size));
    put_opt(&mut payload, "commandKind", command_kind.as_ref());
    put_opt(&mut payload, "source", source.as_ref());
    put_opt(
        &mut payload,
        "inputPresentation",
        request.input_presentation.as_ref(),
    );
    payload.insert("delivery".into(), json!(delivery));
    put_opt(&mut payload, "intent", intent.as_ref());
    put_opt(&mut payload, "toolDisallowlist", tool_disallowlist.as_ref());
    payload.insert("targetTurnId".into(), json!(target_turn_id));
    payload.insert("queueLength".into(), json!(queue_length));
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerQueued,
        Value::Object(payload),
        &trace_context.trace_id,
        Some(target_turn_id.clone()),
    );
    append_event(runtime, event, &trace_context)?;
    accept_submission_model_selection(
        runtime,
        intent.as_ref(),
        &trace_context,
        submission_model_execution(&request).as_ref(),
    )?;
    log_debug(
        runtime,
        "Deferred input queued",
        &trace_context,
        json!({
            "delivery": delivery,
            "event": "turn.deferred_input.queued",
            "inputId": request.input_id,
            "inputPreview": input_preview,
            "inputSize": input_size,
            "module": "core.runtime",
            "pendingInputId": pending_input_id,
            "queueLength": queue_length,
            "status": "waiting",
            "targetTurnId": target_turn_id,
        }),
    );

    Ok(TurnSteerResult::Queued {
        pending_input_id,
        queue_length: queue_length as i64,
        turn_id: target_turn_id,
    })
}

/// `beginActiveTurn(turnId, traceContext, kind, steerable, options?)`.
pub fn begin_active_turn(
    runtime: &AgentRuntime,
    turn_id: &TurnId,
    trace_context: &TraceContext,
    kind: ActiveTurnKind,
    steerable: bool,
    options: Option<BeginActiveTurnOptions>,
) -> Result<ActiveTurnSteeringState, RuntimeError> {
    let mut internal = runtime.lock();
    if let Some(active) = internal.active_turn.as_ref() {
        return Err(create_turn_in_progress_error(
            kind,
            &active.turn_id,
            turn_id,
        ));
    }
    if let Some(reservation) = internal.active_turn_start_reservation.as_ref()
        && &reservation.turn_id != turn_id
    {
        return Err(create_turn_in_progress_error(
            kind,
            &reservation.turn_id,
            turn_id,
        ));
    }

    let active_turn = ActiveTurnSteeringState {
        goal_state_change_reminder_deferral_open: false,
        kind,
        pending_goal_state_change_reminder: None,
        pending_inputs: Vec::new(),
        steerable,
        trace_context: trace_context.clone(),
        turn_id: turn_id.clone(),
        input_id: options.and_then(|options| options.input_id),
    };
    internal.active_turn_start_reservation = None;
    internal.active_turn = Some(active_turn.clone());
    Ok(active_turn)
}

/// `reserveTurnStart(turnId, traceContext, kind)`.
pub fn reserve_turn_start(
    runtime: &AgentRuntime,
    turn_id: &TurnId,
    trace_context: &TraceContext,
    kind: ActiveTurnKind,
) -> Result<(), RuntimeError> {
    let mut internal = runtime.lock();
    if let Some(active) = internal.active_turn.as_ref() {
        return Err(create_turn_in_progress_error(
            kind,
            &active.turn_id,
            turn_id,
        ));
    }
    if let Some(reservation) = internal.active_turn_start_reservation.as_ref() {
        return Err(create_turn_in_progress_error(
            kind,
            &reservation.turn_id,
            turn_id,
        ));
    }
    internal.active_turn_start_reservation = Some(ActiveTurnStartReservation {
        kind,
        trace_context: trace_context.clone(),
        turn_id: turn_id.clone(),
    });
    Ok(())
}

/// `releaseTurnStart(turnId)`.
pub fn release_turn_start(runtime: &AgentRuntime, turn_id: &TurnId) {
    let mut internal = runtime.lock();
    if internal
        .active_turn_start_reservation
        .as_ref()
        .is_some_and(|reservation| &reservation.turn_id == turn_id)
    {
        internal.active_turn_start_reservation = None;
    }
}

/// `finishActiveTurn(activeTurn)`.
pub fn finish_active_turn(runtime: &AgentRuntime, active_turn: Option<&ActiveTurnSteeringState>) {
    let mut internal = runtime.lock();
    if let Some(active_turn) = active_turn
        && is_current_active_turn(&internal, active_turn)
    {
        internal.active_turn = None;
    }
}

/// `createPendingInputId(turnId)`.
pub fn create_pending_input_id(runtime: &AgentRuntime, turn_id: &TurnId) -> String {
    let mut internal = runtime.lock();
    internal.pending_input_sequence += 1;
    format!("pending_{}_{}", turn_id, internal.pending_input_sequence)
}

/// The string of an `ActiveTurnKind` (`"regular" | "compact" | "rewind"`).
fn active_turn_kind_str(kind: ActiveTurnKind) -> &'static str {
    match kind {
        ActiveTurnKind::Regular => "regular",
        ActiveTurnKind::Compact => "compact",
        ActiveTurnKind::Rewind => "rewind",
    }
}

/// `createTurnInProgressError(kind, activeTurnId, nextTurnId)`.
fn create_turn_in_progress_error(
    kind: ActiveTurnKind,
    active_turn_id: &TurnId,
    next_turn_id: &TurnId,
) -> RuntimeError {
    RuntimeError::from(create_core_error(
        CoreErrorType::TurnInProgress,
        &format!(
            "Cannot start {} turn while another turn is active",
            active_turn_kind_str(kind)
        ),
        Some(CreateCoreErrorOptions {
            context: json!({
                "activeTurnId": active_turn_id,
                "nextTurnId": next_turn_id,
            })
            .as_object()
            .cloned(),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// `rejectTurnSteer(reason, options)`.
pub fn reject_turn_steer(
    runtime: &AgentRuntime,
    reason: TurnSteerRejectReason,
    options: RejectTurnSteerOptions<'_>,
) -> Result<TurnSteerResult, RuntimeError> {
    let trace_context = options
        .active_turn
        .map(|turn| turn.trace_context.clone())
        .or_else(|| options.trace_context.clone())
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
    let active_turn_id = options.active_turn.map(|turn| turn.turn_id.clone());
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerRejected,
        json!({
            "activeTurnId": active_turn_id,
            "expectedTurnId": options.expected_turn_id,
            "inputPreview": options.input_preview,
            "inputSize": options.input_size,
            "reason": reason,
        }),
        &trace_context.trace_id,
        active_turn_id.clone(),
    );
    append_event(runtime, event, &trace_context)?;
    log_debug(
        runtime,
        "Turn steer rejected",
        &trace_context,
        json!({
            "activeQueueLength": options.active_turn.map(|turn| turn.pending_inputs.len()),
            "activeTurnId": active_turn_id,
            "activeTurnKind": options.active_turn.map(|turn| active_turn_kind_str(turn.kind)),
            "activeTurnSteerable": options.active_turn.map(|turn| turn.steerable),
            "event": "turn.steer.rejected",
            "expectedTurnId": options.expected_turn_id,
            "inputPreview": options.input_preview,
            "inputSize": options.input_size,
            "module": "core.runtime",
            "reason": reason,
            "status": "completed",
        }),
    );
    Ok(TurnSteerResult::Rejected {
        active_turn_id,
        reason,
    })
}

/// `hasPendingInput(activeTurn)`.
pub fn has_pending_input(runtime: &AgentRuntime, active_turn: &ActiveTurnSteeringState) -> bool {
    let internal = runtime.lock();
    internal
        .active_turn
        .as_ref()
        .is_some_and(|current| current.turn_id == active_turn.turn_id)
        && internal
            .active_turn
            .as_ref()
            .is_some_and(|current| !current.pending_inputs.is_empty())
}

/// `pendingInputDelivery(pendingInput)`: `"guide" | "queue"`.
fn pending_input_delivery(pending_input: Option<&PendingTurnInput>) -> TurnSteerDeliveryMode {
    let guide = match pending_input.and_then(|input| input.delivery) {
        Some(delivery) => delivery == TurnSteerDeliveryMode::Guide,
        None => pending_input
            .and_then(|input| input.intent.as_ref())
            .is_some_and(|intent| intent.admitted_delivery == AdmittedDelivery::Guide),
    };
    if guide {
        TurnSteerDeliveryMode::Guide
    } else {
        TurnSteerDeliveryMode::Queue
    }
}

/// `firstInlineGuideIndex(activeTurn)`.
fn first_inline_guide_index(active_turn: &ActiveTurnSteeringState) -> Option<usize> {
    // pendingInputs carries both the future queue and current-turn guides; looking only at
    // the head let an earlier ordinary message block a later explicit guide forever. The
    // delivery is the consuming lane; admission FIFO holds only inside the guide
    // subsequence, ordinary queue items stay where they are for the outer promotion.
    active_turn.pending_inputs.iter().position(|pending_input| {
        pending_input.command_kind != Some(TurnSteerCommandKind::SendGoalCommand)
            && pending_input.command_kind != Some(TurnSteerCommandKind::Compact)
            && pending_input_delivery(Some(pending_input)) == TurnSteerDeliveryMode::Guide
    })
}

/// `hasInlineGuidePendingInput(activeTurn)`.
pub fn has_inline_guide_pending_input(
    runtime: &AgentRuntime,
    active_turn: &ActiveTurnSteeringState,
) -> bool {
    let internal = runtime.lock();
    // The live state of the captured turn (its pending inputs are mutated under the lock).
    let Some(current) = internal
        .active_turn
        .as_ref()
        .filter(|current| current.turn_id == active_turn.turn_id)
    else {
        return false;
    };
    let pending_input =
        first_inline_guide_index(current).map(|index| &current.pending_inputs[index]);
    let pending_input_id = pending_input.map(|input| input.id.as_str()).unwrap_or("");
    internal.permission_full_access_pending != Some(true)
        && !internal.queue_external_drain_active
        && reservation_of(&internal, pending_input_id).is_none()
        && pending_input.and_then(|input| input.command_kind)
            != Some(TurnSteerCommandKind::SendGoalCommand)
        && pending_input.and_then(|input| input.command_kind) != Some(TurnSteerCommandKind::Compact)
        && pending_input_delivery(pending_input) == TurnSteerDeliveryMode::Guide
}

/// `fallbackPendingGuidesToQueue(options)`: when the current product turn is stopped or
/// interrupted, or the FIFO barrier forbids a safe inline, a guide not yet consumed is
/// re-routed in place to the ordinary queue. A consumable text-only guide keeps running
/// inside the current active turn.
pub fn fallback_pending_guides_to_queue(
    runtime: &AgentRuntime,
    options: FallbackPendingGuidesToQueueOptions<'_>,
) -> Result<usize, RuntimeError> {
    let FallbackPendingGuidesToQueueOptions {
        active_turn,
        mut events,
        reason_code,
        trace_context,
    } = options;
    let turn_id = active_turn.turn_id.clone();
    let snapshot = {
        let internal = runtime.lock();
        if !is_current_active_turn(&internal, active_turn) {
            return Ok(0);
        }
        internal
            .active_turn
            .as_ref()
            .map(|turn| turn.pending_inputs.clone())
            .unwrap_or_default()
    };
    let mut changed = 0;
    for pending_input in snapshot {
        if pending_input_delivery(Some(&pending_input)) != TurnSteerDeliveryMode::Guide {
            continue;
        }
        let intent = pending_input.intent.clone().map(|mut intent| {
            intent.admitted_delivery = AdmittedDelivery::Queue;
            intent.fallback_reason_code = Some(reason_code.as_str().to_owned());
            intent
        });
        let mut payload = Map::new();
        payload.insert("admittedDelivery".into(), json!("queue"));
        payload.insert("fallbackReasonCode".into(), json!(reason_code.as_str()));
        put_opt(&mut payload, "intent", intent.as_ref());
        payload.insert("pendingInputId".into(), json!(pending_input.id));
        payload.insert("requestedDelivery".into(), json!("guide"));
        payload.insert("targetTurnId".into(), json!(turn_id));
        let event = create_event(
            runtime,
            SessionEventType::TurnSteerDeliveryChanged,
            Value::Object(payload),
            &trace_context,
        );
        append_event(runtime, event.clone(), &trace_context)?;
        if let Some(events) = events.as_deref_mut() {
            events.push(event);
        }
        {
            let mut internal = runtime.lock();
            if let Some(current) = current_active_turn_mut(&mut internal, &turn_id)
                && let Some(item) = current
                    .pending_inputs
                    .iter_mut()
                    .find(|item| item.id == pending_input.id)
            {
                item.delivery = Some(TurnSteerDeliveryMode::Queue);
                if let Some(intent) = intent.clone() {
                    item.intent = Some(intent);
                }
            }
        }
        changed += 1;
        log_debug(
            runtime,
            "Guide input fell back to ordinary queue",
            &trace_context,
            json!({
                "event": "turn.guide.fell_back",
                "fallbackReasonCode": reason_code.as_str(),
                "module": "core.runtime",
                "pendingInputId": pending_input.id,
                "status": "completed",
                "targetTurnId": turn_id,
            }),
        );
    }
    Ok(changed)
}

/// `pendingInputTargetTurnId(runtime, pendingInputId)`.
fn pending_input_target_turn_id(
    runtime: &AgentRuntime,
    pending_input_id: &str,
) -> Result<Option<TurnId>, RuntimeError> {
    let active = {
        let internal = runtime.lock();
        internal.active_turn.as_ref().and_then(|turn| {
            turn.pending_inputs
                .iter()
                .find(|item| item.id == pending_input_id)
                .map(|item| item.turn_id.clone())
        })
    };
    if active.is_some() {
        return Ok(active);
    }
    let projection = rebuild_projection(runtime)?;
    Ok(projection
        .pending_steer_inputs
        .iter()
        .find(|item| item.pending_input_id == pending_input_id)
        .map(|item| item.target_turn_id.clone()))
}

/// The `state` of `appendPendingInputDispatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingInputDispatchState {
    Queued,
    Reserved,
    Promoting,
}

impl PendingInputDispatchState {
    fn as_str(self) -> &'static str {
        match self {
            PendingInputDispatchState::Queued => "queued",
            PendingInputDispatchState::Reserved => "reserved",
            PendingInputDispatchState::Promoting => "promoting",
        }
    }
}

/// `appendPendingInputDispatch(runtime, options)`.
fn append_pending_input_dispatch(
    runtime: &AgentRuntime,
    pending_input_id: &str,
    reservation_id: Option<&str>,
    state: PendingInputDispatchState,
    target_turn_id: &TurnId,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let mut payload = Map::new();
    payload.insert("pendingInputId".into(), json!(pending_input_id));
    if let Some(reservation_id) = reservation_id.filter(|id| !id.is_empty()) {
        payload.insert("reservationId".into(), json!(reservation_id));
    }
    payload.insert("state".into(), json!(state.as_str()));
    payload.insert("targetTurnId".into(), json!(target_turn_id));
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerDispatchChanged,
        Value::Object(payload),
        &trace_context.trace_id,
        Some(target_turn_id.clone()),
    );
    append_event(runtime, event, trace_context)
}

/// `settleRemovedSessionInput(runtime, pendingInputId, reason)`.
fn settle_removed_session_input(
    runtime: &AgentRuntime,
    pending_input_id: &str,
    reason: PendingInputRemovalReason,
) -> Result<(), RuntimeError> {
    if reason != PendingInputRemovalReason::UserRemoved {
        return Ok(());
    }
    // Removing only the in-memory queue and event leaves an admitted durable
    // session_input: after LRU eviction commands/query fall back to unknown, and a CLI
    // restart reports the user's own removal as inputDiscardedOnRestart. Write the
    // cancelled final state first; on failure the UI queue must not vanish first.
    let (store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    if let Some(store) = store {
        store.settle_session_input(
            pending_input_id,
            &session_id,
            SettledSessionInputStatus::Cancelled,
            Some("user_removed"),
        )?;
    }
    Ok(())
}

/// `persistSessionInputUpdates(runtime, updates)`.
fn persist_session_input_updates(
    runtime: &AgentRuntime,
    updates: Vec<SessionInputUpdate>,
) -> Result<(), RuntimeError> {
    let (store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    if let Some(store) = store {
        store.update_session_inputs(&session_id, &updates)?;
    }
    Ok(())
}

/// A `SessionInputUpdate` of `{ id, text?, queuePosition? }`.
fn session_input_update(
    id: &str,
    text: Option<&str>,
    queue_position: Option<usize>,
) -> SessionInputUpdate {
    SessionInputUpdate {
        delivery: None,
        id: id.to_owned(),
        intent: None,
        text: text.map(str::to_owned),
        queue_position: queue_position.map(|position| position as i64),
    }
}

/// `reservePendingInputById(options)`.
pub fn reserve_pending_input_by_id(
    runtime: &AgentRuntime,
    options: PendingInputReservationOptions,
) -> Result<bool, RuntimeError> {
    {
        let internal = runtime.lock();
        if internal.permission_full_access_pending == Some(true)
            || reservation_of(&internal, &options.pending_input_id).is_some()
        {
            return Ok(false);
        }
    }
    if unpublished_permission_grants_has(runtime) {
        recover_pending_permission_grant(runtime)?;
    }
    let target_turn_id = pending_input_target_turn_id(runtime, &options.pending_input_id)?;
    // rebuildProjection awaits above; re-check before taking the reservation, so that two
    // ends cannot both read it as free.
    {
        let mut internal = runtime.lock();
        if target_turn_id.is_none()
            || internal.permission_full_access_pending == Some(true)
            || reservation_of(&internal, &options.pending_input_id).is_some()
        {
            return Ok(false);
        }
        set_reservation(
            &mut internal,
            &options.pending_input_id,
            &options.reservation_id,
        );
    }
    let target_turn_id = target_turn_id.unwrap_or_default();
    match append_pending_input_dispatch(
        runtime,
        &options.pending_input_id,
        Some(&options.reservation_id),
        PendingInputDispatchState::Reserved,
        &target_turn_id,
        &options.trace_context,
    ) {
        Ok(()) => Ok(true),
        Err(error) => {
            delete_reservation(&mut runtime.lock(), &options.pending_input_id);
            Err(error)
        }
    }
}

/// `markPendingInputPromoting(options)`.
pub fn mark_pending_input_promoting(
    runtime: &AgentRuntime,
    options: PendingInputReservationOptions,
) -> Result<bool, RuntimeError> {
    if reservation_of(&runtime.lock(), &options.pending_input_id).as_deref()
        != Some(options.reservation_id.as_str())
    {
        return Ok(false);
    }
    let Some(target_turn_id) = pending_input_target_turn_id(runtime, &options.pending_input_id)?
    else {
        return Ok(false);
    };
    append_pending_input_dispatch(
        runtime,
        &options.pending_input_id,
        Some(&options.reservation_id),
        PendingInputDispatchState::Promoting,
        &target_turn_id,
        &options.trace_context,
    )?;
    Ok(true)
}

/// `releasePendingInputReservation(options)`.
pub fn release_pending_input_reservation(
    runtime: &AgentRuntime,
    options: PendingInputReservationOptions,
) -> Result<bool, RuntimeError> {
    if reservation_of(&runtime.lock(), &options.pending_input_id).as_deref()
        != Some(options.reservation_id.as_str())
    {
        return Ok(false);
    }
    let target_turn_id = pending_input_target_turn_id(runtime, &options.pending_input_id)?;
    delete_reservation(&mut runtime.lock(), &options.pending_input_id);
    let Some(target_turn_id) = target_turn_id else {
        return Ok(true);
    };
    if let Err(error) = append_pending_input_dispatch(
        runtime,
        &options.pending_input_id,
        None,
        PendingInputDispatchState::Queued,
        &target_turn_id,
        &options.trace_context,
    ) {
        // When the event write fails the reservation must stay, so that a second end
        // cannot run it twice.
        set_reservation(
            &mut runtime.lock(),
            &options.pending_input_id,
            &options.reservation_id,
        );
        return Err(error);
    }
    Ok(true)
}

/// `removePendingInputById(options)` (v4 queue item management): removes one item by id
/// from the active turn's pendingInputs and emits TurnSteerDiscarded([id]). Returns whether
/// it removed (unknown id / no active turn: false).
pub fn remove_pending_input_by_id(
    runtime: &AgentRuntime,
    options: RemovePendingInputByIdOptions,
) -> Result<bool, RuntimeError> {
    let (active_turn, index) = {
        let internal = runtime.lock();
        if let Some(reservation_id) = reservation_of(&internal, &options.pending_input_id)
            && Some(reservation_id.as_str()) != options.reservation_id.as_deref()
        {
            return Ok(false);
        }
        let active_turn = internal.active_turn.clone();
        let index = active_turn.as_ref().and_then(|turn| {
            turn.pending_inputs
                .iter()
                .position(|pending_input| pending_input.id == options.pending_input_id)
        });
        (active_turn, index)
    };
    let (Some(active_turn), Some(_)) = (active_turn, index) else {
        // Held fallback (after stop/completion the queue stays held): a held item exists
        // only in the event log / projection (the active turn has ended); locate it by the
        // projection and add TurnSteerDiscarded.
        return discard_held_pending_input_by_id(
            runtime,
            &options.pending_input_id,
            &options.trace_context,
            options.reservation_id.as_deref(),
            Some(options.reason),
        );
    };
    settle_removed_session_input(runtime, &options.pending_input_id, options.reason)?;
    {
        let mut internal = runtime.lock();
        if let Some(current) = current_active_turn_mut(&mut internal, &active_turn.turn_id) {
            current
                .pending_inputs
                .retain(|pending_input| pending_input.id != options.pending_input_id);
        }
    }
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerDiscarded,
        json!({
            "pendingInputIds": [options.pending_input_id],
            "reason": removal_reason_str(options.reason),
            "targetTurnId": active_turn.turn_id,
        }),
        &active_turn.trace_context.trace_id,
        Some(active_turn.turn_id.clone()),
    );
    append_event(runtime, event, &options.trace_context)?;
    delete_reservation(&mut runtime.lock(), &options.pending_input_id);
    log_debug(
        runtime,
        "Turn steer item removed",
        &options.trace_context,
        json!({
            "event": "turn.steer.removed",
            "module": "core.runtime",
            "pendingInputId": options.pending_input_id,
            "status": "completed",
            "targetTurnId": active_turn.turn_id,
        }),
    );
    Ok(true)
}

/// `discardHeldPendingInputById(pendingInputId, traceContext, reservationId?, reason =
/// "user_removed")`: after the active turn ends its in-memory pendingInputs are gone and
/// the held queue's authority is the event log; when the projection still shows the item
/// neither drained nor discarded, add TurnSteerDiscarded.
pub fn discard_held_pending_input_by_id(
    runtime: &AgentRuntime,
    pending_input_id: &str,
    trace_context: &TraceContext,
    reservation_id: Option<&str>,
    reason: Option<PendingInputRemovalReason>,
) -> Result<bool, RuntimeError> {
    let reason = reason.unwrap_or(PendingInputRemovalReason::UserRemoved);
    if let Some(current) = reservation_of(&runtime.lock(), pending_input_id)
        && Some(current.as_str()) != reservation_id
    {
        return Ok(false);
    }
    let projection = rebuild_projection(runtime)?;
    let Some(held) = projection
        .pending_steer_inputs
        .iter()
        .find(|item| item.pending_input_id == pending_input_id)
        .cloned()
    else {
        return Ok(false);
    };
    settle_removed_session_input(runtime, pending_input_id, reason)?;
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerDiscarded,
        json!({
            "pendingInputIds": [pending_input_id],
            "reason": removal_reason_str(reason),
            "targetTurnId": held.target_turn_id,
        }),
        &trace_context.trace_id,
        Some(held.target_turn_id.clone()),
    );
    append_event(runtime, event, trace_context)?;
    delete_reservation(&mut runtime.lock(), pending_input_id);
    log_debug(
        runtime,
        "Turn steer item removed",
        trace_context,
        json!({
            "event": "turn.steer.removed",
            "module": "core.runtime",
            "pendingInputId": pending_input_id,
            "status": "completed",
            "targetTurnId": held.target_turn_id,
        }),
    );
    Ok(true)
}

/// Groups held items by target turn in first-seen order (the original's `Map`).
fn group_by_target_turn(
    items: &[PendingSteerInputInfo],
) -> Vec<(TurnId, Vec<PendingSteerInputInfo>)> {
    let mut groups: Vec<(TurnId, Vec<PendingSteerInputInfo>)> = Vec::new();
    for item in items {
        match groups
            .iter_mut()
            .find(|(turn_id, _)| turn_id == &item.target_turn_id)
        {
            Some((_, group)) => group.push(item.clone()),
            None => groups.push((item.target_turn_id.clone(), vec![item.clone()])),
        }
    }
    groups
}

/// `clearAllPendingInputs(traceContext)`: first takes the active turn's in-memory items
/// (so that no later roundtrip drains them), then sweeps the held rest by projection.
/// Returns the number discarded.
pub fn clear_all_pending_inputs(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<usize, RuntimeError> {
    let mut cleared = 0;
    let active_turn = runtime.lock().active_turn.clone();
    if let Some(active_turn) = active_turn
        && !active_turn.pending_inputs.is_empty()
    {
        for item in &active_turn.pending_inputs {
            settle_removed_session_input(
                runtime,
                &item.id,
                PendingInputRemovalReason::UserRemoved,
            )?;
        }
        let removed: Vec<PendingTurnInput> = {
            let mut internal = runtime.lock();
            match current_active_turn_mut(&mut internal, &active_turn.turn_id) {
                Some(current) => std::mem::take(&mut current.pending_inputs),
                None => active_turn.pending_inputs.clone(),
            }
        };
        cleared += removed.len();
        let event = new_session_event(
            runtime,
            SessionEventType::TurnSteerDiscarded,
            json!({
                "pendingInputIds": removed.iter().map(|item| item.id.clone()).collect::<Vec<_>>(),
                "reason": "user_removed",
                "targetTurnId": active_turn.turn_id,
            }),
            &active_turn.trace_context.trace_id,
            Some(active_turn.turn_id.clone()),
        );
        append_event(runtime, event, trace_context)?;
    }
    let projection = rebuild_projection(runtime)?;
    for (target_turn_id, group) in group_by_target_turn(&projection.pending_steer_inputs) {
        for item in &group {
            settle_removed_session_input(
                runtime,
                &item.pending_input_id,
                PendingInputRemovalReason::UserRemoved,
            )?;
        }
        cleared += group.len();
        let event = new_session_event(
            runtime,
            SessionEventType::TurnSteerDiscarded,
            json!({
                "pendingInputIds": group.iter().map(|item| item.pending_input_id.clone()).collect::<Vec<_>>(),
                "reason": "user_removed",
                "targetTurnId": target_turn_id,
            }),
            &trace_context.trace_id,
            Some(target_turn_id.clone()),
        );
        append_event(runtime, event, trace_context)?;
    }
    Ok(cleared)
}

/// `editPendingInputById(options)` (v4 queue item edit): replaces the text of a queued
/// input by id and re-emits TurnSteerQueued (same id; the v4 reducer updates in place).
/// Unknown id / no active turn: false.
pub fn edit_pending_input_by_id(
    runtime: &AgentRuntime,
    options: EditPendingInputByIdOptions,
) -> Result<bool, RuntimeError> {
    let (active_turn, pending_input) = {
        let internal = runtime.lock();
        let active_turn = internal.active_turn.clone();
        let pending_input = active_turn.as_ref().and_then(|turn| {
            turn.pending_inputs
                .iter()
                .find(|item| item.id == options.pending_input_id)
                .cloned()
        });
        (active_turn, pending_input)
    };
    let (Some(active_turn), Some(pending_input)) = (active_turn, pending_input) else {
        // Held fallback: a held item lives only in the event log / projection; locate it
        // by the projection and re-emit TurnSteerQueued with the same id.
        let projection = rebuild_projection(runtime)?;
        let Some(held) = projection
            .pending_steer_inputs
            .iter()
            .find(|item| item.pending_input_id == options.pending_input_id)
            .cloned()
        else {
            return Ok(false);
        };
        persist_session_input_updates(
            runtime,
            vec![session_input_update(
                &held.pending_input_id,
                Some(&options.new_text),
                None,
            )],
        )?;
        let mut payload = Map::new();
        payload.insert("pendingInputId".into(), json!(held.pending_input_id));
        payload.insert("input".into(), json!(options.new_text));
        payload.insert(
            "inputPreview".into(),
            json!(preview_input(&options.new_text)),
        );
        payload.insert(
            "inputSize".into(),
            json!(measure_utf8_bytes(&options.new_text)),
        );
        put_opt(&mut payload, "commandKind", held.command_kind.as_ref());
        if let Some(mut intent) = held.intent.clone() {
            intent.text = Some(options.new_text.clone());
            payload.insert("intent".into(), json!(intent));
        }
        put_opt(
            &mut payload,
            "toolDisallowlist",
            held.tool_disallowlist.as_ref(),
        );
        payload.insert(
            "queueLength".into(),
            json!(projection.pending_steer_inputs.len()),
        );
        payload.insert("targetTurnId".into(), json!(held.target_turn_id));
        let event = new_session_event(
            runtime,
            SessionEventType::TurnSteerQueued,
            Value::Object(payload),
            &options.trace_context.trace_id,
            Some(held.target_turn_id.clone()),
        );
        append_event(runtime, event, &options.trace_context)?;
        return Ok(true);
    };
    persist_session_input_updates(
        runtime,
        vec![session_input_update(
            &pending_input.id,
            Some(&options.new_text),
            None,
        )],
    )?;
    // After editing the text the canonical text must follow, or a structured quote
    // restore shows the old text.
    let (edited, queue_length) = {
        let mut internal = runtime.lock();
        let mut edited = pending_input.clone();
        edited.input = options.new_text.clone();
        if let Some(intent) = edited.intent.as_mut() {
            intent.text = Some(options.new_text.clone());
        }
        let queue_length = match current_active_turn_mut(&mut internal, &active_turn.turn_id) {
            Some(current) => {
                if let Some(item) = current
                    .pending_inputs
                    .iter_mut()
                    .find(|item| item.id == edited.id)
                {
                    *item = edited.clone();
                }
                current.pending_inputs.len()
            }
            None => active_turn.pending_inputs.len(),
        };
        (edited, queue_length)
    };
    let mut payload = Map::new();
    payload.insert("pendingInputId".into(), json!(edited.id));
    payload.insert("queryId".into(), json!(edited.query_id));
    payload.insert("input".into(), json!(options.new_text));
    payload.insert(
        "inputPreview".into(),
        json!(preview_input(&options.new_text)),
    );
    payload.insert(
        "inputSize".into(),
        json!(measure_utf8_bytes(&options.new_text)),
    );
    put_opt(&mut payload, "commandKind", edited.command_kind.as_ref());
    put_opt(&mut payload, "delivery", edited.delivery.as_ref());
    put_opt(
        &mut payload,
        "inputPresentation",
        edited.input_presentation.as_ref(),
    );
    put_opt(&mut payload, "intent", edited.intent.as_ref());
    put_opt(
        &mut payload,
        "toolDisallowlist",
        edited.tool_disallowlist.as_ref(),
    );
    payload.insert("queueLength".into(), json!(queue_length));
    payload.insert("targetTurnId".into(), json!(active_turn.turn_id));
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerQueued,
        Value::Object(payload),
        &active_turn.trace_context.trace_id,
        Some(active_turn.turn_id.clone()),
    );
    append_event(runtime, event, &options.trace_context)?;
    Ok(true)
}

/// `reorderPendingInput(options)` (v4 queue reorder): moves pendingInputId before
/// beforePendingInputId (`None`: to the tail) and emits TurnSteerReordered with the new
/// order. Unknown id: false.
pub fn reorder_pending_input(
    runtime: &AgentRuntime,
    options: ReorderPendingInputOptions,
) -> Result<bool, RuntimeError> {
    let active_turn = runtime.lock().active_turn.clone();
    let from_index_active = active_turn.as_ref().and_then(|turn| {
        turn.pending_inputs
            .iter()
            .position(|item| item.id == options.pending_input_id)
    });
    let (Some(active_turn), Some(_)) = (active_turn, from_index_active) else {
        // Held fallback: reorder on the projection's order, then emit TurnSteerReordered.
        let projection = rebuild_projection(runtime)?;
        let mut held_ids: Vec<String> = projection
            .pending_steer_inputs
            .iter()
            .map(|item| item.pending_input_id.clone())
            .collect();
        let Some(from_index) = held_ids
            .iter()
            .position(|id| id == &options.pending_input_id)
        else {
            return Ok(false);
        };
        held_ids.remove(from_index);
        match options.before_pending_input_id.as_ref() {
            None => held_ids.push(options.pending_input_id.clone()),
            Some(before) => match held_ids.iter().position(|id| id == before) {
                None => held_ids.push(options.pending_input_id.clone()),
                Some(before_index) => {
                    held_ids.insert(before_index, options.pending_input_id.clone())
                }
            },
        }
        persist_session_input_updates(
            runtime,
            held_ids
                .iter()
                .enumerate()
                .map(|(queue_position, id)| session_input_update(id, None, Some(queue_position)))
                .collect(),
        )?;
        let target_turn_id = projection
            .pending_steer_inputs
            .iter()
            .find(|item| item.pending_input_id == options.pending_input_id)
            .map(|item| item.target_turn_id.clone())
            .unwrap_or_else(|| projection.pending_steer_inputs[0].target_turn_id.clone());
        let event = new_session_event(
            runtime,
            SessionEventType::TurnSteerReordered,
            json!({
                "orderedPendingInputIds": held_ids,
                "targetTurnId": target_turn_id,
            }),
            &options.trace_context.trace_id,
            Some(target_turn_id.clone()),
        );
        append_event(runtime, event, &options.trace_context)?;
        return Ok(true);
    };
    let mut items = active_turn.pending_inputs.clone();
    let Some(from_index) = items
        .iter()
        .position(|item| item.id == options.pending_input_id)
    else {
        return Ok(false);
    };
    let moved = items.remove(from_index);
    match options.before_pending_input_id.as_ref() {
        None => items.push(moved),
        Some(before) => match items.iter().position(|item| &item.id == before) {
            // The anchor is gone: back to the tail, no item lost.
            None => items.push(moved),
            Some(before_index) => items.insert(before_index, moved),
        },
    }
    // Reordering the array without updating intent.queuePosition would keep the live
    // queue order right but write the admission-time position back into the transcript
    // after the drain, so the cold and hot projections would diverge.
    let reordered_items: Vec<PendingTurnInput> = items
        .into_iter()
        .enumerate()
        .map(|(index, mut item)| {
            if let Some(intent) = item.intent.as_mut() {
                intent.queue_position = Some(index as i64);
            }
            item
        })
        .collect();
    persist_session_input_updates(
        runtime,
        reordered_items
            .iter()
            .enumerate()
            .map(|(queue_position, item)| {
                session_input_update(&item.id, None, Some(queue_position))
            })
            .collect(),
    )?;
    {
        let mut internal = runtime.lock();
        if let Some(current) = current_active_turn_mut(&mut internal, &active_turn.turn_id) {
            current.pending_inputs = reordered_items.clone();
        }
    }
    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerReordered,
        json!({
            "orderedPendingInputIds": reordered_items.iter().map(|item| item.id.clone()).collect::<Vec<_>>(),
            "targetTurnId": active_turn.turn_id,
        }),
        &active_turn.trace_context.trace_id,
        Some(active_turn.turn_id.clone()),
    );
    append_event(runtime, event, &options.trace_context)?;
    Ok(true)
}

/// `setQueueAutoDrain(options)` (v4 setAutoDrain): flips the queue autoDrain grant (a
/// session setting, independent of the active turn) and appends QueueAutoDrainChanged.
pub fn set_queue_auto_drain(
    runtime: &AgentRuntime,
    options: SetQueueAutoDrainOptions,
) -> Result<(), RuntimeError> {
    {
        let mut internal = runtime.lock();
        // false -> true means the user resumes a paused queue. The old paused items live
        // only in the event projection, not in the new activeTurn.pendingInputs; while
        // resuming, the CLI outer layer promotes them one by one in projection FIFO order.
        if options.auto_drain && !internal.queue_auto_drain {
            internal.queue_external_drain_active = true;
        } else if !options.auto_drain {
            internal.queue_external_drain_active = false;
        }
        // The grant goes both into the runtime (the drain gate) and the event log (the
        // projection derives the paused queue).
        internal.queue_auto_drain = options.auto_drain;
    }
    let event = new_session_event(
        runtime,
        SessionEventType::QueueAutoDrainChanged,
        json!({ "autoDrain": options.auto_drain }),
        &options.trace_context.trace_id,
        None,
    );
    append_event(runtime, event, &options.trace_context)
}

/// `completeExternalQueueDrain()`: after the CLI projection confirms the resumed queue is
/// empty, core may consume guides again at later tool batch boundaries.
pub fn complete_external_queue_drain(runtime: &AgentRuntime) {
    runtime.lock().queue_external_drain_active = false;
}

/// `setFollowupMode(options)` (v4 setFollowupMode): appends FollowupModeChanged.
pub fn set_followup_mode(
    runtime: &AgentRuntime,
    options: SetFollowupModeOptions,
) -> Result<(), RuntimeError> {
    let mode = match options.mode {
        FollowupMode::Queue => "queue",
        FollowupMode::Guide => "guide",
    };
    let event = new_session_event(
        runtime,
        SessionEventType::FollowupModeChanged,
        json!({ "mode": mode }),
        &options.trace_context.trace_id,
        None,
    );
    append_event(runtime, event, &options.trace_context)
}

/// `emitModelSelected(options)` (v4 switchModelConfig): after a model selection changes,
/// appends ModelSelected with the full capability tuple of the switched model.
pub fn emit_model_selected(
    runtime: &AgentRuntime,
    options: EmitModelSelectedOptions,
) -> Result<(), RuntimeError> {
    let model = match options.model.clone() {
        Some(model) => model,
        None => create_runtime_model(
            runtime,
            CreateRuntimeModelInput {
                selection: Some(options.model_selection.clone()),
                request_dependencies: None,
                scope: None,
                retry_budget: None,
            },
        )?,
    };
    let mut payload = Map::new();
    // The window of a model switch event must come from the Active Model created here,
    // never copied from the Runtime Config.
    payload.insert(
        "contextWindow".into(),
        json!(model.properties().context_window),
    );
    payload.insert(
        "modelSelection".into(),
        json!(clone_model_selection(&options.model_selection)),
    );
    if let Some(level) = options
        .effective_reasoning_level
        .as_ref()
        .filter(|level| !level.is_empty())
    {
        payload.insert("effectiveReasoningLevel".into(), json!(level));
    }
    // previousModelSelection = null is an explicit empty-to-X model boundary; never drop
    // it by a truthiness test.
    if let Some(previous) = options.previous_model_selection.as_ref() {
        payload.insert(
            "previousModelSelection".into(),
            match previous {
                Some(previous) => json!(clone_model_selection(previous)),
                None => Value::Null,
            },
        );
    }
    put_opt(&mut payload, "origin", options.origin.as_ref());
    put_opt(
        &mut payload,
        "supportedThoughtLevels",
        options.supported_thought_levels.as_ref(),
    );
    let event = new_session_event(
        runtime,
        SessionEventType::ModelSelected,
        Value::Object(payload),
        &options.trace_context.trace_id,
        None,
    );
    append_event(runtime, event, &options.trace_context)?;
    record_published_model_selection(runtime, &options.model_selection);
    Ok(())
}

/// `emitModeChanged(options)` (v4 switchCollaborationMode): appends SessionModeChanged.
pub fn emit_mode_changed(
    runtime: &AgentRuntime,
    options: EmitModeChangedOptions,
) -> Result<(), RuntimeError> {
    let (mode, plan_enabled) = (get_mode(runtime), get_plan_enabled(runtime));
    let event = new_session_event(
        runtime,
        SessionEventType::SessionModeChanged,
        json!({
            "mode": mode,
            "planEnabled": plan_enabled,
            "previousMode": options.previous_mode,
            "source": "command",
        }),
        &options.trace_context.trace_id,
        None,
    );
    append_event(runtime, event, &options.trace_context)
}

/// `drainPendingInput(options)`.
pub fn drain_pending_input(
    runtime: &AgentRuntime,
    options: DrainPendingInputOptions<'_>,
) -> Result<Option<DrainedPendingInputDiagnostics>, RuntimeError> {
    {
        let internal = runtime.lock();
        if internal.permission_full_access_pending == Some(true)
            || !is_current_active_turn(&internal, options.active_turn)
        {
            return Ok(None);
        }
    }
    if unpublished_permission_grants_has(runtime) {
        recover_pending_permission_grant(runtime)?;
    }
    {
        let mut internal = runtime.lock();
        if internal.permission_full_access_pending == Some(true)
            || !is_current_active_turn(&internal, options.active_turn)
        {
            return Ok(None);
        }
        // A guide leaves memory first and is recorded after; during the whole consumption
        // no grant target may be captured from an old projection.
        internal.pending_input_drains = Some(internal.pending_input_drains.unwrap_or(0) + 1);
    }
    let result = drain_pending_input_unlocked(runtime, options);
    {
        let mut internal = runtime.lock();
        internal.pending_input_drains = Some(internal.pending_input_drains.unwrap_or(0) - 1);
    }
    result
}

/// One drained input of the TurnSteerDrained payload.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DrainedInput {
    pending_input_id: String,
    message_id: MessageId,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery: Option<TurnSteerDeliveryMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    intent: Option<zc_contracts::interfaces::session_port::TurnInputIntentMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_disallowlist: Option<Vec<String>>,
}

/// `drainPendingInputUnlocked(options)`.
fn drain_pending_input_unlocked(
    runtime: &AgentRuntime,
    options: DrainPendingInputOptions<'_>,
) -> Result<Option<DrainedPendingInputDiagnostics>, RuntimeError> {
    let DrainPendingInputOptions {
        active_turn,
        events,
        trace_context,
    } = options;
    let turn_id = active_turn.turn_id.clone();
    let pending_input = {
        let mut internal = runtime.lock();
        let Some(current) = current_active_turn_mut(&mut internal, &turn_id) else {
            return Ok(None);
        };
        let Some(guide_index) = first_inline_guide_index(current) else {
            return Ok(None);
        };
        let candidate_id = current.pending_inputs[guide_index].id.clone();
        // A head that sendQueuedNow reserved can be promoted only by its reservation
        // owner; an ordinary roundtrip drain pauses, so that the same input is not
        // consumed once more by the current turn during the stop barrier.
        if reservation_of(&internal, &candidate_id).is_some() {
            return Ok(None);
        }
        // The ordinary queue is promoted only by bootstrap after session-ready and the
        // goal gate; the inline drain takes the earliest item of the guide subsequence.
        match current_active_turn_mut(&mut internal, &turn_id) {
            Some(current) => current.pending_inputs.remove(guide_index),
            None => return Ok(None),
        }
    };
    let pending_inputs = vec![pending_input.clone()];
    let query_ids: Option<Vec<QueryId>> = pending_input.query_id.clone().map(|id| vec![id]);
    // A steer is a new real user query. The next model request after the drain must
    // switch to its queryId, or tool follow-ups are attributed to the previous message.
    let drain_trace_context = match pending_input.query_id.clone() {
        Some(query_id) => TraceContext {
            query_id: Some(query_id),
            ..trace_context.clone()
        },
        None => trace_context.clone(),
    };

    let drained_at = zc_rt::Clock::wall_ms(&SystemClock::new());
    let input_previews: Vec<String> = pending_inputs
        .iter()
        .map(|item| preview_input(&item.input))
        .collect();
    let input_sizes: Vec<usize> = pending_inputs
        .iter()
        .map(|item| measure_utf8_bytes(&item.input))
        .collect();
    let queued_durations_ms: Vec<i64> = pending_inputs
        .iter()
        .map(|item| drained_at - item.queued_at)
        .collect();
    let mut message_ids: Vec<MessageId> = Vec::new();
    let mut runtime_entries: Vec<RuntimeMessageEntry> = Vec::new();
    let mut drained_inputs: Vec<DrainedInput> = Vec::new();
    for pending_input in &pending_inputs {
        let message_id = create_message_id(None);
        // The delivery defaults to queue (queued consumption = its own turn); guide is
        // marked explicitly by the v4 command surface by inputRouting, and lands in the
        // durable metadata so that a cold restore rebuilds the same split.
        let delivery = pending_input
            .delivery
            .unwrap_or(TurnSteerDeliveryMode::Queue);
        let (artifact_store, file_system_port, image_processor_port, session_id, working_directory) = {
            let internal = runtime.lock();
            (
                internal.artifact_store.clone(),
                internal.file_system_port.clone(),
                internal.image_processor_port.clone(),
                internal.session_id.clone(),
                internal.working_directory.clone(),
            )
        };
        let turn_attachments = pending_input
            .attachments
            .as_deref()
            .map(pending_to_turn_attachments);
        let resolved_attachments = resolve_turn_attachments(
            turn_attachments.as_deref(),
            ResolveAttachmentOptions {
                abort_signal: None,
                artifact_store: artifact_store.as_deref(),
                file_system_port: file_system_port.as_deref(),
                image_processor_port: image_processor_port.as_deref(),
                session_id: Some(session_id.as_str()),
                trace_context: &drain_trace_context,
                turn_id: Some(turn_id.as_str()),
                working_directory: &working_directory,
            },
        )?;
        // Only an actual guide consumption without attachments fixes the new marker; an
        // approval feedback keeps the old contract.
        let input_presentation = if delivery == TurnSteerDeliveryMode::Guide
            && pending_input.source.is_none()
            && pending_input
                .attachments
                .as_ref()
                .is_none_or(|items| items.is_empty())
        {
            pending_input.input_presentation
        } else {
            None
        };
        let metadata = runtime_input_metadata(&json!(input_presentation))
            .unwrap_or_else(real_user_runtime_metadata);
        let runtime_entry = RuntimeMessageEntry::Message(create_runtime_user_entry(
            build_user_content_from_turn(
                &with_conversation_quotes(
                    &pending_input.input,
                    pending_input
                        .intent
                        .as_ref()
                        .and_then(|intent| intent.conversation_quotes.as_deref()),
                    pending_input
                        .intent
                        .as_ref()
                        .and_then(|intent| intent.bot_group_source.as_ref()),
                ),
                &resolved_attachments,
            ),
            Some(&metadata),
        ));
        runtime
            .lock()
            .message_history
            .add_entries(std::slice::from_ref(&runtime_entry));
        runtime_entries.push(runtime_entry);
        persist_user_prompt(
            runtime,
            &message_id,
            &pending_input.input,
            Some(&resolved_attachments),
            &drain_trace_context,
            Some(PersistUserPromptOptions {
                steer_delivery: Some(match delivery {
                    TurnSteerDeliveryMode::Guide => SteerDelivery::Guide,
                    TurnSteerDeliveryMode::Queue => SteerDelivery::Queue,
                }),
                input_presentation,
                session_input_id: Some(pending_input.id.clone()),
                source_command_id: Some(
                    pending_input
                        .intent
                        .as_ref()
                        .map(|intent| intent.source_command_id.clone())
                        .unwrap_or_else(|| match pending_input.query_id.as_ref() {
                            Some(query_id) => query_id.to_string(),
                            None => pending_input.id.clone(),
                        }),
                ),
                client_id: pending_input
                    .intent
                    .as_ref()
                    .map(|intent| intent.client_id.clone()),
                intent: pending_input.intent.clone(),
                ..PersistUserPromptOptions::default()
            }),
        )?;
        message_ids.push(message_id.clone());
        drained_inputs.push(DrainedInput {
            pending_input_id: pending_input.id.clone(),
            message_id,
            text: pending_input.input.clone(),
            delivery: Some(delivery),
            intent: pending_input.intent.clone(),
            tool_disallowlist: pending_input.tool_disallowlist.clone(),
        });
    }

    let pending_input_ids: Vec<String> =
        pending_inputs.iter().map(|item| item.id.clone()).collect();
    let mut tool_disallowlist: Vec<String> = Vec::new();
    for name in pending_inputs
        .iter()
        .flat_map(|item| item.tool_disallowlist.clone().unwrap_or_default())
    {
        if !tool_disallowlist.contains(&name) {
            tool_disallowlist.push(name);
        }
    }
    let mut payload = Map::new();
    payload.insert("injectedMessageIds".into(), json!(message_ids));
    payload.insert("pendingInputIds".into(), json!(pending_input_ids));
    payload.insert("drainedInputs".into(), json!(drained_inputs));
    put_opt(&mut payload, "queryIds", query_ids.as_ref());
    payload.insert("targetTurnId".into(), json!(turn_id));
    let event = create_event(
        runtime,
        SessionEventType::TurnSteerDrained,
        Value::Object(payload),
        &drain_trace_context,
    );
    append_event(runtime, event.clone(), &drain_trace_context)?;
    events.push(event);
    log_debug(
        runtime,
        "Turn steer drained",
        &drain_trace_context,
        json!({
            "drainedCount": pending_inputs.len(),
            "event": "turn.steer.drained",
            "injectedMessageIds": message_ids,
            "inputPreviews": input_previews,
            "inputSizes": input_sizes,
            "module": "core.runtime",
            "pendingInputIds": pending_input_ids,
            "queryIds": query_ids,
            "queuedDurationsMs": queued_durations_ms,
            "status": "completed",
            "targetTurnId": turn_id,
        }),
    );
    Ok(Some(DrainedPendingInputDiagnostics {
        latest_message_id: message_ids.last().cloned(),
        injected_message_ids: message_ids,
        intent: pending_input.intent.clone(),
        pending_input_ids,
        query_ids,
        runtime_entries,
        tool_disallowlist: (!tool_disallowlist.is_empty()).then_some(tool_disallowlist),
    }))
}

/// `discardPendingInput(options)`.
pub fn discard_pending_input(
    runtime: &AgentRuntime,
    options: DiscardPendingInputOptions<'_>,
) -> Result<(), RuntimeError> {
    let DiscardPendingInputOptions {
        active_turn,
        events,
        reason,
        trace_context,
    } = options;
    let pending_inputs: Vec<PendingTurnInput> = {
        let mut internal = runtime.lock();
        if !is_current_active_turn(&internal, active_turn) {
            return Ok(());
        }
        match current_active_turn_mut(&mut internal, &active_turn.turn_id) {
            Some(current) => std::mem::take(&mut current.pending_inputs),
            None => return Ok(()),
        }
    };
    if pending_inputs.is_empty() {
        return Ok(());
    }
    let pending_input_ids: Vec<String> =
        pending_inputs.iter().map(|item| item.id.clone()).collect();
    let reason_str = match reason {
        DiscardPendingInputReason::TurnCancelled => "turn_cancelled",
        DiscardPendingInputReason::TurnFailed => "turn_failed",
        DiscardPendingInputReason::SessionResumed => "session_resumed",
    };

    let event = new_session_event(
        runtime,
        SessionEventType::TurnSteerDiscarded,
        json!({
            "pendingInputIds": pending_input_ids,
            "reason": reason_str,
            "targetTurnId": active_turn.turn_id,
        }),
        &active_turn.trace_context.trace_id,
        Some(active_turn.turn_id.clone()),
    );
    append_event(runtime, event.clone(), &trace_context)?;
    if let Some(events) = events {
        events.push(event);
    }
    log_debug(
        runtime,
        "Turn steer discarded",
        &trace_context,
        json!({
            "discardedCount": pending_inputs.len(),
            "event": "turn.steer.discarded",
            "module": "core.runtime",
            "pendingInputIds": pending_input_ids,
            "reason": reason_str,
            "status": "completed",
            "targetTurnId": active_turn.turn_id,
        }),
    );
    Ok(())
}

/// `discardPersistedPendingSteerInputs(traceContext)`.
pub fn discard_persisted_pending_steer_inputs(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<usize, RuntimeError> {
    // (A restart keeps no queue): first sweep the admitted rest of the ledger; the event
    // log is in memory, after a crash the projection holds nothing and the ledger is the
    // only trace (background wakes included: the background children died with the CLI,
    // their unconsumed notices cannot be recovered). The trace (discarded /
    // session_resumed) is kept, so that the user and diagnostics can find the input.
    let (store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let sweep = || -> Result<(), RuntimeError> {
        let admitted = match store.as_ref() {
            Some(store) => {
                store.list_session_inputs(&session_id, Some(SessionInputStatus::Admitted))?
            }
            None => Vec::new(),
        };
        for record in admitted {
            if let Some(store) = store.as_ref() {
                store.settle_session_input(
                    &record.id,
                    &session_id,
                    SettledSessionInputStatus::Discarded,
                    Some("session_resumed"),
                )?;
            }
        }
        Ok(())
    };
    if let Err(error) = sweep() {
        log_warn(
            runtime,
            "Failed to sweep admitted session inputs on resume",
            trace_context,
            json!({
                "errorMessage": error.message(),
                "event": "session_input.resume_sweep_failed",
                "module": "core.runtime",
                "status": "failed",
            }),
        );
    }

    let projection = rebuild_projection(runtime)?;
    let pending_inputs = &projection.pending_steer_inputs;
    if pending_inputs.is_empty() {
        return Ok(0);
    }

    for (target_turn_id, group) in group_by_target_turn(pending_inputs) {
        let pending_input_ids: Vec<String> = group
            .iter()
            .map(|item| item.pending_input_id.clone())
            .collect();
        let event = new_session_event(
            runtime,
            SessionEventType::TurnSteerDiscarded,
            json!({
                "pendingInputIds": pending_input_ids,
                "reason": "session_resumed",
                "targetTurnId": target_turn_id,
            }),
            &trace_context.trace_id,
            Some(target_turn_id.clone()),
        );
        append_event(runtime, event, trace_context)?;
        log_debug(
            runtime,
            "Turn steer discarded",
            trace_context,
            json!({
                "discardedCount": group.len(),
                "event": "turn.steer.discarded",
                "module": "core.runtime",
                "pendingInputIds": pending_input_ids,
                "reason": "session_resumed",
                "status": "completed",
                "targetTurnId": target_turn_id,
            }),
        );
    }

    Ok(pending_inputs.len())
}

// Values printed by the original (`lanes/t11/steering_probe.ts`, run 2026-12-08 from lanes/t11/scratch):
//   createPendingInputId pending_turn_a_1 pending_turn_a_2
//   reserved {"kind":"regular","traceContext":{"traceId":"t"},"turnId":"turn_b"}
//   after release other {"kind":"regular",...,"turnId":"turn_b"}
//   second reserve throws {"type":"turn_in_progress","message":"Cannot start compact turn
//     while another turn is active","context":{"activeTurnId":"turn_b","nextTurnId":"turn_c"},
//     "recoverable":true}
//   after release own undefined
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_start_reservation_and_pending_input_ids_match_the_original() {
        let runtime = crate::runtime::agent_runtime::test_support::test_runtime(Default::default());
        let turn_a = TurnId::from("turn_a");
        assert_eq!(
            create_pending_input_id(&runtime, &turn_a),
            "pending_turn_a_1"
        );
        assert_eq!(
            create_pending_input_id(&runtime, &turn_a),
            "pending_turn_a_2"
        );
        let turn_b = TurnId::from("turn_b");
        reserve_turn_start(
            &runtime,
            &turn_b,
            &TraceContext::new("t"),
            ActiveTurnKind::Regular,
        )
        .expect("first reservation");
        release_turn_start(&runtime, &TurnId::from("turn_other"));
        assert_eq!(
            runtime
                .lock()
                .active_turn_start_reservation
                .as_ref()
                .map(|reservation| reservation.turn_id.clone()),
            Some(turn_b.clone())
        );
        let error = reserve_turn_start(
            &runtime,
            &TurnId::from("turn_c"),
            &TraceContext::new("t"),
            ActiveTurnKind::Compact,
        )
        .expect_err("second reservation throws");
        assert_eq!(
            error.message(),
            "Cannot start compact turn while another turn is active"
        );
        let RuntimeError::Thrown(thrown) = &error else {
            panic!("the second reservation throws a CoreError")
        };
        let core = thrown.core.as_deref().expect("a CoreError");
        assert_eq!(
            (
                serde_json::to_value(core.type_).unwrap(),
                core.message.as_str(),
                core.context.clone().map(Value::Object),
                core.recoverable,
            ),
            (
                json!("turn_in_progress"),
                "Cannot start compact turn while another turn is active",
                Some(json!({"activeTurnId": "turn_b", "nextTurnId": "turn_c"})),
                true,
            )
        );
        {
            let internal = runtime.lock();
            let reservation = internal
                .active_turn_start_reservation
                .as_ref()
                .expect("turn_b keeps its reservation");
            assert_eq!(reservation.kind, ActiveTurnKind::Regular);
            assert_eq!(reservation.trace_context.trace_id, "t");
        }
        release_turn_start(&runtime, &turn_b);
        assert!(runtime.lock().active_turn_start_reservation.is_none());
    }
}
