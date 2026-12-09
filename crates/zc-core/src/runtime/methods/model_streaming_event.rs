//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-streaming-event.ts` (14
//! lines): one ModelStreaming event, appended and collected.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `&AgentRuntime`; `createEvent` and
//! `appendEvent` are the free functions of `methods/events.rs`, each locking by itself.

use zc_contracts::events::session_events::{ModelStreamingPayload, SessionEvent, SessionEventType};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::RuntimeError;

/// `emitModelStreamingEvent(payload, traceContext, events)`.
pub fn emit_model_streaming_event(
    runtime: &AgentRuntime,
    payload: ModelStreamingPayload,
    trace_context: &TraceContext,
    events: &mut Vec<SessionEvent>,
) -> Result<(), RuntimeError> {
    let payload =
        serde_json::to_value(&payload).expect("ModelStreamingPayload serializes: plain data");
    let event = create_event(
        runtime,
        SessionEventType::ModelStreaming,
        payload,
        trace_context,
    );
    append_event(runtime, event.clone(), trace_context)?;
    events.push(event);
    Ok(())
}
