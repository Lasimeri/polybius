//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-tool-usage.ts` (82 lines): the
//! usage fact of a finished tool call.

use serde_json::{Value, json};
use zc_contracts::interfaces::session_store_port::{
    ToolApprovalStatus, ToolUsageRecord, UsageStatus,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tools::performance::ToolExecutionTelemetryDetail;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::tool::types::ToolExecutionResult;

/// `recordToolUsageFromResult(runtime, result, traceContext)`. The store write runs with the
/// runtime lock released.
pub fn record_tool_usage_from_result(
    runtime: &AgentRuntime,
    result: &ToolExecutionResult,
    trace_context: &TraceContext,
) {
    let (session_store, registry, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.registry.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    // `usageStoreFor(runtime)`: the session store when it implements the whole usage port.
    let Some(session_store) = session_store else {
        return;
    };
    let Some(usage_store) = session_store.as_usage_store() else {
        return;
    };
    let metadata = registry
        .get(&result.tool_name)
        .map(|tool| tool.metadata.clone());
    let output_bytes = output_size_bytes(result);
    let error_type = result.error.as_ref().map(|error| error.type_.clone());
    let started_at = result.started_at;
    let completed_at = result.completed_at;
    let exit_code = match result
        .performance
        .as_ref()
        .and_then(|performance| performance.detail.as_ref())
    {
        Some(ToolExecutionTelemetryDetail::Command { command }) => command.exit_code,
        _ => None,
    };
    let written = usage_store.upsert_tool_usage(&ToolUsageRecord {
        id: tool_usage_id(&session_id, &result.tool_call_id),
        session_id: session_id.clone(),
        turn_id: trace_context.turn_id.clone(),
        trace_id: Some(trace_context.trace_id.clone()),
        tool_call_id: result.tool_call_id.clone(),
        tool_name: result.tool_name.clone(),
        side_effect_scope: metadata.as_ref().and_then(|metadata| {
            serde_json::to_value(metadata.side_effect_scope)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
        }),
        read_only: metadata.as_ref().map(|metadata| metadata.read_only),
        destructive: metadata.as_ref().map(|metadata| metadata.destructive),
        approval_status: Some(ToolApprovalStatus::None),
        status: if result.success {
            UsageStatus::Completed
        } else {
            UsageStatus::Error
        },
        started_at,
        first_output_at: Some(completed_at),
        completed_at: Some(completed_at),
        duration_ms: Some(result.duration_ms),
        time_to_first_output_ms: Some(completed_at - started_at),
        exit_code,
        output_bytes,
        stdout_bytes: None,
        stderr_bytes: None,
        truncated: result
            .serialization
            .as_ref()
            .map(|serialization| serialization.truncated),
        retry_count: Some(0),
        retryable: Some(false),
        cancelled_by_user: Some(
            error_type
                .as_deref()
                .is_some_and(|error_type| error_type.contains("cancel")),
        ),
        error_type,
        error_code: None,
        error_message: result.error.as_ref().map(|error| error.message.clone()),
    });
    if let Err(error) = written
        && let Some(logger) = &logger
    {
        // The result path's SQLite usage write has no side guard: a disk or lock failure would
        // block the following tool result persistence and the model continuation; an
        // observation failure must never change the agent's business semantics.
        logger.warn(
            "Usage tool fact write failed",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "errorMessage": error.to_string(),
                    "event": "usage.tool.write.failed",
                    "module": "core.runtime",
                    "status": "failed",
                    "toolCallId": result.tool_call_id,
                    "traceId": trace_context.trace_id,
                    "turnId": trace_context.turn_id,
                }),
            )),
        );
    }
}

/// `toolUsageId(sessionId, toolCallId)`.
pub fn tool_usage_id(session_id: &SessionId, tool_call_id: &str) -> String {
    format!("usage_tool_{session_id}_{tool_call_id}")
}

/// `outputSizeBytes(result)`: the serialized bytes, else the UTF-8 bytes of a string output.
pub fn output_size_bytes(result: &ToolExecutionResult) -> Option<i64> {
    if let Some(serialization) = &result.serialization {
        return Some(serialization.returned_bytes as i64);
    }
    match &result.output {
        Value::String(output) => Some(output.len() as i64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values pinned by `lanes/t10/tool_usage_probe.ts` (UTF-8 byte count of a string output;
    /// no count for a non-string output).
    #[test]
    fn output_size_bytes_matches_the_original() {
        let result = |output: Value| ToolExecutionResult {
            tool_call_id: "c1".to_string(),
            tool_name: "t".to_string(),
            success: true,
            output,
            turn_control: None,
            follow_up_user_input: None,
            display: None,
            model_content: None,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
            error: None,
            duration_ms: 0,
            started_at: 0,
            completed_at: 0,
        };
        assert_eq!(output_size_bytes(&result(json!("abc"))), Some(3));
        assert_eq!(
            output_size_bytes(&result(json!("\u{00e9}\u{4e2d}\u{1f600}"))),
            Some(9)
        );
        assert_eq!(output_size_bytes(&result(json!({"a": 1}))), None);
    }
}
