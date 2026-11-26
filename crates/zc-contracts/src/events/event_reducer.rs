//! Port of `apps/zcode-cli/packages/contracts/src/events/event-reducer.ts`: the session projection
//! folded from the event log.
//!
//! Differences from the TypeScript (lanes/q3/API.md, "event reducer"):
//! - `reduce` and `apply` return `Result`. The TS throws a `ZodError` from the compact boundary,
//!   checkpoint and rewind handlers; those failures are returned. The other handlers cast
//!   `e.payload` without a check; a payload that does not decode as its interface is returned as
//!   `ContractsError::Failed` instead of a projection with `undefined`/`NaN` fields.
//! - The TS `initialSessionProjection.createdAt` is the module load time; here it is the time of
//!   the first reducer use in the process ([`EventReducer::new`]) or an explicit time
//!   ([`EventReducer::with_initial_time`]).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use zc_json::Maybe;
use zc_rt::{Clock, SystemClock};

use crate::errors::index::ContractsError;
use crate::events::event_reducer_helpers::{
    apply_background_task_completed, apply_background_task_started, apply_background_task_updated,
    apply_compact_boundary, apply_stream_recovery_anchor_created,
    apply_streaming_tool_ledger_update, initial_session_projection,
};
use crate::events::session_events::{
    BackgroundTaskPayloadBase, ModelCompletePayload, ModelCompleteUsage, PermissionDecision,
    PermissionDeniedPayload, PermissionRequestedPayload, PermissionResolvedPayload,
    SessionCreatedPayload, SessionEvent, SessionEventType, SessionModeChangedPayload,
    TargetChangedAction, TargetChangedPayload, TargetCompletionVerificationPayload,
    TargetCompletionVerificationStatus, ToolBatchCompletePayload, ToolCallErrorPayload,
    ToolCallResultPayload, ToolCallScheduledPayload, ToolCallStartedPayload, TurnCompletePayload,
    TurnErrorPayload, TurnSteerDeliveryChangedPayload, TurnSteerDiscardedPayload,
    TurnSteerDrainedPayload, TurnSteerQueuedPayload, TurnSteerReorderedPayload,
};
use crate::events::stream_recovery_events::{
    StreamRecoveryAnchorPayload, StreamingToolLedgerPayload,
};
use crate::interfaces::session_port::{
    ActiveToolCall, AdmittedDelivery, CollaborationMode, ErrorInfo, EventReducerPort, IntentMode,
    PendingPermission, PendingSteerInputInfo, SessionProjection, SessionStatus,
    TargetCompletionVerificationProjectionInfo, TargetCompletionVerificationProjectionStatus,
    ToolCallStatus,
};
use crate::model::index::{ModelUsage, get_model_usage_context_tokens};
use crate::rewind::index::{
    CheckpointProjectionInfo, RewindProjectionInfo, parse_checkpoint_created_payload,
    parse_rewind_triggered_payload,
};
use crate::tools::target::{
    GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE, failed_goal_completion_verification,
    parse_goal_completion_verification_text,
};

/// The session id of a projection folded from no events.
pub const UNKNOWN_SESSION_ID: &str = "unknown";

/// The verification recorded when a failed or cancelled verifier left no result.
pub const MISSING_VERIFICATION_RESULT_REASON: &str =
    "The completion verifier did not return a persisted result.";

/// The first-use time of the process, standing in for the TS module load time.
fn process_initial_time() -> i64 {
    static INITIAL: OnceLock<i64> = OnceLock::new();
    *INITIAL.get_or_init(|| SystemClock::new().wall_ms())
}

/// `shouldModelCompleteUpdateContextUsed`: a completion with a query source updates the context
/// meter only for the main turn; old events without one update it unless they are tool-internal.
fn should_model_complete_update_context_used(payload: &ModelCompletePayload) -> bool {
    match &payload.query_source {
        Some(source) => source == "main_turn",
        None => payload.stop_reason != "tool_internal",
    }
}

/// The usage as `getModelUsageContextTokens` reads it: a `TokenUsage` contributes its input,
/// output and total counts.
fn completion_usage(usage: &ModelCompleteUsage) -> ModelUsage {
    match usage {
        ModelCompleteUsage::Token(tokens) => ModelUsage {
            input_tokens: Some(tokens.input_tokens),
            output_tokens: Some(tokens.output_tokens),
            total_tokens: Some(tokens.total_tokens),
            ..ModelUsage::default()
        },
        ModelCompleteUsage::Model(usage) => *usage,
    }
}

/// `value` when it is a non-empty string (a JS truthiness test of a string).
fn truthy(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

/// Decodes the payload of `event` as `T` (the TS `e.payload as T`).
fn payload<T: DeserializeOwned>(event: &SessionEvent) -> Result<T, ContractsError> {
    serde_json::from_value(event.payload.clone()).map_err(|error| {
        ContractsError::Failed(format!("{} payload: {error}", event.type_.as_str()))
    })
}

/// Sets the status of every active tool call with id `tool_call_id`.
fn set_tool_status(projection: &mut SessionProjection, tool_call_id: &str, status: ToolCallStatus) {
    for call in projection.active_tool_calls.iter_mut() {
        if call.tool_call_id == tool_call_id {
            call.status = status;
        }
    }
}

/// Folds session events into a [`SessionProjection`] (`EventReducer`).
#[derive(Debug, Clone, Copy)]
pub struct EventReducer {
    initial_time_ms: i64,
}

impl Default for EventReducer {
    fn default() -> Self {
        Self::new()
    }
}

impl EventReducer {
    /// A reducer whose empty projection carries the process's first-use time.
    pub fn new() -> Self {
        Self::with_initial_time(process_initial_time())
    }

    /// A reducer whose empty projection is created at `initial_time_ms`.
    pub fn with_initial_time(initial_time_ms: i64) -> Self {
        EventReducer { initial_time_ms }
    }

    /// `reduce(events)`: folds `events` over the empty projection of the first event's session.
    pub fn reduce(&self, events: &[SessionEvent]) -> Result<SessionProjection, ContractsError> {
        let id = events.first().map_or_else(
            || UNKNOWN_SESSION_ID.to_string(),
            |event| event.session_id.clone(),
        );
        let initial = initial_session_projection(id, self.initial_time_ms);
        events
            .iter()
            .try_fold(initial, |projection, event| self.apply(projection, event))
    }

    /// `apply(projection, event)`: the handler of the event type, or only `updatedAt` for a type
    /// without one.
    pub fn apply(
        &self,
        projection: SessionProjection,
        event: &SessionEvent,
    ) -> Result<SessionProjection, ContractsError> {
        use SessionEventType as T;
        let mut p = projection;
        let ts = event.timestamp;
        match event.type_ {
            T::SessionCreated => {
                let payload: SessionCreatedPayload = payload(event)?;
                p.id = event.session_id.clone();
                p.mode = payload.mode;
                p.plan_enabled = Some(
                    payload
                        .plan_enabled
                        .unwrap_or(payload.mode == CollaborationMode::Plan),
                );
                p.context_window = payload.context_window;
                p.created_at = ts;
                p.status = SessionStatus::Idle;
            }
            T::TurnStarted => {
                p.current_turn_id = event.turn_id.clone();
                p.last_error = None;
                p.turn_count += 1;
                p.status = SessionStatus::Running;
            }
            T::SessionCompacted => {
                // The TS reads only `payload.compactBoundary`, which `applyCompactBoundary`
                // parses with zod.
                let boundary = event
                    .payload
                    .get("compactBoundary")
                    .cloned()
                    .unwrap_or_default();
                return apply_compact_boundary(p, &boundary, ts);
            }
            T::SessionModeChanged => {
                let payload: SessionModeChangedPayload = payload(event)?;
                if let Some(grant) = &payload.permission_grant {
                    for item in p.pending_steer_inputs.iter_mut() {
                        if grant.queue_item_ids.contains(&item.pending_input_id)
                            && let Some(intent) = item.intent.as_mut()
                        {
                            intent.mode = Some(IntentMode::Yolo);
                        }
                    }
                }
                p.mode = payload.mode;
                p.plan_enabled = Some(
                    payload
                        .plan_enabled
                        .unwrap_or(payload.mode == CollaborationMode::Plan),
                );
            }
            T::CompactBoundary => return apply_compact_boundary(p, &event.payload, ts),
            T::CheckpointCreated => {
                let payload = parse_checkpoint_created_payload(&event.payload)?;
                p.last_checkpoint = Some(CheckpointProjectionInfo {
                    checkpoint_id: payload.checkpoint_id,
                    compact_boundary_id: payload.compact_boundary_id,
                    covered_by_compact: payload.covered_by_compact,
                    created_at: ts,
                    file_count: payload.file_count,
                    message_id: payload.message_id,
                    target_message_id: payload.target_message_id,
                    tool_message_id: payload.tool_message_id,
                    scope: payload.scope,
                    snapshot_ref: payload.snapshot_ref,
                });
            }
            T::RewindTriggered => {
                let payload = parse_rewind_triggered_payload(&event.payload)?;
                p.last_rewind = Some(RewindProjectionInfo {
                    compact_boundary_id: payload.compact_boundary_id,
                    reason: payload.reason,
                    rewind_id: payload.rewind_id,
                    scope: payload.scope,
                    strategy: payload.strategy,
                    target_checkpoint_id: payload.target_checkpoint_id,
                    target_message_id: payload.target_message_id,
                    triggered_at: ts,
                });
            }
            T::TurnComplete => {
                let payload: TurnCompletePayload = payload(event)?;
                p.status = SessionStatus::Idle;
                p.total_token_count += payload.token_count;
            }
            T::ModelComplete => {
                let payload: ModelCompletePayload = payload(event)?;
                if payload.query_source.as_deref()
                    == Some(GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE)
                {
                    p.target_completion_verifications
                        .push(parse_goal_completion_verification_text(&payload.content));
                } else if should_model_complete_update_context_used(&payload)
                    && let Some(context_used) =
                        get_model_usage_context_tokens(Some(&completion_usage(&payload.usage)))
                {
                    p.context_used = context_used;
                }
            }
            T::StreamingToolLedgerUpdated => {
                let payload: StreamingToolLedgerPayload = payload(event)?;
                return Ok(apply_streaming_tool_ledger_update(p, &payload, ts));
            }
            T::StreamRecoveryAnchorCreated => {
                let payload: StreamRecoveryAnchorPayload = payload(event)?;
                return Ok(apply_stream_recovery_anchor_created(p, &payload, ts));
            }
            T::TargetChanged => {
                let payload: TargetChangedPayload = payload(event)?;
                let previous_id = payload
                    .previous_target
                    .value_ref()
                    .map(|goal| &goal.target_id);
                let next_id = payload.target.as_ref().map(|goal| &goal.target_id);
                let target_changed =
                    payload.action == TargetChangedAction::Set && previous_id != next_id;
                p.target = Maybe::from_nullable(payload.target);
                if target_changed {
                    p.target_completion_verifications.clear();
                    p.target_completion_verification_timeline.clear();
                }
            }
            T::TargetCompletionVerification => {
                let payload: TargetCompletionVerificationPayload = payload(event)?;
                self.apply_target_completion_verification(&mut p, payload, ts);
            }
            T::TurnError => {
                let payload: TurnErrorPayload = payload(event)?;
                let error = payload.error;
                p.status = SessionStatus::Error;
                p.last_error = Some(ErrorInfo {
                    attribution: error.attribution,
                    code: truthy(error.code),
                    detail: truthy(error.detail),
                    type_: error.type_,
                    message: error.message,
                });
            }
            T::TurnSteerQueued => {
                let payload: TurnSteerQueuedPayload = payload(event)?;
                let index = p
                    .pending_steer_inputs
                    .iter()
                    .position(|item| item.pending_input_id == payload.pending_input_id);
                let existing = index.map(|index| &p.pending_steer_inputs[index]);
                let next = PendingSteerInputInfo {
                    pending_input_id: payload.pending_input_id,
                    input: payload.input,
                    input_preview: payload.input_preview,
                    input_size: payload.input_size,
                    command_kind: payload
                        .command_kind
                        .or(existing.and_then(|e| e.command_kind)),
                    source: payload.source.or(existing.and_then(|e| e.source)),
                    input_presentation: payload
                        .input_presentation
                        .or_else(|| existing.and_then(|e| e.input_presentation)),
                    intent: payload
                        .intent
                        .or_else(|| existing.and_then(|e| e.intent.clone())),
                    tool_disallowlist: payload
                        .tool_disallowlist
                        .or_else(|| existing.and_then(|e| e.tool_disallowlist.clone())),
                    // An edit re-sends `queued` with the same id: keep its time and position.
                    queued_at: existing.map_or(ts, |e| e.queued_at),
                    target_turn_id: payload.target_turn_id,
                    trace_id: event.trace_id.clone(),
                };
                match index {
                    Some(index) => p.pending_steer_inputs[index] = next,
                    None => p.pending_steer_inputs.push(next),
                }
            }
            T::TurnSteerDeliveryChanged => {
                let payload: TurnSteerDeliveryChangedPayload = payload(event)?;
                for item in p.pending_steer_inputs.iter_mut() {
                    if item.pending_input_id != payload.pending_input_id {
                        continue;
                    }
                    item.intent = match &payload.intent {
                        Some(intent) => Some(intent.clone()),
                        None => item.intent.take().map(|mut intent| {
                            intent.admitted_delivery = AdmittedDelivery::Queue;
                            intent.fallback_reason_code =
                                Some(payload.fallback_reason_code.clone());
                            intent
                        }),
                    };
                }
            }
            T::TurnSteerReordered => {
                let payload: TurnSteerReorderedPayload = payload(event)?;
                let by_id: HashMap<&str, &PendingSteerInputInfo> = p
                    .pending_steer_inputs
                    .iter()
                    .map(|item| (item.pending_input_id.as_str(), item))
                    .collect();
                let ordered_ids: HashSet<&str> = payload
                    .ordered_pending_input_ids
                    .iter()
                    .map(String::as_str)
                    .collect();
                let mut reordered: Vec<PendingSteerInputInfo> = payload
                    .ordered_pending_input_ids
                    .iter()
                    .filter_map(|id| by_id.get(id.as_str()).map(|item| (*item).clone()))
                    .collect();
                reordered.extend(
                    p.pending_steer_inputs
                        .iter()
                        .filter(|item| !ordered_ids.contains(item.pending_input_id.as_str()))
                        .cloned(),
                );
                for (queue_position, item) in reordered.iter_mut().enumerate() {
                    if let Some(intent) = item.intent.as_mut() {
                        intent.queue_position = Some(queue_position as i64);
                    }
                }
                p.pending_steer_inputs = reordered;
            }
            T::TurnSteerDrained => {
                let payload: TurnSteerDrainedPayload = payload(event)?;
                p.pending_steer_inputs
                    .retain(|item| !payload.pending_input_ids.contains(&item.pending_input_id));
            }
            T::TurnSteerDiscarded => {
                let payload: TurnSteerDiscardedPayload = payload(event)?;
                p.pending_steer_inputs
                    .retain(|item| !payload.pending_input_ids.contains(&item.pending_input_id));
            }
            T::ToolCallScheduled => {
                let payload: ToolCallScheduledPayload = payload(event)?;
                p.active_tool_calls.push(ActiveToolCall {
                    tool_call_id: payload.tool_call_id,
                    tool_name: payload.tool_name,
                    status: ToolCallStatus::Pending,
                    started_at: None,
                });
            }
            T::ToolCallStarted => {
                let payload: ToolCallStartedPayload = payload(event)?;
                for call in p.active_tool_calls.iter_mut() {
                    if call.tool_call_id == payload.tool_call_id {
                        call.status = ToolCallStatus::Running;
                        call.started_at = Some(payload.started_at);
                    }
                }
            }
            T::ToolCallResult => {
                let payload: ToolCallResultPayload = payload(event)?;
                let status = if payload.result.success {
                    ToolCallStatus::Completed
                } else {
                    ToolCallStatus::Failed
                };
                set_tool_status(&mut p, &payload.tool_call_id, status);
            }
            T::ToolCallError => {
                let payload: ToolCallErrorPayload = payload(event)?;
                set_tool_status(&mut p, &payload.tool_call_id, ToolCallStatus::Failed);
            }
            T::ToolBatchComplete => {
                // A batch can finish before the follow-up model request; only turn_complete
                // returns the projection to idle.
                let payload: ToolBatchCompletePayload = payload(event)?;
                p.active_tool_calls
                    .retain(|call| !payload.tool_call_ids.contains(&call.tool_call_id));
            }
            T::BackgroundTaskStarted => {
                let payload: BackgroundTaskPayloadBase = payload(event)?;
                return Ok(apply_background_task_started(p, &payload, ts));
            }
            T::BackgroundTaskUpdated => {
                let payload: BackgroundTaskPayloadBase = payload(event)?;
                return Ok(apply_background_task_updated(p, &payload, ts));
            }
            T::BackgroundTaskCompleted => {
                let payload: BackgroundTaskPayloadBase = payload(event)?;
                return Ok(apply_background_task_completed(p, &payload, ts));
            }
            T::PermissionRequested => {
                let payload: PermissionRequestedPayload = payload(event)?;
                p.pending_permissions.push(PendingPermission {
                    approval_mode: payload.approval_mode,
                    request_id: payload.request_id,
                    tool_call_id: payload.tool_call_id,
                    tool_name: payload.tool_name,
                    reason: Some(payload.reason),
                    risk_level: payload.risk_level,
                    input: Some(payload.input),
                    suggested_permission_updates: payload.suggested_permission_updates,
                    origin: payload.origin,
                    display: payload.display,
                    options_policy: payload.options_policy,
                    requested_at: ts,
                });
            }
            T::PermissionResolved => {
                let payload: PermissionResolvedPayload = payload(event)?;
                let status = if payload.decision == PermissionDecision::Deny {
                    ToolCallStatus::Denied
                } else {
                    ToolCallStatus::Completed
                };
                p.pending_permissions
                    .retain(|pending| pending.tool_call_id != payload.tool_call_id);
                set_tool_status(&mut p, &payload.tool_call_id, status);
            }
            T::PermissionDenied => {
                let payload: PermissionDeniedPayload = payload(event)?;
                p.pending_permissions
                    .retain(|pending| pending.tool_call_id != payload.tool_call_id);
                set_tool_status(&mut p, &payload.tool_call_id, ToolCallStatus::Denied);
            }
            _ => {}
        }
        p.updated_at = ts;
        Ok(p)
    }

    /// The `target_completion_verification` handler. The UI identity of a verification is target
    /// plus iteration; the verification id is one attempt, so started/completed and replays merge
    /// into one timeline item.
    fn apply_target_completion_verification(
        &self,
        p: &mut SessionProjection,
        payload: TargetCompletionVerificationPayload,
        ts: i64,
    ) {
        let timeline = &p.target_completion_verification_timeline;
        let existing_index = timeline.iter().position(|item| {
            item.verification_id == payload.verification_id
                || (payload.goal_iteration.is_some()
                    && item.target_id == payload.target_id
                    && item.goal_iteration == payload.goal_iteration)
        });
        let existing = existing_index.map(|index| &timeline[index]);
        let started_at = existing
            .and_then(|e| e.started_at)
            .or((payload.status == TargetCompletionVerificationStatus::Started).then_some(ts));
        let goal_iteration = payload
            .goal_iteration
            .or(existing.and_then(|e| e.goal_iteration))
            .unwrap_or(timeline.len() as i64 + 1);
        let anchor_assistant_message_id = truthy(
            payload
                .anchor_assistant_message_id
                .clone()
                .or_else(|| existing.and_then(|e| e.anchor_assistant_message_id.clone())),
        );
        let anchor_turn_id = truthy(
            payload
                .anchor_turn_id
                .clone()
                .or_else(|| existing.and_then(|e| e.anchor_turn_id.clone())),
        );
        let status = match payload.status {
            TargetCompletionVerificationStatus::Started => {
                TargetCompletionVerificationProjectionStatus::Started
            }
            TargetCompletionVerificationStatus::Completed => {
                TargetCompletionVerificationProjectionStatus::Completed
            }
            TargetCompletionVerificationStatus::FailedClosed => {
                TargetCompletionVerificationProjectionStatus::FailedClosed
            }
            TargetCompletionVerificationStatus::Cancelled => {
                TargetCompletionVerificationProjectionStatus::Cancelled
            }
        };
        let next_item = TargetCompletionVerificationProjectionInfo {
            target_id: payload.target_id.clone(),
            status,
            verification_id: payload.verification_id.clone(),
            verification: payload.verification.clone(),
            goal_iteration: Some(goal_iteration),
            anchor_assistant_message_id,
            anchor_turn_id,
            started_at,
            updated_at: ts,
        };
        match existing_index {
            Some(index) => p.target_completion_verification_timeline[index] = next_item,
            None => p.target_completion_verification_timeline.push(next_item),
        }
        // failed_closed and cancelled have no model_complete result event, so their conclusion
        // is added here; completed stays with model_complete so one check is not counted twice.
        if matches!(
            payload.status,
            TargetCompletionVerificationStatus::FailedClosed
                | TargetCompletionVerificationStatus::Cancelled
        ) {
            p.target_completion_verifications
                .push(payload.verification.unwrap_or_else(|| {
                    failed_goal_completion_verification(MISSING_VERIFICATION_RESULT_REASON)
                }));
        }
    }
}

impl EventReducerPort for EventReducer {
    fn reduce(&self, events: &[SessionEvent]) -> Result<SessionProjection, ContractsError> {
        EventReducer::reduce(self, events)
    }

    fn apply(
        &self,
        projection: SessionProjection,
        event: &SessionEvent,
    ) -> Result<SessionProjection, ContractsError> {
        EventReducer::apply(self, projection, event)
    }
}

/// `reduce(events)` with a default reducer.
pub fn reduce(events: &[SessionEvent]) -> Result<SessionProjection, ContractsError> {
    EventReducer::new().reduce(events)
}

/// `apply(projection, event)` with a default reducer.
pub fn apply(
    projection: SessionProjection,
    event: &SessionEvent,
) -> Result<SessionProjection, ContractsError> {
    EventReducer::new().apply(projection, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn event(type_: SessionEventType, timestamp: i64, payload: Value) -> SessionEvent {
        SessionEvent {
            id: format!("e{timestamp}"),
            session_id: "s1".to_string(),
            turn_id: Some("turn-1".to_string()),
            type_,
            timestamp,
            trace_id: "trace-1".to_string(),
            sequence_number: timestamp,
            payload,
        }
    }

    fn intent(queue_item_id: &str) -> Value {
        json!({
            "sourceCommandId": "c", "queueItemId": queue_item_id, "clientId": "cl",
            "kind": "sendText", "admissionSeq": 1, "admittedAt": 1,
            "requestedDelivery": "queue", "admittedDelivery": "queue"
        })
    }

    fn queued(id: &str, timestamp: i64, with_intent: bool) -> SessionEvent {
        let mut payload = json!({
            "pendingInputId": id, "input": id, "inputPreview": id, "inputSize": 1,
            "targetTurnId": "turn-1", "queueLength": 1
        });
        if with_intent {
            payload["intent"] = intent(id);
        }
        event(SessionEventType::TurnSteerQueued, timestamp, payload)
    }

    #[test]
    fn empty_log_is_unknown_session() {
        let projection = EventReducer::with_initial_time(5)
            .reduce(&[])
            .expect("reduce");
        assert_eq!(projection.id, UNKNOWN_SESSION_ID);
        assert_eq!(projection.created_at, 5);
        assert_eq!(projection.context_window, 200_000);
    }

    #[test]
    fn turn_and_tool_lifecycle() {
        use SessionEventType as T;
        let events = [
            event(
                T::SessionCreated,
                10,
                json!({"mode": "plan", "contextWindow": 1000}),
            ),
            event(T::TurnStarted, 11, json!({})),
            event(
                T::ToolCallScheduled,
                12,
                json!({"toolCallId": "c1", "toolName": "Read", "input": {},
                       "schedule": {"parallelGroups": [["c1"]], "executionOrder": ["c1"]}}),
            ),
            event(
                T::ToolCallStarted,
                13,
                json!({"toolCallId": "c1", "startedAt": "1970-01-01T00:00:00.013Z"}),
            ),
            event(
                T::ToolCallResult,
                14,
                json!({"toolCallId": "c1", "result": {"success": false, "content": ""},
                       "duration": 1}),
            ),
            event(T::Interrupt, 15, json!(null)),
        ];
        let reducer = EventReducer::with_initial_time(0);
        let mut projection = initial_session_projection("s1".to_string(), 0);
        for (index, e) in events.iter().enumerate() {
            projection = match reducer.apply(projection.clone(), e) {
                Ok(next) => next,
                Err(error) => panic!("event {index} ({:?}): {error}", e.type_),
            };
        }
        assert_eq!(projection.mode, CollaborationMode::Plan);
        assert_eq!(projection.plan_enabled, Some(true));
        assert_eq!(projection.created_at, 10);
        assert_eq!(projection.turn_count, 1);
        assert_eq!(projection.status, SessionStatus::Running);
        assert_eq!(projection.current_turn_id.as_deref(), Some("turn-1"));
        assert_eq!(projection.active_tool_calls.len(), 1);
        assert_eq!(
            projection.active_tool_calls[0].status,
            ToolCallStatus::Failed
        );
        assert_eq!(projection.active_tool_calls[0].started_at, Some(13));
        assert_eq!(projection.updated_at, 15);

        let done = reducer
            .apply(
                projection,
                &event(
                    T::TurnComplete,
                    16,
                    json!({"response": "", "tokenCount": 42, "toolCallCount": 1,
                           "duration": 1, "resultType": "success"}),
                ),
            )
            .expect("turn complete");
        assert_eq!(done.status, SessionStatus::Idle);
        assert_eq!(done.total_token_count, 42);
    }

    #[test]
    fn steer_queue_edit_reorder_and_grant() {
        use SessionEventType as T;
        let reducer = EventReducer::with_initial_time(0);
        let events = [
            queued("a", 1, true),
            queued("b", 2, false),
            queued("c", 3, true),
            queued("a", 4, true),
            event(
                T::TurnSteerReordered,
                5,
                json!({
                    "orderedPendingInputIds": ["c", "a"], "targetTurnId": "turn-1"
                }),
            ),
        ];
        let projection = reducer.reduce(&events).expect("reduce");
        let ids: Vec<&str> = projection
            .pending_steer_inputs
            .iter()
            .map(|item| item.pending_input_id.as_str())
            .collect();
        assert_eq!(ids, ["c", "a", "b"]);
        assert_eq!(projection.pending_steer_inputs[1].queued_at, 1);
        let positions: Vec<Option<i64>> = projection
            .pending_steer_inputs
            .iter()
            .map(|item| {
                item.intent
                    .as_ref()
                    .and_then(|intent| intent.queue_position)
            })
            .collect();
        assert_eq!(positions, [Some(0), Some(1), None]);

        let granted = reducer.apply(
            projection,
            &event(
                T::SessionModeChanged,
                6,
                json!({
                    "permissionGrant": {"interactionId": "i", "queueItemIds": ["a", "b"]},
                    "mode": "build", "previousMode": "plan", "source": "command"
                }),
            ),
        );
        match granted {
            Ok(granted) => {
                let modes: Vec<Option<IntentMode>> = granted
                    .pending_steer_inputs
                    .iter()
                    .map(|item| item.intent.as_ref().and_then(|intent| intent.mode))
                    .collect();
                assert_eq!(modes, [None, Some(IntentMode::Yolo), None]);
                assert_eq!(granted.plan_enabled, Some(false));
            }
            Err(error) => panic!("session_mode_changed: {error}"),
        }
    }

    #[test]
    fn target_verification_merges_by_iteration() {
        use SessionEventType as T;
        let reducer = EventReducer::with_initial_time(0);
        let events = [
            event(
                T::TargetCompletionVerification,
                1,
                json!({
                    "targetId": "t", "status": "started", "verificationId": "v1",
                    "anchorTurnId": "turn-9"
                }),
            ),
            event(
                T::TargetCompletionVerification,
                2,
                json!({
                    "targetId": "t", "status": "cancelled", "verificationId": "v2",
                    "goalIteration": 1
                }),
            ),
        ];
        let projection = reducer.reduce(&events).expect("reduce");
        let timeline = &projection.target_completion_verification_timeline;
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline[0].verification_id, "v2");
        assert_eq!(timeline[0].started_at, Some(1));
        assert_eq!(timeline[0].goal_iteration, Some(1));
        assert_eq!(timeline[0].anchor_turn_id.as_deref(), Some("turn-9"));
        assert_eq!(
            timeline[0].status,
            TargetCompletionVerificationProjectionStatus::Cancelled
        );
        assert_eq!(projection.target_completion_verifications.len(), 1);
        assert_eq!(
            projection.target_completion_verifications[0].reason,
            MISSING_VERIFICATION_RESULT_REASON
        );
    }

    #[test]
    fn model_complete_updates_context_for_main_turn_only() {
        use SessionEventType as T;
        let reducer = EventReducer::with_initial_time(0);
        let usage = json!({"inputTokens": 100, "outputTokens": 20, "totalTokens": 120});
        let projection = reducer
            .reduce(&[
                event(T::ModelComplete, 1, json!({
                    "content": "", "stopReason": "stop", "usage": usage, "querySource": "main_turn"
                })),
                event(T::ModelComplete, 2, json!({
                    "content": "", "stopReason": "tool_internal", "usage": {"inputTokens": 5}
                })),
            ])
            .expect("reduce");
        assert_eq!(projection.context_used, 120);
        assert_eq!(projection.updated_at, 2);
    }

    #[test]
    fn undecodable_payload_and_bad_boundary_fail() {
        use SessionEventType as T;
        let reducer = EventReducer::with_initial_time(0);
        assert!(
            reducer
                .reduce(&[event(T::TurnComplete, 1, json!({}))])
                .is_err()
        );
        assert!(
            reducer
                .reduce(&[event(T::CompactBoundary, 1, json!({}))])
                .is_err()
        );
        assert!(
            reducer
                .reduce(&[event(T::SessionCompacted, 1, json!({}))])
                .is_err()
        );
    }
}
