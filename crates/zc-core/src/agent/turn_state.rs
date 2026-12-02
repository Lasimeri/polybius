//! Port of `apps/zcode-cli/packages/core/src/agent/turn-state.ts` (266 lines): the types of the
//! turn state machine, its factory and its phase predicates.
//!
//! Mapping: `Date` fields are milliseconds since the epoch (`new Date()` is the system clock's
//! wall time); `ToolCall extends ModelToolCall` holds the contracts' call as a flattened `base`
//! that it dereferences to; the inline literal unions got names of their own
//! (`TurnAttachmentType`, `TurnAttachmentSourceKind`); the `TurnPhase` constant object and its
//! type are one enum.

use std::ops::{Deref, DerefMut};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_contracts::interfaces::session_port::PendingTurnInput;
use zc_contracts::interfaces::shared::{SessionId, ToolCallId, TraceId, TurnId};
use zc_contracts::model::index::{ModelMessageContent, ModelMessageRole, ModelToolCall};
use zc_contracts::tools::deferred_tool_call::ModelCallWrapper;
use zc_rt::Clock;

/// `ToolCall`: a model tool call with the wrapper it arrived in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// The fields of `ModelToolCall`.
    #[serde(flatten)]
    pub base: ModelToolCall,
    /// The wrapper the call arrived in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_call_wrapper: Option<ModelCallWrapper>,
}

impl Deref for ToolCall {
    type Target = ModelToolCall;

    fn deref(&self) -> &ModelToolCall {
        &self.base
    }
}

impl DerefMut for ToolCall {
    fn deref_mut(&mut self) -> &mut ModelToolCall {
        &mut self.base
    }
}

/// `TurnPhase`: the phases of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnPhase {
    /// `"idle"`
    #[serde(rename = "idle")]
    Idle,
    /// `"processing_input"`
    #[serde(rename = "processing_input")]
    ProcessingInput,
    /// `"awaiting_model_response"`
    #[serde(rename = "awaiting_model_response")]
    AwaitingModelResponse,
    /// `"streaming"`
    #[serde(rename = "streaming")]
    Streaming,
    /// `"scheduling_tools"`
    #[serde(rename = "scheduling_tools")]
    SchedulingTools,
    /// `"executing_tools"`
    #[serde(rename = "executing_tools")]
    ExecutingTools,
    /// `"aggregating_results"`
    #[serde(rename = "aggregating_results")]
    AggregatingResults,
    /// `"awaiting_permission"`
    #[serde(rename = "awaiting_permission")]
    AwaitingPermission,
    /// `"completing"`
    #[serde(rename = "completing")]
    Completing,
    /// `"error"`
    #[serde(rename = "error")]
    Error,
}

impl TurnPhase {
    /// The string value of the phase.
    pub fn as_str(self) -> &'static str {
        match self {
            TurnPhase::Idle => "idle",
            TurnPhase::ProcessingInput => "processing_input",
            TurnPhase::AwaitingModelResponse => "awaiting_model_response",
            TurnPhase::Streaming => "streaming",
            TurnPhase::SchedulingTools => "scheduling_tools",
            TurnPhase::ExecutingTools => "executing_tools",
            TurnPhase::AggregatingResults => "aggregating_results",
            TurnPhase::AwaitingPermission => "awaiting_permission",
            TurnPhase::Completing => "completing",
            TurnPhase::Error => "error",
        }
    }
}

/// `TurnState`: the state of one turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnState {
    /// The turn.
    pub id: TurnId,
    /// The session.
    pub session_id: SessionId,
    /// The turn number.
    pub turn_number: i64,
    /// The phase.
    pub phase: TurnPhase,
    /// The trace.
    pub trace_id: TraceId,
    /// The input text.
    pub input: String,
    /// The attachments of the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<TurnAttachment>>,
    /// The model request in flight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_request: Option<ModelRequestState>,
    /// The streamed text so far.
    pub streaming_content: String,
    /// The final response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_response: Option<String>,
    /// The tool calls.
    pub tool_calls: Vec<ToolCallState>,
    /// The tool results.
    pub tool_results: Vec<ToolResultState>,
    /// The scheduled tools.
    pub scheduled_tools: ToolScheduleState,
    /// The queued inputs.
    pub pending_inputs: Vec<PendingTurnInput>,
    /// Whether the turn accepts queued inputs.
    pub accepts_pending_input: bool,
    /// The pending permission requests.
    pub pending_permissions: Vec<PermissionRequestState>,
    /// The resolved permission requests.
    pub resolved_permissions: Vec<PermissionResultState>,
    /// The result type.
    pub result_type: TurnResultType,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<TurnErrorState>,
    /// When the turn started (epoch ms).
    pub started_at: i64,
    /// When the turn completed (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
}

/// `ModelRequestState`: the model request of a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestState {
    /// The model.
    pub model: String,
    /// The messages.
    pub messages: Vec<ModelMessage>,
    /// The temperature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// The output token limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<i64>,
    /// The stop reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// The token usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsageState>,
}

/// `ModelMessage`: a message of the turn state (tool calls are [`ToolCall`]s).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMessage {
    /// The role.
    pub role: ModelMessageRole,
    /// The content.
    pub content: ModelMessageContent,
    /// The tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// The tool call a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// `TokenUsageState`: the token usage of a model request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageState {
    /// Input tokens.
    pub input_tokens: i64,
    /// Output tokens.
    pub output_tokens: i64,
    /// Total tokens.
    pub total_tokens: i64,
}

/// `ToolCallState`: the state of one tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallState {
    /// The call.
    pub id: ToolCallId,
    /// The tool.
    pub name: String,
    /// The input.
    pub input: Value,
    /// The status.
    pub status: ToolCallStateStatus,
    /// When the call was scheduled (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<i64>,
    /// When the call started (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// When the call completed (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ToolResultState>,
}

/// `ToolCallStateStatus`: the status of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallStateStatus {
    /// `"scheduled"`
    #[serde(rename = "scheduled")]
    Scheduled,
    /// `"waiting_permission"`
    #[serde(rename = "waiting_permission")]
    WaitingPermission,
    /// `"permission_denied"`
    #[serde(rename = "permission_denied")]
    PermissionDenied,
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// `ToolResultState`: the result of one tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultState {
    /// Whether the call succeeded.
    pub success: bool,
    /// The content.
    pub content: ModelMessageContent,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<TurnErrorState>,
}

/// `ToolScheduleState`: the schedule of the turn's tool calls.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolScheduleState {
    /// The items.
    pub items: Vec<ToolScheduleItem>,
    /// The groups that run in parallel.
    pub parallel_groups: Vec<Vec<ToolCallId>>,
    /// The execution order.
    pub execution_order: Vec<ToolCallId>,
}

/// `ToolScheduleItem`: one scheduled tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolScheduleItem {
    /// The call.
    pub tool_call_id: ToolCallId,
    /// The calls it depends on.
    pub dependencies: Vec<ToolCallId>,
    /// Whether it may run in parallel.
    pub can_run_parallel: bool,
}

/// `PermissionRequestState`: a pending permission request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestState {
    /// The call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// The risk level.
    pub risk_level: String,
    /// When it was requested (epoch ms).
    pub requested_at: i64,
}

/// `PermissionResultState`: a resolved permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionResultState {
    /// The call.
    pub tool_call_id: ToolCallId,
    /// The decision.
    pub decision: PermissionDecision,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The modified input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<Value>,
    /// When it was resolved (epoch ms).
    pub resolved_at: i64,
}

/// `PermissionDecision`: the decision on a permission request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionDecision {
    /// `"allow"`
    #[serde(rename = "allow")]
    Allow,
    /// `"deny"`
    #[serde(rename = "deny")]
    Deny,
    /// `"escalate"`
    #[serde(rename = "escalate")]
    Escalate,
    /// `"modify"`
    #[serde(rename = "modify")]
    Modify,
}

/// `TurnResultType`: how a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnResultType {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"cancelled"`: an interruption by the user (TurnCancelled) is a normal end and is reported
    /// through TurnComplete, not TurnError.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"error_max_turns"`
    #[serde(rename = "error_max_turns")]
    ErrorMaxTurns,
    /// `"error_max_budget"`
    #[serde(rename = "error_max_budget")]
    ErrorMaxBudget,
    /// `"error_during_execution"`
    #[serde(rename = "error_during_execution")]
    ErrorDuringExecution,
    /// `"error_max_tool_calls"`
    #[serde(rename = "error_max_tool_calls")]
    ErrorMaxToolCalls,
}

/// `TurnErrorState`: the error of a turn or a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnErrorState {
    /// The error type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The message.
    pub message: String,
    /// Whether the turn can recover.
    pub recoverable: bool,
}

/// `TurnAttachment.type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnAttachmentType {
    /// `"file"`
    #[serde(rename = "file")]
    File,
    /// `"image"`
    #[serde(rename = "image")]
    Image,
    /// `"video"`
    #[serde(rename = "video")]
    Video,
    /// `"pdf"`
    #[serde(rename = "pdf")]
    Pdf,
    /// `"url"`
    #[serde(rename = "url")]
    Url,
}

/// `TurnAttachment.sourceKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnAttachmentSourceKind {
    /// `"clipboard-text"`
    #[serde(rename = "clipboard-text")]
    ClipboardText,
    /// `"topic-history"`
    #[serde(rename = "topic-history")]
    TopicHistory,
}

/// `TurnAttachment`: an attachment of a turn's input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnAttachment {
    /// The kind of attachment.
    #[serde(rename = "type")]
    pub type_: TurnAttachmentType,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// `clipboard-text` is a temporary attachment the UI writes for a long paste; the model
    /// request keeps only a reference to its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<TurnAttachmentSourceKind>,
    /// The number of messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_count: Option<i64>,
    // Display metadata (passed through faithfully at the protocol boundary, shown by the
    // TurnStarted event and the v4 projection; when absent it is inferred from the basename and
    // the extension). It takes no part in parsing the content.
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
}

/// `createTurnState(id, sessionId, turnNumber, traceId, input, attachments?)`: a turn in the idle
/// phase, started now.
pub fn create_turn_state(
    id: TurnId,
    session_id: SessionId,
    turn_number: i64,
    trace_id: TraceId,
    input: String,
    attachments: Option<Vec<TurnAttachment>>,
) -> TurnState {
    TurnState {
        id,
        session_id,
        turn_number,
        phase: TurnPhase::Idle,
        trace_id,
        input,
        attachments,
        model_request: None,
        streaming_content: String::new(),
        final_response: None,
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        scheduled_tools: ToolScheduleState {
            items: Vec::new(),
            parallel_groups: Vec::new(),
            execution_order: Vec::new(),
        },
        pending_inputs: Vec::new(),
        accepts_pending_input: true,
        pending_permissions: Vec::new(),
        resolved_permissions: Vec::new(),
        result_type: TurnResultType::Success,
        error: None,
        started_at: zc_rt::SystemClock::new().wall_ms(),
        completed_at: None,
    }
}

/// `isTerminalPhase(phase)`: completing or error.
pub fn is_terminal_phase(phase: TurnPhase) -> bool {
    phase == TurnPhase::Completing || phase == TurnPhase::Error
}

/// `isWaitingPhase(phase)`: awaiting the model, awaiting a permission or executing tools.
pub fn is_waiting_phase(phase: TurnPhase) -> bool {
    phase == TurnPhase::AwaitingModelResponse
        || phase == TurnPhase::AwaitingPermission
        || phase == TurnPhase::ExecutingTools
}

/// `canTransitionTo(current, next)`: whether the table of valid transitions allows the step.
pub fn can_transition_to(current: TurnPhase, next: TurnPhase) -> bool {
    let valid_transitions: &[TurnPhase] = match current {
        TurnPhase::Idle => &[TurnPhase::ProcessingInput],
        TurnPhase::ProcessingInput => &[TurnPhase::AwaitingModelResponse, TurnPhase::Completing],
        TurnPhase::AwaitingModelResponse => &[
            TurnPhase::Streaming,
            TurnPhase::Completing,
            TurnPhase::Error,
        ],
        TurnPhase::Streaming => &[
            TurnPhase::SchedulingTools,
            TurnPhase::AggregatingResults,
            TurnPhase::Completing,
            TurnPhase::Error,
        ],
        TurnPhase::SchedulingTools => &[
            TurnPhase::ExecutingTools,
            TurnPhase::AwaitingPermission,
            TurnPhase::Error,
        ],
        TurnPhase::ExecutingTools => &[
            TurnPhase::AggregatingResults,
            TurnPhase::AwaitingPermission,
            TurnPhase::Error,
        ],
        TurnPhase::AggregatingResults => &[
            TurnPhase::AwaitingModelResponse,
            TurnPhase::SchedulingTools,
            TurnPhase::Completing,
            TurnPhase::Error,
        ],
        TurnPhase::AwaitingPermission => &[TurnPhase::ExecutingTools, TurnPhase::Error],
        TurnPhase::Completing => &[TurnPhase::Idle],
        TurnPhase::Error => &[TurnPhase::Idle],
    };
    valid_transitions.contains(&next)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHASES: [TurnPhase; 10] = [
        TurnPhase::Idle,
        TurnPhase::ProcessingInput,
        TurnPhase::AwaitingModelResponse,
        TurnPhase::Streaming,
        TurnPhase::SchedulingTools,
        TurnPhase::ExecutingTools,
        TurnPhase::AggregatingResults,
        TurnPhase::AwaitingPermission,
        TurnPhase::Completing,
        TurnPhase::Error,
    ];

    // Pinned by lanes/t5/substrate_probe.ts ("phases", "transitions", "terminal", "waiting").
    #[test]
    fn the_phase_table_is_the_original() {
        let names: Vec<&str> = PHASES.iter().map(|phase| phase.as_str()).collect();
        assert_eq!(
            serde_json::to_string(&names).unwrap(),
            r#"["idle","processing_input","awaiting_model_response","streaming","scheduling_tools","executing_tools","aggregating_results","awaiting_permission","completing","error"]"#
        );
        assert_eq!(
            serde_json::to_value(PHASES).unwrap(),
            serde_json::json!(names)
        );
        let transitions: Vec<String> = PHASES
            .iter()
            .map(|current| {
                PHASES
                    .iter()
                    .map(|next| {
                        if can_transition_to(*current, *next) {
                            '1'
                        } else {
                            '0'
                        }
                    })
                    .collect()
            })
            .collect();
        assert_eq!(
            transitions,
            [
                "0100000000",
                "0010000010",
                "0001000011",
                "0000101011",
                "0000010101",
                "0000001101",
                "0010100011",
                "0000010001",
                "1000000000",
                "1000000000"
            ]
        );
        let terminal: Vec<bool> = PHASES.iter().map(|p| is_terminal_phase(*p)).collect();
        assert_eq!(
            terminal,
            [
                false, false, false, false, false, false, false, false, true, true
            ]
        );
        let waiting: Vec<bool> = PHASES.iter().map(|p| is_waiting_phase(*p)).collect();
        assert_eq!(
            waiting,
            [
                false, false, true, false, false, true, false, true, false, false
            ]
        );
    }

    // Pinned by lanes/t5/substrate_probe.ts ("createTurnState"; `startedAt` is a Date there).
    #[test]
    fn a_new_turn_state_is_idle_and_empty() {
        let attachment: TurnAttachment =
            serde_json::from_value(serde_json::json!({"type": "file", "path": "a.txt"})).unwrap();
        let state = create_turn_state(
            "turn_a".to_string(),
            "sess_a".to_string(),
            3,
            "trace_a".to_string(),
            "hi".to_string(),
            Some(vec![attachment]),
        );
        assert!(state.started_at > 0);
        let mut value = serde_json::to_value(&state).unwrap();
        value["startedAt"] = Value::String("object".to_string());
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            r#"{"id":"turn_a","sessionId":"sess_a","turnNumber":3,"phase":"idle","traceId":"trace_a","input":"hi","attachments":[{"type":"file","path":"a.txt"}],"streamingContent":"","toolCalls":[],"toolResults":[],"scheduledTools":{"items":[],"parallelGroups":[],"executionOrder":[]},"pendingInputs":[],"acceptsPendingInput":true,"pendingPermissions":[],"resolvedPermissions":[],"resultType":"success","startedAt":"object"}"#
        );
    }
}
