//! Port of `apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts` (1,541
//! lines), PARTIAL: the event half (`mapSessionEvent`, `mapSessionEventForProtocol`,
//! `mapSessionEvents`, `shouldExposeSessionEventToProtocol` and their helpers), which the CLI's
//! stream-json output uses. Not ported yet: the snapshot half (`buildSessionSnapshot`,
//! `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`,
//! goals, todo groups), which needs message_mapper.rs, model_mapper.rs and slash_commands.rs.
//!
//! Differences from the TypeScript:
//! - A mapped event is the JSON object itself, keys in the original's order (a consumer reads the
//!   lines of stream-json; `ZCodeSessionEvent` of zc-shared has the schema's order).
//! - The payloads of this program carry a `Date` as its ISO text. `startedAt` of a started tool
//!   call is always such a date, so an ISO text becomes milliseconds, as the original's `Date`
//!   does; the original leaves a text (which its runtime never puts there) as it is.

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_json::Maybe;
use zc_json::date::parse_iso;
use zc_json::number::is_js_whitespace;
use zc_shared::zcode_api_retry_status::{
    zcode_api_retry_from_model_network_status_payload, zcode_api_retry_from_stream_recovery_payload,
};
use zc_shared::zcode_protocol::index::ZCodeSessionEventType;
use zc_shared::zcode_protocol_legacy_types::ZCodeDeliveryKind;

use crate::permission_options::{
    PermissionOptionSource, build_protocol_permission_options, to_legacy_permission_options_policy,
};

/// `mapSessionEvent(event, deliveryKind, { seq })`.
pub fn map_session_event(
    event: &SessionEvent,
    delivery_kind: Option<ZCodeDeliveryKind>,
    seq: Option<i64>,
) -> Value {
    let mut mapped = Map::new();
    let mut set = |key: &str, value: Value| {
        mapped.insert(key.to_string(), value);
    };
    if let Some(delivery_kind) = delivery_kind {
        set("deliveryKind", json!(delivery_kind));
    }
    set("eventId", json!(event.id));
    set("payload", map_session_event_payload(event));
    set("seq", json!(seq.unwrap_or(event.sequence_number)));
    set("sessionId", json!(event.session_id));
    set("timestamp", json!(event.timestamp));
    set("traceId", json!(event.trace_id));
    if let Some(turn_id) = &event.turn_id {
        set("turnId", json!(turn_id));
    }
    set("type", json!(map_session_event_type(event.type_)));
    Value::Object(mapped)
}

/// `mapSessionEventForProtocol(event, deliveryKind, { seq })`: `None` for an event the protocol
/// does not show.
pub fn map_session_event_for_protocol(
    event: &SessionEvent,
    delivery_kind: Option<ZCodeDeliveryKind>,
    seq: Option<i64>,
) -> Option<Value> {
    should_expose_session_event_to_protocol(event)
        .then(|| map_session_event(event, delivery_kind, seq))
}

/// `mapSessionEvents(events, deliveryKind)`.
pub fn map_session_events(
    events: &[SessionEvent],
    delivery_kind: Option<ZCodeDeliveryKind>,
) -> Vec<Value> {
    events
        .iter()
        .filter_map(|event| map_session_event_for_protocol(event, delivery_kind, None))
        .collect()
}

/// `shouldExposeSessionEventToProtocol(event)`.
pub fn should_expose_session_event_to_protocol(event: &SessionEvent) -> bool {
    match event.type_ {
        // The replay ledger of the runtime carries the same full tool input several times; the
        // interface has the life of a tool from the streaming and tool events already.
        SessionEventType::StreamingToolLedgerUpdated
        // The current protocol has its own projection of workflow runs.
        | SessionEventType::DynamicWorkflowRunProgress => false,
        SessionEventType::ModelStreaming => {
            let text = |key: &str| event.payload.get(key).and_then(Value::as_str);
            match text("kind") {
                Some("text_delta" | "reasoning_delta") => {
                    text("delta").is_some_and(|delta| !delta.is_empty())
                }
                // The interface previews the arguments of a tool while the model writes them.
                Some("tool_input_start" | "tool_input_delta" | "tool_input_end" | "tool_call") => {
                    true
                }
                _ => false,
            }
        }
        _ => true,
    }
}

fn as_record(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// `{ ...payload, [key]: value }`.
fn with(payload: &Value, key: &str, value: Value) -> Value {
    let mut record = as_record(payload);
    record.insert(key.to_string(), value);
    Value::Object(record)
}

fn map_session_event_payload(event: &SessionEvent) -> Value {
    let payload = &event.payload;
    let kind = |kind: &str| with(payload, "kind", json!(kind));
    match event.type_ {
        SessionEventType::ModelRequest => map_model_request_payload(payload),
        SessionEventType::ModelNetworkStatus => {
            let record = as_record(payload);
            // A retry is a state of the running request, not content of a message: it goes into
            // the private meta the application reads.
            match zcode_api_retry_from_model_network_status_payload(&record) {
                Maybe::Absent => Value::Object(record),
                Maybe::Null => with_api_retry(record, Value::Null),
                Maybe::Value(retry) => with_api_retry(record, retry_json(&retry)),
            }
        }
        SessionEventType::StreamRecoveryAnchorCreated
        | SessionEventType::StreamRecoveryStarted
        | SessionEventType::StreamRecoveryAnchorSelected
        | SessionEventType::StreamRecoveryRetryStarted
        | SessionEventType::StreamRecoveryTailDiscarded
        | SessionEventType::StreamRecoveryBlocked => {
            let record = as_record(payload);
            match zcode_api_retry_from_stream_recovery_payload(Some(payload)) {
                Some(retry) => with_api_retry(record, retry_json(&retry)),
                None => Value::Object(record),
            }
        }
        SessionEventType::ToolCallScheduled => kind("scheduled"),
        SessionEventType::ToolCallStarted => {
            let started_at = protocol_instant_value(payload.get("startedAt"))
                .unwrap_or_else(|| json!(event.timestamp));
            with(
                &with(payload, "startedAt", started_at),
                "kind",
                json!("started"),
            )
        }
        SessionEventType::ToolCallProgress => kind("progress"),
        SessionEventType::ToolCallResult => kind("result"),
        SessionEventType::ToolCallError => kind("error"),
        SessionEventType::ToolBatchComplete => kind("batch"),
        SessionEventType::PermissionRequested => map_permission_requested_payload(payload),
        // The refusal reuses the event of the answer; only `deny` closes the tool's card.
        SessionEventType::PermissionDenied => with(payload, "decision", json!("deny")),
        _ => payload.clone(),
    }
}

fn protocol_instant_value(value: Option<&Value>) -> Option<Value> {
    match value? {
        Value::Number(number) => Some(Value::Number(number.clone())),
        Value::String(text) if !text.trim_matches(is_js_whitespace).is_empty() => {
            Some(parse_iso(text).map_or_else(|| json!(text), |ms| json!(ms)))
        }
        _ => None,
    }
}

/// The messages of a request are the whole context sent to the model and stay inside the core:
/// only their number goes out (a record without messages carries the number already).
fn map_model_request_payload(payload: &Value) -> Value {
    let message_count = match (payload.get("messageCount"), payload.get("messages")) {
        (Some(count @ Value::Number(_)), _) => count.clone(),
        (_, Some(Value::Array(messages))) => json!(messages.len()),
        _ => json!(0),
    };
    let mut result = Map::new();
    result.insert("messageCount".to_string(), message_count);
    for key in [
        "providerId",
        "modelId",
        "temperature",
        "maxTokens",
        "toolCount",
        "iteration",
    ] {
        if let Some(value) = payload.get(key) {
            result.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(result)
}

fn retry_json(retry: &impl serde::Serialize) -> Value {
    serde_json::to_value(retry).unwrap_or_default()
}

/// `{ ...record, _meta: { ...meta, zcode: { ...zcodeMeta, apiRetry } } }`.
fn with_api_retry(record: Map<String, Value>, api_retry: Value) -> Value {
    let record = Value::Object(record);
    let meta = record.get("_meta").cloned().unwrap_or_default();
    let zcode = meta.get("zcode").cloned().unwrap_or_default();
    let zcode = with(&zcode, "apiRetry", api_retry);
    with(&record, "_meta", with(&meta, "zcode", zcode))
}

/// `display` and `optionsPolicy` never leave: the strict schema of an old desktop would drop the
/// whole request, and with it the question itself. The policy still works, since it takes
/// options away here.
fn map_permission_requested_payload(payload: &Value) -> Value {
    let mut record = as_record(payload);
    record.shift_remove("display");
    let policy = record
        .shift_remove("optionsPolicy")
        .and_then(|policy| serde_json::from_value(policy).ok());
    let source = PermissionOptionSource {
        user_once: payload.get("approvalMode").and_then(Value::as_str) == Some("user-once"),
        input: payload.get("input").cloned(),
        suggested_permission_updates: payload
            .get("suggestedPermissionUpdates")
            .and_then(|updates| serde_json::from_value(updates.clone()).ok()),
        options_policy: to_legacy_permission_options_policy(policy),
        tool_name: payload
            .get("toolName")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
    };
    record.insert(
        "options".to_string(),
        Value::Array(build_protocol_permission_options(&source)),
    );
    Value::Object(record)
}

fn map_session_event_type(type_: SessionEventType) -> ZCodeSessionEventType {
    match type_ {
        SessionEventType::SessionCreated => ZCodeSessionEventType::SessionCreated,
        SessionEventType::SessionResumed => ZCodeSessionEventType::SessionResumed,
        SessionEventType::SessionTitleUpdated => ZCodeSessionEventType::SessionTitleUpdated,
        SessionEventType::SessionEnded => ZCodeSessionEventType::SessionClosed,
        SessionEventType::TurnStarted => ZCodeSessionEventType::TurnStarted,
        SessionEventType::TurnSteerQueued => ZCodeSessionEventType::TurnSteerQueued,
        SessionEventType::TurnSteerDrained => ZCodeSessionEventType::TurnSteerDrained,
        SessionEventType::TurnComplete => ZCodeSessionEventType::TurnCompleted,
        SessionEventType::TurnError => ZCodeSessionEventType::TurnFailed,
        SessionEventType::UserMessage
        | SessionEventType::AssistantMessage
        | SessionEventType::SystemMessage => ZCodeSessionEventType::MessageUpserted,
        SessionEventType::ModelStreaming => ZCodeSessionEventType::ModelStreaming,
        SessionEventType::ToolCallScheduled
        | SessionEventType::ToolCallStarted
        | SessionEventType::ToolCallProgress
        | SessionEventType::ToolCallResult
        | SessionEventType::ToolCallError
        | SessionEventType::ToolBatchComplete => ZCodeSessionEventType::ToolUpdated,
        SessionEventType::PermissionRequested => ZCodeSessionEventType::PermissionRequested,
        SessionEventType::PermissionResolved | SessionEventType::PermissionDenied => {
            ZCodeSessionEventType::PermissionResolved
        }
        SessionEventType::CheckpointCreated => ZCodeSessionEventType::CheckpointCreated,
        SessionEventType::RewindTriggered => ZCodeSessionEventType::RewindTriggered,
        SessionEventType::StreamRecoveryAnchorCreated
        | SessionEventType::StreamRecoveryStarted
        | SessionEventType::StreamRecoveryAnchorSelected
        | SessionEventType::StreamRecoveryRetryStarted
        | SessionEventType::StreamRecoveryTailDiscarded
        | SessionEventType::StreamRecoveryBlocked => ZCodeSessionEventType::StreamRecoveryUpdated,
        _ => ZCodeSessionEventType::SessionUpdated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(type_: &str, payload: &Value, turn_id: &Value) -> SessionEvent {
        SessionEvent {
            id: "evt_1".to_string(),
            session_id: "sess_1".to_string(),
            turn_id: turn_id.as_str().map(str::to_string),
            type_: serde_json::from_value(json!(type_)).expect("an event type"),
            timestamp: 1_797_928_432_658,
            trace_id: "trace_1".to_string(),
            sequence_number: 7,
            payload: payload.clone(),
        }
    }

    /// Every `event`, `exposed`, `delivery` and `events` row of
    /// lanes/t23/event_mapper_probe.out, compared as text (the order of the keys counts). The one
    /// row whose `startedAt` is an ISO text is the difference the module text states.
    #[test]
    fn events_are_mapped_as_recorded() {
        let (mut events, mut exposed, mut dates) = (0, 0, 0);
        for line in include_str!("../../../../lanes/t23/event_mapper_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let input = &row[1];
            let of_input = || {
                event(
                    input["type"].as_str().expect("a type"),
                    &input["payload"],
                    &input["turnId"],
                )
            };
            let answer = match row[0].as_str() {
                Some("event") => {
                    events += 1;
                    map_session_event(&of_input(), None, None)
                }
                Some("exposed") => {
                    exposed += 1;
                    json!(should_expose_session_event_to_protocol(&of_input()))
                }
                Some("delivery") => map_session_event(
                    &event(
                        "turn_complete",
                        &json!({ "response": "r" }),
                        &json!("turn_1"),
                    ),
                    Some(ZCodeDeliveryKind::DesktopContinuous),
                    Some(99),
                ),
                Some("events") => json!(map_session_events(
                    &[
                        event("turn_complete", &json!({}), &Value::Null),
                        event("model_streaming", &json!({ "kind": "start" }), &Value::Null),
                        event("session_ended", &json!({}), &Value::Null),
                    ],
                    None
                )),
                _ => continue,
            };
            let mut expected = row[2].clone();
            if row[0] == "event"
                && input["type"] == "tool_call_started"
                && input["payload"]["startedAt"] == "2026-12-22T00:00:00.000Z"
            {
                dates += 1;
                expected["payload"]["startedAt"] = json!(1_797_897_600_000_i64);
            }
            assert_eq!(answer.to_string(), expected.to_string(), "row {line}");
        }
        assert_eq!(events, exposed - 9 + 29);
        assert_eq!(dates, 1);
    }
}
