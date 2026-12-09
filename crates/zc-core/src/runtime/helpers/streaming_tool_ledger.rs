//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/streaming-tool-ledger.ts` (136
//! lines): the ids and the session events of the streaming tool ledger and its recovery anchors.
//!
//! `entry.permission` of the original is `entry.declaration.permission` (the `ToolEntry` holds
//! its `ToolContractDeclaration` as a field).
//!
//! Mapping: `Date` fields are epoch milliseconds (`i64`); `events.push(event)` is a
//! `&mut Vec<SessionEvent>`.

/// `END_OF_STREAM_ATTEMPT_SUFFIX`.
const END_OF_STREAM_ATTEMPT_SUFFIX: &str = "end-of-stream";
/// `TOOL_RESULT_ANCHOR_SUFFIX`.
const TOOL_RESULT_ANCHOR_SUFFIX: &str = "tool-result";

/// `createStreamingToolAttemptId(assistantMessageId)`.
pub fn create_streaming_tool_attempt_id(assistant_message_id: &str) -> String {
    format!("{assistant_message_id}:{END_OF_STREAM_ATTEMPT_SUFFIX}")
}

/// `createStreamRecoveryAnchorId(assistantMessageId, toolCallId)`.
pub fn create_stream_recovery_anchor_id(assistant_message_id: &str, tool_call_id: &str) -> String {
    format!("{assistant_message_id}:{tool_call_id}:{TOOL_RESULT_ANCHOR_SUFFIX}")
}

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::events::stream_recovery_events::{
    StreamRecoveryAnchorKind, StreamRecoveryAnchorPayload, StreamingToolExecutionTiming,
    StreamingToolLedgerPayload, StreamingToolLedgerStatus,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, ToolCallId};
use zc_contracts::model::index::ModelToolSideEffectScope;
use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::turn_state::ToolCall;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::events;
use crate::runtime::types::RuntimeError;

/// `DEFAULT_EXECUTION_TIMING`.
const DEFAULT_EXECUTION_TIMING: StreamingToolExecutionTiming =
    StreamingToolExecutionTiming::EndOfStream;

/// `LedgerToolMetadata`.
struct LedgerToolMetadata {
    read_only: Option<bool>,
    destructive: Option<bool>,
    concurrent_safe: Option<bool>,
    side_effect_scope: Option<ModelToolSideEffectScope>,
}

/// `EmitLedgerUpdateOptions`.
pub struct EmitLedgerUpdateOptions<'a> {
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `toolCall`.
    pub tool_call: &'a ToolCall,
    /// `status`.
    pub status: StreamingToolLedgerStatus,
    /// `input`.
    pub input: Option<Map<String, Value>>,
    /// `startedAt`.
    pub started_at: Option<i64>,
    /// `committedAt`.
    pub committed_at: Option<i64>,
    /// `resultPartId`.
    pub result_part_id: Option<PartId>,
    /// `recoveryAnchorId`.
    pub recovery_anchor_id: Option<String>,
    /// `blockedReason`.
    pub blocked_reason: Option<String>,
    /// `executionTiming`.
    pub execution_timing: Option<StreamingToolExecutionTiming>,
}

/// `EmitRecoveryAnchorOptions`.
pub struct EmitRecoveryAnchorOptions {
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `toolCallId`.
    pub tool_call_id: ToolCallId,
    /// `toolName`.
    pub tool_name: String,
    /// `success`.
    pub success: bool,
    /// `resultPartId`.
    pub result_part_id: Option<PartId>,
    /// `committedAt`.
    pub committed_at: i64,
}

/// `emitStreamingToolLedgerUpdate(runtime, events, traceContext, options)`.
pub fn emit_streaming_tool_ledger_update(
    runtime: &AgentRuntime,
    session_events: &mut Vec<SessionEvent>,
    trace_context: &TraceContext,
    options: EmitLedgerUpdateOptions<'_>,
) -> Result<SessionEvent, RuntimeError> {
    let metadata = get_ledger_tool_metadata(runtime, &options.tool_call.base.name);
    let payload = StreamingToolLedgerPayload {
        attempt_id: create_streaming_tool_attempt_id(&options.assistant_message_id),
        assistant_message_id: options.assistant_message_id.clone(),
        tool_call_id: options.tool_call.base.id.clone(),
        tool_name: options.tool_call.base.name.clone(),
        status: options.status,
        execution_timing: options.execution_timing.unwrap_or(DEFAULT_EXECUTION_TIMING),
        input: options.input,
        read_only: metadata.read_only,
        destructive: metadata.destructive,
        concurrent_safe: metadata.concurrent_safe,
        side_effect_scope: metadata.side_effect_scope,
        started_at: options.started_at,
        committed_at: options.committed_at,
        result_part_id: options.result_part_id,
        recovery_anchor_id: options.recovery_anchor_id,
        blocked_reason: options.blocked_reason,
    };
    let event = events::create_event(
        runtime,
        SessionEventType::StreamingToolLedgerUpdated,
        serde_json::to_value(&payload).expect("a ledger payload serializes"),
        trace_context,
    );
    events::append_event(runtime, event.clone(), trace_context)?;
    session_events.push(event.clone());
    Ok(event)
}

/// `emitStreamRecoveryAnchor(runtime, events, traceContext, options)`.
pub fn emit_stream_recovery_anchor(
    runtime: &AgentRuntime,
    session_events: &mut Vec<SessionEvent>,
    trace_context: &TraceContext,
    options: EmitRecoveryAnchorOptions,
) -> Result<SessionEvent, RuntimeError> {
    let anchor_id =
        create_stream_recovery_anchor_id(&options.assistant_message_id, &options.tool_call_id);
    let payload = StreamRecoveryAnchorPayload {
        anchor_id,
        attempt_id: create_streaming_tool_attempt_id(&options.assistant_message_id),
        kind: if options.success {
            StreamRecoveryAnchorKind::ToolResult
        } else {
            StreamRecoveryAnchorKind::ToolError
        },
        assistant_message_id: Some(options.assistant_message_id),
        tool_call_id: Some(options.tool_call_id.clone()),
        tool_name: Some(options.tool_name),
        result_part_id: options.result_part_id,
        committed_tool_call_ids: vec![options.tool_call_id],
        committed_at: options.committed_at,
    };
    let event = events::create_event(
        runtime,
        SessionEventType::StreamRecoveryAnchorCreated,
        serde_json::to_value(&payload).expect("an anchor payload serializes"),
        trace_context,
    );
    events::append_event(runtime, event.clone(), trace_context)?;
    session_events.push(event.clone());
    Ok(event)
}

/// `getLedgerToolMetadata(runtime, toolName)`.
fn get_ledger_tool_metadata(runtime: &AgentRuntime, tool_name: &str) -> LedgerToolMetadata {
    let entry = runtime.lock().registry.get(tool_name);
    let Some(entry) = entry else {
        return LedgerToolMetadata {
            read_only: None,
            destructive: None,
            concurrent_safe: None,
            side_effect_scope: None,
        };
    };
    let metadata = &entry.metadata;
    // `entry?.permission?.sideEffectScope ?? metadata?.sideEffectScope`: an entry always
    // has its declaration's permission, so the metadata fallback is not reached.
    let side_effect_scope = entry.declaration.permission.side_effect_scope;
    LedgerToolMetadata {
        read_only: Some(metadata.read_only && side_effect_scope == ModelToolSideEffectScope::None),
        destructive: Some(metadata.destructive),
        concurrent_safe: Some(metadata.concurrent_safe),
        side_effect_scope: Some(side_effect_scope),
    }
}

#[cfg(test)]
mod tests {
    //! Expected values printed by the original: `lanes/t6/run4_probe.ts`, rows `ledger`.
    use super::*;

    #[test]
    fn builds_the_attempt_and_anchor_ids() {
        assert_eq!(
            create_streaming_tool_attempt_id("msg_1"),
            "msg_1:end-of-stream"
        );
        assert_eq!(create_streaming_tool_attempt_id(""), ":end-of-stream");
        assert_eq!(
            create_stream_recovery_anchor_id("msg_1", "call_a"),
            "msg_1:call_a:tool-result"
        );
        assert_eq!(
            create_stream_recovery_anchor_id("m:x", "c:y"),
            "m:x:c:y:tool-result"
        );
    }
}
