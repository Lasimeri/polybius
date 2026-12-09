//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/websearch-support.ts` (18 lines):
//! `webSearchTraceFromContext`, the trace context of WebSearch's inner model request.

use serde_json::{Map, Value};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::types::ToolExecutionContext;

const WEBSEARCH_TOOL_NAME: &str = "WebSearch";

/// `webSearchTraceFromContext(context)`.
pub fn web_search_trace_from_context(context: &ToolExecutionContext) -> TraceContext {
    let mut attributes = Map::new();
    attributes.insert(
        "toolCallId".to_string(),
        Value::String(context.tool_call_id.clone()),
    );
    attributes.insert(
        "toolName".to_string(),
        Value::String(WEBSEARCH_TOOL_NAME.to_string()),
    );
    TraceContext {
        trace_id: context.trace_id.clone(),
        span_id: context.span_id.clone(),
        parent_span_id: context.parent_span_id.clone(),
        session_id: Some(context.session_id.clone()),
        turn_id: context.turn_id.clone(),
        attributes: Some(attributes),
        ..TraceContext::new(context.trace_id.clone())
    }
}
