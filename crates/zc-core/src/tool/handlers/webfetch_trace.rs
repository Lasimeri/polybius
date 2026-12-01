//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-trace.ts`: the network
//! status events of a WebFetch request and the trace context of its calls.

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::handlers::webfetch_constants::WEBFETCH_TOOL_NAME;
use crate::tool::types::ToolExecutionContext;

/// Publishes a `network_request_status` event with `payload` (a `NetworkRequestStatusPayload`
/// object) through the context's emitter, when it has one.
pub fn emit_network_request_status(context: &ToolExecutionContext, payload: Map<String, Value>) {
    let Some(emit) = &context.emit_event else {
        return;
    };
    emit(SessionEvent {
        id: zc_libs::ids::uuid_v4(),
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        type_: SessionEventType::NetworkRequestStatus,
        timestamp: now_ms(),
        trace_id: context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    });
}

/// Milliseconds since the epoch (`Date.now()`).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The trace of the call, with the call and the tool as attributes.
pub fn trace_from_context(context: &ToolExecutionContext) -> TraceContext {
    let mut attributes = Map::new();
    attributes.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.as_str()),
    );
    attributes.insert("toolName".to_string(), Value::from(WEBFETCH_TOOL_NAME));
    TraceContext {
        trace_id: context.trace_id.clone(),
        query_id: None,
        span_id: context.span_id.clone(),
        parent_span_id: context.parent_span_id.clone(),
        parent_id: None,
        session_id: Some(context.session_id.clone()),
        turn_id: context.turn_id.clone(),
        attributes: Some(attributes),
    }
}
