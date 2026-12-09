//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/streaming-tool-synthetic-result.ts`
//! (71 lines): the synthetic failed result of a streamed tool call that a stream recovery
//! interrupted, and its ToolCallError event.
//!
//! Differences, each forced by the port: `new Date()` is epoch milliseconds (`startedAt` /
//! `completedAt` are `i64` in `ToolExecutionResult`).

use serde_json::{Value, json};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::shared::create_part_id;
use zc_contracts::model::index::ModelToolCall;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::SessionEventType;
use crate::runtime::helpers::index::to_record_input;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::{RuntimeError, StreamedToolExecutionResult};
use crate::tool::types::{ToolExecutionError, ToolExecutionResult};
use zc_contracts::model::index::ModelMessageContent;
use zc_rt::{Clock, SystemClock};

/// `STREAM_RECOVERY_TOOL_ERROR_TYPE`.
pub const STREAM_RECOVERY_TOOL_ERROR_TYPE: &str = "stream_recovery_interrupted_tool";

/// `TOOL_NOT_EXECUTED_MESSAGE`.
pub const TOOL_NOT_EXECUTED_MESSAGE: &str = "Tool execution was interrupted during streaming recovery before this tool was executed. Treat this tool call as failed and do not retry blindly.";

/// `TOOL_STATE_UNKNOWN_MESSAGE`.
pub const TOOL_STATE_UNKNOWN_MESSAGE: &str = "Tool execution was interrupted during streaming recovery before a result was committed. Side effects may be unknown; inspect current state before retrying.";

/// `type SyntheticStreamedToolReason = "not_executed" | "unknown_execution_state"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntheticStreamedToolResultReason {
    /// `"not_executed"`.
    NotExecuted,
    /// `"unknown_execution_state"`.
    UnknownExecutionState,
}

/// `createSyntheticStreamedToolResult(toolCall, reason)`.
pub fn create_synthetic_streamed_tool_result(
    tool_call: &ModelToolCall,
    reason: SyntheticStreamedToolResultReason,
) -> StreamedToolExecutionResult {
    let now = SystemClock::new().wall_ms();
    let message = match reason {
        SyntheticStreamedToolResultReason::NotExecuted => TOOL_NOT_EXECUTED_MESSAGE,
        SyntheticStreamedToolResultReason::UnknownExecutionState => TOOL_STATE_UNKNOWN_MESSAGE,
    };
    let result = ToolExecutionResult {
        tool_call_id: tool_call.id.to_string(),
        tool_name: tool_call.name.clone(),
        success: false,
        output: Value::Null,
        turn_control: None,
        follow_up_user_input: None,
        display: None,
        model_content: Some(ModelMessageContent::Text(message.to_owned())),
        read_file_state_metadata: None,
        serialization: None,
        performance: None,
        error: Some(ToolExecutionError {
            type_: STREAM_RECOVERY_TOOL_ERROR_TYPE.to_owned(),
            message: message.to_owned(),
            code: None,
            detail: None,
            reason_source: None,
            stack: None,
        }),
        duration_ms: 0,
        started_at: now,
        completed_at: now,
    };

    StreamedToolExecutionResult {
        input: to_record_input(&tool_call.input),
        ledger_recorded: Some(false),
        part_id: create_part_id(None),
        result,
        tool_call_id: tool_call.id.clone(),
    }
}

/// `emitSyntheticStreamedToolError(runtime, events, traceContext, result)`.
pub fn emit_synthetic_streamed_tool_error(
    runtime: &AgentRuntime,
    events: &mut Vec<SessionEvent>,
    trace_context: &TraceContext,
    result: &ToolExecutionResult,
) -> Result<(), RuntimeError> {
    let Some(error) = result.error.as_ref() else {
        return Ok(());
    };
    let event = create_event(
        runtime,
        SessionEventType::ToolCallError,
        json!({
            "toolCallId": result.tool_call_id,
            "error": error,
        }),
        trace_context,
    );
    append_event(runtime, event.clone(), trace_context)?;
    events.push(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of lanes/t10/synthetic_result_probe.ts (the original run as it is): reason x input.
    #[test]
    fn synthetic_results_match_the_original() {
        let rows = [
            (
                SyntheticStreamedToolResultReason::NotExecuted,
                json!({ "path": "a.txt" }),
                json!({ "path": "a.txt" }),
                TOOL_NOT_EXECUTED_MESSAGE,
            ),
            (
                SyntheticStreamedToolResultReason::NotExecuted,
                json!("raw"),
                json!({ "value": "raw" }),
                TOOL_NOT_EXECUTED_MESSAGE,
            ),
            (
                SyntheticStreamedToolResultReason::UnknownExecutionState,
                Value::Null,
                json!({ "value": null }),
                TOOL_STATE_UNKNOWN_MESSAGE,
            ),
        ];
        assert_eq!(
            TOOL_NOT_EXECUTED_MESSAGE,
            "Tool execution was interrupted during streaming recovery before this tool was executed. Treat this tool call as failed and do not retry blindly."
        );
        assert_eq!(
            TOOL_STATE_UNKNOWN_MESSAGE,
            "Tool execution was interrupted during streaming recovery before a result was committed. Side effects may be unknown; inspect current state before retrying."
        );
        for (reason, input, expected_input, message) in rows {
            let call = ModelToolCall {
                id: "call_1".to_owned(),
                name: "Read".to_owned(),
                input,
                provider_executed: None,
            };
            let streamed = create_synthetic_streamed_tool_result(&call, reason);
            assert_eq!(Value::Object(streamed.input), expected_input);
            assert_eq!(streamed.ledger_recorded, Some(false));
            assert_eq!(streamed.tool_call_id.to_string(), "call_1");
            let result = streamed.result;
            assert_eq!(result.tool_call_id, "call_1");
            assert_eq!(result.tool_name, "Read");
            assert!(!result.success);
            assert_eq!(result.output, Value::Null);
            assert_eq!(
                result.model_content,
                Some(ModelMessageContent::Text(message.to_owned()))
            );
            let error = result.error.expect("error");
            assert_eq!(error.type_, "stream_recovery_interrupted_tool");
            assert_eq!(error.message, message);
            assert_eq!(result.duration_ms, 0);
            assert_eq!(result.started_at, result.completed_at);
        }
    }
}
