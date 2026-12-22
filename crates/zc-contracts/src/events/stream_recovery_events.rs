//! Port of `apps/zcode-cli/packages/contracts/src/events/stream-recovery.events.ts`: the
//! streaming tool ledger and the stream recovery event payloads and projections.
//!
//! `Date` fields are epoch milliseconds that serialize as ISO strings
//! (`super::session_events::iso_date`), see lanes/o4/API.md section 3.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::session_events::{iso_date, iso_date_opt};
use crate::interfaces::shared::{MessageId, PartId, ToolCallId};
use crate::model::index::ModelToolSideEffectScope;

/// When a streamed tool call runs (`StreamingToolExecutionTiming`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamingToolExecutionTiming {
    /// After the stream ended.
    #[serde(rename = "end_of_stream")]
    EndOfStream,
    /// While the stream is still running.
    #[serde(rename = "during_stream")]
    DuringStream,
}

/// The state of one tool call in the streaming ledger (`StreamingToolLedgerStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamingToolLedgerStatus {
    /// The input is still streaming.
    #[serde(rename = "tool_input_streaming")]
    ToolInputStreaming,
    /// The call is complete in the stream.
    #[serde(rename = "tool_call_closed")]
    ToolCallClosed,
    /// The call waits to run.
    #[serde(rename = "tool_queued")]
    ToolQueued,
    /// The call runs.
    #[serde(rename = "tool_started")]
    ToolStarted,
    /// The result is committed.
    #[serde(rename = "tool_result_committed")]
    ToolResultCommitted,
    /// The call was cancelled.
    #[serde(rename = "tool_cancelled")]
    ToolCancelled,
    /// The call was abandoned.
    #[serde(rename = "tool_abandoned")]
    ToolAbandoned,
    /// Recovery is blocked by this call.
    #[serde(rename = "recovery_blocked")]
    RecoveryBlocked,
}

/// What a recovery anchor points at (`StreamRecoveryAnchorKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamRecoveryAnchorKind {
    /// A committed assistant message.
    #[serde(rename = "assistant_message")]
    AssistantMessage,
    /// A committed tool result.
    #[serde(rename = "tool_result")]
    ToolResult,
    /// A committed tool error.
    #[serde(rename = "tool_error")]
    ToolError,
    /// A committed tool cancellation.
    #[serde(rename = "tool_cancelled")]
    ToolCancelled,
}

/// The marker stream recovery writes on the transcript when it discards half an assistant
/// output. It is only a dropped tail, not a failure of the turn: compaction and fork boundaries
/// isolate the half output by the error field, and cold recovery and the terminal-state check of
/// child sessions must skip it as non-terminal, consistent with the live projection.
pub const STREAM_RECOVERY_DISCARDED_ERROR_NAME: &str = "StreamRecoveryDiscarded";
/// The finish reason written with [`STREAM_RECOVERY_DISCARDED_ERROR_NAME`].
pub const STREAM_RECOVERY_DISCARDED_FINISH: &str = "stream_recovery_discarded";

/// Why a stream failed (`StreamRecoveryFailureKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamRecoveryFailureKind {
    /// The provider timed out.
    #[serde(rename = "provider_timeout")]
    ProviderTimeout,
    /// A network error.
    #[serde(rename = "provider_network_error")]
    ProviderNetworkError,
    /// The provider stream reported an error.
    #[serde(rename = "provider_stream_error")]
    ProviderStreamError,
    /// The provider turn failed.
    #[serde(rename = "provider_turn_failed")]
    ProviderTurnFailed,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// One ledger update (`StreamingToolLedgerPayload`). The four tool properties come first: the
/// only construction site (`emitStreamingToolLedgerUpdate`) spreads them before the other keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamingToolLedgerPayload {
    /// Whether the call is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether the call is destructive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether the call may run concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_safe: Option<bool>,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
    /// The recovery attempt.
    pub attempt_id: String,
    /// The assistant message the call belongs to.
    pub assistant_message_id: MessageId,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// The ledger state.
    pub status: StreamingToolLedgerStatus,
    /// When the call runs.
    pub execution_timing: StreamingToolExecutionTiming,
    /// The parsed input, once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Map<String, Value>>,
    /// When the call started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub started_at: Option<i64>,
    /// When the result was committed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub committed_at: Option<i64>,
    /// The committed result part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_part_id: Option<PartId>,
    /// The anchor created for this call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_anchor_id: Option<String>,
    /// Why recovery is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
}

/// A recovery anchor was created (`StreamRecoveryAnchorPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryAnchorPayload {
    /// The anchor.
    pub anchor_id: String,
    /// The recovery attempt.
    pub attempt_id: String,
    /// What the anchor points at.
    pub kind: StreamRecoveryAnchorKind,
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The committed result part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_part_id: Option<PartId>,
    /// Tool calls committed up to this anchor.
    pub committed_tool_call_ids: Vec<ToolCallId>,
    /// When the anchor was committed.
    #[serde(with = "iso_date")]
    pub committed_at: i64,
}

/// Stream recovery started (`StreamRecoveryStartedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryStartedPayload {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The assistant message being recovered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// The request that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_request_id: Option<String>,
    /// Why it failed.
    pub failure_kind: StreamRecoveryFailureKind,
    /// The failure message.
    pub message: String,
    /// The retry number (1-based).
    pub retry_number: i64,
    /// The retry limit.
    pub max_retries: i64,
}

/// Why an anchor was selected (`StreamRecoveryAnchorSelectedPayload.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamRecoveryAnchorSelectedReason {
    /// The latest committed tool result.
    #[serde(rename = "latest_committed_tool_result")]
    LatestCommittedToolResult,
    /// The latest committed message.
    #[serde(rename = "latest_committed_message")]
    LatestCommittedMessage,
    /// No tool was committed.
    #[serde(rename = "no_tool_committed")]
    NoToolCommitted,
}

/// The anchor recovery resumes from (`StreamRecoveryAnchorSelectedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryAnchorSelectedPayload {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The selected anchor.
    pub anchor_id: String,
    /// Why it was selected.
    pub reason: StreamRecoveryAnchorSelectedReason,
    /// Tool calls committed up to the anchor.
    pub committed_tool_call_ids: Vec<ToolCallId>,
}

/// The discarded tail of a failed stream (`StreamRecoveryTailDiscardedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryTailDiscardedPayload {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The anchor.
    pub anchor_id: String,
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// Discarded text bytes.
    pub discarded_text_bytes: i64,
    /// Discarded reasoning bytes.
    pub discarded_reasoning_bytes: i64,
    /// Discarded tool calls.
    pub discarded_tool_call_ids: Vec<ToolCallId>,
}

/// The stream mode of a recovery retry: only `"sse"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamRecoveryStreamMode {
    /// Server-sent events.
    #[serde(rename = "sse")]
    Sse,
}

/// A recovery retry started (`StreamRecoveryRetryStartedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryRetryStartedPayload {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The anchor.
    pub anchor_id: String,
    /// The request that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_request_id: Option<String>,
    /// The retry number.
    pub retry_number: i64,
    /// The retry limit.
    pub max_retries: i64,
    /// Always `sse`.
    pub stream_mode: StreamRecoveryStreamMode,
}

/// Why recovery is blocked (`StreamRecoveryBlockedPayload.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamRecoveryBlockedReason {
    /// A tool with side effects is running.
    #[serde(rename = "running_side_effect")]
    RunningSideEffect,
    /// A tool's side effects are unknown.
    #[serde(rename = "unknown_side_effect")]
    UnknownSideEffect,
    /// The failure cannot be retried.
    #[serde(rename = "non_retryable_failure")]
    NonRetryableFailure,
}

/// Recovery is blocked (`StreamRecoveryBlockedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryBlockedPayload {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The blocking tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The blocking tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Why recovery is blocked.
    pub reason: StreamRecoveryBlockedReason,
    /// The message.
    pub message: String,
}

/// The projected state of one ledger entry (`StreamingToolLedgerProjectionInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamingToolLedgerProjectionInfo {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The assistant message.
    pub assistant_message_id: MessageId,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// The ledger state.
    pub status: StreamingToolLedgerStatus,
    /// When the call runs.
    pub execution_timing: StreamingToolExecutionTiming,
    /// The parsed input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Map<String, Value>>,
    /// Whether the call is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether the call is destructive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether the call may run concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_safe: Option<bool>,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
    /// When the call started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub started_at: Option<i64>,
    /// When the result was committed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub committed_at: Option<i64>,
    /// The committed result part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_part_id: Option<PartId>,
    /// The anchor created for this call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_anchor_id: Option<String>,
    /// Why recovery is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    /// When the entry last changed.
    #[serde(with = "iso_date")]
    pub updated_at: i64,
}

/// The projected state of the latest recovery anchor (`StreamRecoveryAnchorProjectionInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRecoveryAnchorProjectionInfo {
    /// The anchor.
    pub anchor_id: String,
    /// The recovery attempt.
    pub attempt_id: String,
    /// What the anchor points at.
    pub kind: StreamRecoveryAnchorKind,
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The committed result part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_part_id: Option<PartId>,
    /// Tool calls committed up to the anchor.
    pub committed_tool_call_ids: Vec<ToolCallId>,
    /// When the anchor was committed.
    #[serde(with = "iso_date")]
    pub committed_at: i64,
    /// When the projection last changed.
    #[serde(with = "iso_date")]
    pub updated_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The payload the original wrote (lanes/t23/stream_compare.out, scenario write-refused,
    /// line 19), with short ids; another key order is read back too.
    #[test]
    fn a_ledger_update_has_the_originals_key_order() {
        let recorded = r#"{"readOnly":false,"destructive":false,"concurrentSafe":false,"sideEffectScope":"workspace","attemptId":"msg_1:end-of-stream","assistantMessageId":"msg_1","toolCallId":"call_1","toolName":"Write","status":"tool_started","executionTiming":"end_of_stream","input":{"file_path":"new.txt","content":"x"},"startedAt":"2026-01-02T03:04:05.006Z"}"#;
        let payload: StreamingToolLedgerPayload = serde_json::from_str(recorded).unwrap();
        assert_eq!(serde_json::to_string(&payload).unwrap(), recorded);
        let older = r#"{"attemptId":"msg_1:end-of-stream","assistantMessageId":"msg_1","toolCallId":"call_1","toolName":"Write","status":"tool_started","executionTiming":"end_of_stream","input":{"file_path":"new.txt","content":"x"},"readOnly":false,"destructive":false,"concurrentSafe":false,"sideEffectScope":"workspace","startedAt":"2026-01-02T03:04:05.006Z"}"#;
        assert_eq!(
            serde_json::from_str::<StreamingToolLedgerPayload>(older).unwrap(),
            payload
        );
    }

    #[test]
    fn anchor_payload_round_trips_with_iso_dates() {
        let value = json!({
            "anchorId": "anchor_1",
            "attemptId": "attempt_1",
            "kind": "tool_result",
            "toolCallId": "tool_1",
            "committedToolCallIds": ["tool_1"],
            "committedAt": "2026-01-02T03:04:05.006Z"
        });
        let payload: StreamRecoveryAnchorPayload = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(payload.committed_at, 1_767_323_045_006);
        assert_eq!(serde_json::to_value(&payload).unwrap(), value);
    }
}
