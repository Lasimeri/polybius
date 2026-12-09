//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/usage-observability.ts` (428 lines):
//! the usage facts the runtime writes into the usage store (model requests, turns, tool calls).
//!
//! Ported: `recordToolUsageFromEvent` (the callee of `appendEvent`, methods/events.rs) with the
//! helpers it uses (`usageStoreFor`, `toolUsageId`, `stringValue`, `numberValue`); twelfth run:
//! `recordTurnUsageFact` with `modelNetworkEvents`, `firstModelTokenAt`, `errorInfoFor`. Not
//! written yet: `recordModelUsageFact` and `modelUsageId`.
//!
//! `usageStoreFor` duck-types the session store (`recordModelUsage && upsertTurnUsage &&
//! upsertToolUsage && pruneUsage`). In the contracts crate `SessionStorePort` and
//! `UsageStorePort` are separate traits; the duck test is `SessionStorePort::as_usage_store`
//! (R-T5-17, answered): a store that answers `None` is not a usage store and nothing is
//! written, exactly as the original with a store lacking the four methods.
//!
//! Mapping: `this` is `runtime: &AgentRuntime`; the fields are read under one lock, released
//! before the store call. The original's `try { await store.upsertToolUsage(..) } catch` logs
//! and swallows: the function returns nothing. `payload.startedAt instanceof Date` reads the
//! ISO string the Rust tool executor writes there (tool/executor/events.rs) as that date.

use std::collections::HashSet;
use std::sync::Arc;

use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::events::session_events::{
    SessionEvent, SessionEventType, create_model_usage_summary_from_events,
};
use zc_contracts::interfaces::session_store_port::{
    ModelUsageRecord, SessionStorePort, SessionTaskType, ToolApprovalStatus, ToolUsageRecord,
    TurnUsageRecord, UsageStatus,
};
use zc_contracts::model::index::ModelUsage;
use zc_contracts::model::model::Model;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::{MessageId, TurnId};
use zc_json::value::{Value, json};
use zc_rt::{Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::model_errors::is_model_context_exceeded_error;
use crate::runtime::helpers::turn_errors::error_record;
use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

/// `recordToolUsageFromEvent(runtime, event, traceContext)`.
pub fn record_tool_usage_from_event(
    runtime: &AgentRuntime,
    event: &SessionEvent,
    trace_context: &TraceContext,
) {
    let Some(usage_store) = usage_store_for(runtime) else {
        return;
    };

    let payload = &event.payload;
    let Some(tool_call_id) = string_value(payload.get("toolCallId")) else {
        return;
    };

    let tool_name = string_value(payload.get("toolName")).unwrap_or_else(|| "unknown".to_string());
    let (session_id, registry, logger) = {
        let internal = runtime.lock();
        (
            internal.session_id.clone(),
            internal.registry.clone(),
            internal.logger.clone(),
        )
    };
    let metadata = registry.get_metadata(&tool_name);
    let started_at = event.timestamp;
    let base = ToolUsageRecord {
        id: tool_usage_id(&session_id, &tool_call_id),
        session_id: session_id.clone(),
        turn_id: event
            .turn_id
            .clone()
            .or_else(|| trace_context.turn_id.clone()),
        trace_id: Some(event.trace_id.clone()),
        tool_call_id: tool_call_id.clone(),
        tool_name,
        side_effect_scope: metadata.as_ref().and_then(|metadata| {
            serde_json::to_value(metadata.side_effect_scope)
                .ok()
                .and_then(|scope| scope.as_str().map(str::to_string))
        }),
        read_only: metadata.as_ref().map(|metadata| metadata.read_only),
        destructive: metadata.as_ref().map(|metadata| metadata.destructive),
        approval_status: None,
        status: UsageStatus::Running,
        started_at,
        first_output_at: None,
        completed_at: None,
        duration_ms: None,
        time_to_first_output_ms: None,
        exit_code: None,
        output_bytes: None,
        stdout_bytes: None,
        stderr_bytes: None,
        truncated: None,
        retry_count: None,
        retryable: None,
        cancelled_by_user: None,
        error_type: None,
        error_code: None,
        error_message: None,
    };

    let record = match event.type_ {
        SessionEventType::ToolCallScheduled => Some(ToolUsageRecord {
            status: UsageStatus::Running,
            approval_status: Some(ToolApprovalStatus::None),
            ..base
        }),
        SessionEventType::PermissionRequested => Some(ToolUsageRecord {
            status: UsageStatus::Running,
            approval_status: Some(ToolApprovalStatus::Requested),
            ..base
        }),
        SessionEventType::PermissionResolved => {
            let decision = string_value(payload.get("decision"));
            Some(ToolUsageRecord {
                status: UsageStatus::Running,
                approval_status: Some(if decision.as_deref() == Some("deny") {
                    ToolApprovalStatus::Denied
                } else {
                    ToolApprovalStatus::Allowed
                }),
                ..base
            })
        }
        SessionEventType::PermissionDenied => Some(ToolUsageRecord {
            status: UsageStatus::Error,
            approval_status: Some(ToolApprovalStatus::Denied),
            ..base
        }),
        SessionEventType::ToolCallStarted => {
            let payload_started_at = payload
                .get("startedAt")
                .and_then(Value::as_str)
                .and_then(zc_json::date::parse_iso)
                .unwrap_or(started_at);
            Some(ToolUsageRecord {
                started_at: payload_started_at,
                status: UsageStatus::Running,
                ..base
            })
        }
        SessionEventType::ToolCallProgress => {
            let output_bytes = number_value(payload.get("outputBytes"));
            let stdout_bytes = number_value(payload.get("stdoutBytes"));
            let stderr_bytes = number_value(payload.get("stderrBytes"));
            Some(ToolUsageRecord {
                status: UsageStatus::Running,
                first_output_at: (output_bytes > 0 || stdout_bytes > 0 || stderr_bytes > 0)
                    .then_some(event.timestamp),
                output_bytes: Some(output_bytes),
                stdout_bytes: Some(stdout_bytes),
                stderr_bytes: Some(stderr_bytes),
                ..base
            })
        }
        SessionEventType::ToolCallResult => {
            let result = payload.get("result").filter(|value| value.is_object());
            let performance = result.and_then(|result| result.get("perf"));
            let detail = performance.and_then(|performance| performance.get("detail"));
            let command = detail
                .filter(|detail| detail.get("kind").and_then(Value::as_str) == Some("command"))
                .and_then(|detail| detail.get("command"));
            let returned_bytes = result
                .and_then(|result| result.get("returnedBytes"))
                .filter(|value| !value.is_null())
                .or_else(|| result.and_then(|result| result.get("originalBytes")));
            Some(ToolUsageRecord {
                status: UsageStatus::Completed,
                completed_at: Some(event.timestamp),
                duration_ms: Some(number_value(payload.get("duration"))),
                exit_code: Some(number_value(
                    command.and_then(|command| command.get("exitCode")),
                )),
                output_bytes: Some(number_value(returned_bytes)),
                truncated: Some(
                    result.and_then(|result| result.get("truncated")) == Some(&Value::Bool(true)),
                ),
                ..base
            })
        }
        SessionEventType::ToolCallError => {
            let error = payload.get("error");
            let error_type = string_value(error.and_then(|error| error.get("type")))
                .unwrap_or_else(|| CoreErrorType::ToolExecutionFailed.as_str().to_string());
            let cancelled = error_type.contains("cancel");
            Some(ToolUsageRecord {
                status: if cancelled {
                    UsageStatus::Cancelled
                } else {
                    UsageStatus::Error
                },
                completed_at: Some(event.timestamp),
                cancelled_by_user: Some(cancelled),
                error_code: string_value(error.and_then(|error| error.get("code"))),
                error_message: string_value(error.and_then(|error| error.get("message"))),
                error_type: Some(error_type),
                ..base
            })
        }
        _ => None,
    };

    let Some(record) = record else {
        return;
    };
    let Some(usage_store) = usage_store.as_usage_store() else {
        return;
    };
    if let Err(error) = usage_store.upsert_tool_usage(&record)
        && let Some(logger) = &logger
    {
        logger.warn(
            "Usage tool fact write failed",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "errorMessage": error.to_string(),
                    "event": "usage.tool.write.failed",
                    "module": "core.runtime",
                    "status": "failed",
                    "toolCallId": tool_call_id,
                }),
            )),
        );
    }
}

/// `RecordTurnUsageInput["status"]`: `"completed" | "error" | "cancelled"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TurnUsageFactStatus {
    /// `"completed"`
    #[default]
    Completed,
    /// `"error"`
    Error,
    /// `"cancelled"`
    Cancelled,
}

impl TurnUsageFactStatus {
    fn usage_status(self) -> UsageStatus {
        match self {
            TurnUsageFactStatus::Completed => UsageStatus::Completed,
            TurnUsageFactStatus::Error => UsageStatus::Error,
            TurnUsageFactStatus::Cancelled => UsageStatus::Cancelled,
        }
    }
}

/// `RecordTurnUsageInput`. No `Default`: `TraceContext` has none, so a literal names the two
/// optional fields `error` and `user_message_id` (`None` for the original's absent ones).
#[derive(Debug, Clone)]
pub struct RecordTurnUsageFactInput<'a> {
    /// `completedAt` (epoch ms).
    pub completed_at: i64,
    /// `error?`.
    pub error: Option<RuntimeError>,
    /// `events`.
    pub events: &'a [SessionEvent],
    /// `startedAt` (epoch ms).
    pub started_at: i64,
    /// `status`.
    pub status: TurnUsageFactStatus,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `turnId`.
    pub turn_id: TurnId,
    /// `userMessageId?`.
    pub user_message_id: Option<MessageId>,
}

/// `recordTurnUsageFact(runtime, input)`. The original's promise never rejects (the store write
/// is caught and logged); `Result` lets the turn files call it with `?` as they do, and it is
/// always `Ok`.
pub fn record_turn_usage_fact(
    runtime: &AgentRuntime,
    input: RecordTurnUsageFactInput<'_>,
) -> Result<(), RuntimeError> {
    let Some(usage_store) = usage_store_for(runtime) else {
        return Ok(());
    };
    let Some(usage_store) = usage_store.as_usage_store() else {
        return Ok(());
    };

    let usage = create_model_usage_summary_from_events(input.events);
    let model_requests: Vec<&SessionEvent> = input
        .events
        .iter()
        .filter(|event| event.type_ == SessionEventType::ModelRequest)
        .collect();
    let first_model_start_at = model_requests.first().map(|event| event.timestamp);
    let first_token_at = first_model_token_at(input.events, 0);
    let mut tool_scheduled_ids: HashSet<String> = HashSet::new();
    let mut tool_error_ids: HashSet<String> = HashSet::new();
    for event in input.events {
        if event.type_ == SessionEventType::ToolCallScheduled
            && let Some(tool_call_id) = string_value(event.payload.get("toolCallId"))
        {
            tool_scheduled_ids.insert(tool_call_id);
        }
        if event.type_ == SessionEventType::ToolCallError
            && let Some(tool_call_id) = string_value(event.payload.get("toolCallId"))
        {
            tool_error_ids.insert(tool_call_id);
        }
    }

    let error_info = error_info_for(input.error.as_ref(), None);
    let context_exceeded = input
        .error
        .as_ref()
        .is_some_and(|error| is_model_context_exceeded_error(&error_record(error)));

    let (session_id, logger) = {
        let internal = runtime.lock();
        (internal.session_id.clone(), internal.logger.clone())
    };
    let record = TurnUsageRecord {
        session_id,
        turn_id: input.turn_id.clone(),
        trace_id: Some(input.trace_context.trace_id.clone()),
        user_message_id: input.user_message_id.clone(),
        status: input.status.usage_status(),
        started_at: input.started_at,
        first_model_start_at,
        first_token_at,
        completed_at: Some(input.completed_at),
        duration_ms: Some(input.completed_at - input.started_at),
        time_to_first_token_ms: first_token_at.map(|at| at - input.started_at),
        model_request_count: Some(model_requests.len() as i64),
        model_retry_count: Some(
            model_network_events(input.events)
                .iter()
                .filter(|payload| {
                    payload.get("type").and_then(Value::as_str) == Some("model_retry_scheduled")
                })
                .count() as i64,
        ),
        tool_call_count: Some(tool_scheduled_ids.len() as i64),
        tool_error_count: Some(tool_error_ids.len() as i64),
        input_tokens: usage.as_ref().map(|usage| usage.input_tokens),
        output_tokens: usage.as_ref().map(|usage| usage.output_tokens),
        reasoning_tokens: usage.as_ref().map(|usage| usage.reasoning_tokens),
        cache_creation_input_tokens: usage.as_ref().map(|usage| usage.cache_write_tokens),
        cache_read_input_tokens: usage.as_ref().map(|usage| usage.cache_read_tokens),
        computed_total_tokens: usage.as_ref().map(|usage| usage.total_tokens),
        retryable: error_info.retryable,
        cancelled_by_user: Some(input.status == TurnUsageFactStatus::Cancelled),
        context_exceeded: Some(context_exceeded),
        error_type: error_info.type_,
        error_code: error_info.code,
    };
    if let Err(error) = usage_store.upsert_turn_usage(&record)
        && let Some(logger) = &logger
    {
        logger.warn(
            "Usage turn fact write failed",
            Some(&trace_log_context(
                &input.trace_context,
                json!({
                    "errorMessage": error.to_string(),
                    "event": "usage.turn.write.failed",
                    "module": "core.runtime",
                    "status": "failed",
                }),
            )),
        );
    }
    Ok(())
}

/// `modelNetworkEvents(events)`: the payloads of the network status events that carry a `type`.
fn model_network_events(events: &[SessionEvent]) -> Vec<&Value> {
    events
        .iter()
        .filter(|event| event.type_ == SessionEventType::ModelNetworkStatus)
        .map(|event| &event.payload)
        .filter(|payload| {
            payload
                .as_object()
                .is_some_and(|map| map.contains_key("type"))
        })
        .collect()
}

/// `firstModelTokenAt(events, startIndex)`.
fn first_model_token_at(events: &[SessionEvent], start_index: usize) -> Option<i64> {
    for event in events.iter().skip(start_index) {
        if event.type_ != SessionEventType::ModelStreaming {
            continue;
        }
        let kind = event.payload.get("kind").and_then(Value::as_str);
        let delta = event.payload.get("delta").and_then(Value::as_str);
        if matches!(kind, Some("text_delta") | Some("reasoning_delta"))
            && delta.is_some_and(|delta| !delta.is_empty())
        {
            return Some(event.timestamp);
        }
    }
    None
}

/// The result of `errorInfoFor`.
#[derive(Debug, Clone, Default)]
struct UsageErrorInfo {
    code: Option<String>,
    message: Option<String>,
    retryable: Option<bool>,
    type_: Option<String>,
}

/// `errorInfoFor(error, failedNetworkEvent)`. Every `RuntimeError` is an `Error` of the
/// original (it carries a name and a message); a core error answers its own fields first.
fn error_info_for(
    error: Option<&RuntimeError>,
    failed_network_event: Option<&Value>,
) -> UsageErrorInfo {
    let failed_reason = failed_network_event
        .and_then(|event| event.get("reason"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let failed_retryable = failed_network_event
        .and_then(|event| event.get("retryable"))
        .and_then(Value::as_bool);
    if let Some(error) = error {
        if let RuntimeError::Thrown(thrown) = error
            && let Some(core) = thrown.core.as_ref()
        {
            return UsageErrorInfo {
                code: Some(core.code.clone()),
                message: Some(core.message.clone()),
                retryable: Some(core.retryable),
                type_: Some(core.type_.as_str().to_string()),
            };
        }
        return UsageErrorInfo {
            code: None,
            message: Some(error.message()),
            retryable: failed_retryable,
            type_: Some(failed_reason.unwrap_or_else(|| error.name().to_string())),
        };
    }
    if let Some(event) = failed_network_event {
        return UsageErrorInfo {
            code: None,
            message: event
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string),
            retryable: failed_retryable,
            type_: failed_reason,
        };
    }
    UsageErrorInfo::default()
}

/// `RecordModelUsageInput["status"]`: the same union as the turn fact's.
pub type ModelUsageFactStatus = TurnUsageFactStatus;

/// `RecordModelUsageInput`, field for field. No `Default`: `Model` and `TraceContext` have
/// none; a literal names the optional fields (`None` for the original's absent ones).
/// `querySource` is the original's open string union (`"main_turn"`, `"compact"`,
/// `"session_title"`, `"goal_completion_verification"` or any string).
#[derive(Clone)]
pub struct RecordModelUsageFactInput<'a> {
    /// `assistantMessageId?`.
    pub assistant_message_id: Option<MessageId>,
    /// `attemptIndex?`.
    pub attempt_index: Option<i64>,
    /// `error?`.
    pub error: Option<RuntimeError>,
    /// `events`.
    pub events: &'a [SessionEvent],
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `networkEventStartIndex`.
    pub network_event_start_index: usize,
    /// `parentUserMessageId?`.
    pub parent_user_message_id: Option<MessageId>,
    /// `querySource`.
    pub query_source: String,
    /// `result?`.
    pub result: Option<RuntimeModelTextResult>,
    /// `startedAt` (epoch ms).
    pub started_at: i64,
    /// `status`.
    pub status: ModelUsageFactStatus,
    /// `toolCallCount?`.
    pub tool_call_count: Option<i64>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `recordModelUsageFact(runtime, input)`. As `record_turn_usage_fact`: the store write is caught
/// and logged, so the result is always `Ok`.
pub fn record_model_usage_fact(
    runtime: &AgentRuntime,
    input: RecordModelUsageFactInput<'_>,
) -> Result<(), RuntimeError> {
    let Some(usage_store) = usage_store_for(runtime) else {
        return Ok(());
    };
    let Some(usage_store) = usage_store.as_usage_store() else {
        return Ok(());
    };

    let completed_at = SystemClock::new().wall_ms();
    let network_events = model_network_events(
        input
            .events
            .get(input.network_event_start_index..)
            .unwrap_or(&[]),
    );
    let retry_count = network_events
        .iter()
        .filter(|payload| {
            payload.get("type").and_then(Value::as_str) == Some("model_retry_scheduled")
        })
        .count() as i64;
    let failed_network_event = network_events
        .iter()
        .rev()
        .find(|payload| payload.get("type").and_then(Value::as_str) == Some("model_request_failed"))
        .copied();
    let failed_usage: Option<ModelUsage> = failed_network_event
        .and_then(|event| event.get("usage"))
        .and_then(|usage| serde_json::from_value(usage.clone()).ok());
    let usage: Option<ModelUsage> = input
        .result
        .as_ref()
        .map(|result| result.usage)
        .or(failed_usage);
    let first_token_at = first_model_token_at(input.events, input.network_event_start_index);
    let duration_ms = completed_at - input.started_at;
    let error_info = error_info_for(input.error.as_ref(), failed_network_event);
    let context_exceeded = input
        .error
        .as_ref()
        .is_some_and(|error| is_model_context_exceeded_error(&error_record(error)))
        || failed_network_event
            .and_then(|event| event.get("reason"))
            .and_then(Value::as_str)
            == Some("context_exceeded");

    let (session_id, logger, agent, mode, task_type) = {
        let internal = runtime.lock();
        (
            internal.session_id.clone(),
            internal.logger.clone(),
            internal
                .config
                .agent_name
                .clone()
                .unwrap_or_else(|| "zcode-agent".to_string()),
            internal
                .config
                .mode
                .as_ref()
                .and_then(|mode| serde_json::to_value(mode).ok())
                .and_then(|mode| mode.as_str().map(str::to_string))
                .unwrap_or_else(|| "build".to_string()),
            internal
                .config
                .task_type
                .unwrap_or(SessionTaskType::Interactive),
        )
    };
    let logical_request_id = input
        .assistant_message_id
        .clone()
        .or_else(|| input.trace_context.span_id.clone())
        .unwrap_or_else(|| format!("{}:{}", input.query_source, input.started_at));
    let record = ModelUsageRecord {
        id: model_usage_id(&input),
        logical_request_id,
        attempt_index: input.attempt_index,
        session_id,
        turn_id: input.trace_context.turn_id.clone(),
        trace_id: Some(input.trace_context.trace_id.clone()),
        span_id: input.trace_context.span_id.clone(),
        assistant_message_id: input.assistant_message_id.clone(),
        parent_user_message_id: input.parent_user_message_id.clone(),
        query_source: input.query_source.clone(),
        provider_id: input.model.provider_id().clone(),
        model_id: input.model.model_id().clone(),
        reasoning_level: input.model.options().reasoning_level.clone(),
        agent: Some(agent),
        mode: Some(mode),
        task_type: Some(task_type),
        status: input.status.usage_status(),
        started_at: input.started_at,
        first_token_at,
        completed_at: Some(completed_at),
        duration_ms: Some(duration_ms),
        time_to_first_token_ms: first_token_at.map(|at| at - input.started_at),
        finish_reason: input
            .result
            .as_ref()
            .map(|result| result.finish_reason.clone()),
        tool_call_count: Some(input.tool_call_count.unwrap_or(0)),
        input_tokens: usage.as_ref().and_then(|usage| usage.input_tokens),
        output_tokens: usage.as_ref().and_then(|usage| usage.output_tokens),
        reasoning_tokens: usage.as_ref().and_then(|usage| usage.reasoning_tokens),
        cache_creation_input_tokens: usage.as_ref().and_then(|usage| usage.cache_write_tokens),
        cache_read_input_tokens: usage.as_ref().and_then(|usage| usage.cache_read_tokens),
        provider_total_tokens: usage.as_ref().and_then(|usage| usage.total_tokens),
        computed_total_tokens: None,
        retry_count: Some(retry_count),
        retryable: Some(error_info.retryable.unwrap_or(retry_count > 0)),
        cancelled_by_user: Some(input.status == TurnUsageFactStatus::Cancelled),
        context_exceeded: Some(context_exceeded),
        error_type: error_info.type_,
        error_code: error_info.code,
        error_message: error_info.message,
        raw_usage: usage
            .as_ref()
            .and_then(|usage| serde_json::to_value(usage).ok()),
        provider_metadata: input
            .result
            .as_ref()
            .and_then(|result| result.provider_metadata.clone())
            .map(Value::Object),
    };
    if let Err(error) = usage_store.record_model_usage(&record)
        && let Some(logger) = &logger
    {
        logger.warn(
            "Usage model fact write failed",
            Some(&trace_log_context(
                &input.trace_context,
                json!({
                    "errorMessage": error.to_string(),
                    "event": "usage.model.write.failed",
                    "module": "core.runtime",
                    "status": "failed",
                }),
            )),
        );
    }
    Ok(())
}

/// `modelUsageId(input)`.
fn model_usage_id(input: &RecordModelUsageFactInput<'_>) -> String {
    let logical_id = input
        .assistant_message_id
        .clone()
        .or_else(|| input.trace_context.span_id.clone())
        .unwrap_or_else(|| format!("{}_{}", input.query_source, input.started_at));
    format!(
        "usage_model_{}_{}_{}",
        input.query_source,
        logical_id,
        input.attempt_index.unwrap_or(0)
    )
}

/// `usageStoreFor(runtime)`: the session store when it is also a usage store, asked through
/// `SessionStorePort::as_usage_store` (R-T5-17). The store is returned as the session store
/// (the usage view borrows from it); `usage_store.as_usage_store()` is `Some` for it.
fn usage_store_for(runtime: &AgentRuntime) -> Option<Arc<dyn SessionStorePort>> {
    let session_store = runtime.lock().session_store.clone()?;
    session_store
        .as_usage_store()
        .is_some()
        .then_some(session_store)
}

/// `toolUsageId(sessionId, toolCallId)`.
fn tool_usage_id(session_id: &str, tool_call_id: &str) -> String {
    format!("usage_tool_{session_id}_{tool_call_id}")
}

/// `stringValue(value)`: a non-empty string.
fn string_value(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// `numberValue(value)`: a finite number truncated towards zero and clamped at zero.
fn number_value(value: Option<&Value>) -> i64 {
    match value.and_then(Value::as_f64) {
        Some(number) if number.is_finite() => number.trunc().max(0.0) as i64,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_value_helpers_follow_the_original() {
        assert_eq!(tool_usage_id("s", "c"), "usage_tool_s_c");
        assert_eq!(string_value(Some(&json!(""))), None);
        assert_eq!(string_value(Some(&json!("x"))), Some("x".to_string()));
        assert_eq!(string_value(Some(&json!(3))), None);
        assert_eq!(number_value(Some(&json!(-4.5))), 0);
        assert_eq!(number_value(Some(&json!(7.9))), 7);
        assert_eq!(number_value(Some(&json!("7"))), 0);
        assert_eq!(number_value(None), 0);
    }

    /// Pinned by `lanes/t5/usage_model_probe.ts` (run 2026-12-08), rows plain+failed, plain,
    /// failed, none.
    #[test]
    fn the_error_info_follows_the_original_branches() {
        let show = |info: UsageErrorInfo| {
            (
                info.code,
                info.message,
                info.retryable,
                info.type_.map(|text| text.to_string()),
            )
        };
        let failed = json!({ "reason": "rate_limited", "retryable": true, "message": "slow down" });
        let plain = RuntimeError::named("Error", "boom");
        assert_eq!(
            show(error_info_for(Some(&plain), Some(&failed))),
            (
                None,
                Some("boom".into()),
                Some(true),
                Some("rate_limited".into())
            )
        );
        assert_eq!(
            show(error_info_for(Some(&plain), None)),
            (None, Some("boom".into()), None, Some("Error".into()))
        );
        assert_eq!(
            show(error_info_for(None, Some(&failed))),
            (
                None,
                Some("slow down".into()),
                Some(true),
                Some("rate_limited".into())
            )
        );
        assert_eq!(show(error_info_for(None, None)), (None, None, None, None));
    }

    /// Pinned by `lanes/t5/usage_store_fixture_probe.ts` (run 2026-12-09, the original's
    /// `createTestAgentRuntime` with its recording session store): a session store that is not
    /// a usage store receives nothing ("plain store calls 0"); one that is receives exactly the
    /// record the original prints ("usage store calls 1", "record ...").
    #[test]
    fn a_tool_usage_record_reaches_only_a_usage_store() {
        use crate::runtime::agent_runtime::test_session_store::RecordingSessionStore;
        use crate::runtime::agent_runtime::test_support::{test_deps, test_runtime_with};
        use crate::runtime::types::{AgentRuntimeConfig, AgentRuntimeDeps};
        let runtime_with_session_store = |port| {
            test_runtime_with(
                AgentRuntimeConfig::default(),
                AgentRuntimeDeps {
                    session_store: Some(port),
                    ..test_deps()
                },
            )
        };
        let trace: TraceContext = serde_json::from_value(
            json!({ "traceId": "trace_ctx", "spanId": "span_ctx", "turnId": "turn_ctx" }),
        )
        .expect("the probe's trace context parses");
        let event = SessionEvent {
            id: "event_1".into(),
            session_id: "session_probe".into(),
            turn_id: None,
            type_: SessionEventType::ToolCallScheduled,
            timestamp: 1_700_000_000_000,
            trace_id: "trace_event".into(),
            sequence_number: 1,
            payload: json!({ "toolCallId": "call_1", "toolName": "Read" }),
        };
        let (plain, plain_port) = RecordingSessionStore::new_port();
        let runtime = runtime_with_session_store(plain_port);
        record_tool_usage_from_event(&runtime, &event, &trace);
        assert_eq!(plain.tool_usage_records().len(), 0);

        let (usage, usage_port) = RecordingSessionStore::new_usage_port();
        let runtime = runtime_with_session_store(usage_port);
        record_tool_usage_from_event(&runtime, &event, &trace);
        let records = usage.tool_usage_records();
        assert_eq!(records.len(), 1);
        // Compared as JSON values (every key and value exact, the same key set): the port gets a
        // typed `ToolUsageRecord`, whose serialized key order is the contract's declaration
        // order, not the original's object literal order.
        assert_eq!(
            serde_json::to_value(&records[0]).unwrap(),
            serde_json::from_str::<Value>(
                r#"{"id":"usage_tool_sess_00000000-0000-4000-8000-000000000001_call_1","sessionID":"sess_00000000-0000-4000-8000-000000000001","turnID":"turn_ctx","traceID":"trace_event","toolCallID":"call_1","toolName":"Read","sideEffectScope":"none","readOnly":true,"destructive":false,"startedAt":1700000000000,"status":"running","approvalStatus":"none"}"#
            )
            .unwrap()
        );
    }
}
