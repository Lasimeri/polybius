//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/turn-errors.ts`: the turn's abort
//! scope, its failure and cancellation errors, and the event that records a turn's outcome.
//!
//! Differences that the types force:
//! - The thrown value is a [`RuntimeError`]. The original reads it by property access
//!   (`name`, `message`, `code`, `type`, `context`, `cause`, `zcodeTurnFault`); the private
//!   `error_record` projects a `RuntimeError` (and a `CoreError` cause, downcast back) to that
//!   JSON record, which `findExternalTurnFault`, `isTurnCancellationError` and
//!   `isModelContextExceededError` walk as the original walks the object. A JSON record is a
//!   tree, so the original's `WeakSet` cycle guard has no input; the depth limit is kept.
//!   The projection is meant to move to `runtime/types.rs` once a second file needs it.
//! - An external turn fault is a `ThrownError` with `turn_fault: true` (the original's
//!   `zcodeTurnFault` marker); as an abort reason it is `CancelReason::Fault { code, message }`.
//!   Every other cancel reason is read as the platform's default `AbortError`
//!   (`name: "AbortError"`, `message: "The operation was aborted."`, numeric `code` 20).
//! - Every `RuntimeError` is an `Error` (`error instanceof Error` is always true); a thrown
//!   `CoreError` is passed on as the `CoreError` itself.
//! - `TurnAbortScope.dispose` drops the parent's `on_cancel` guard.
//! - The `TurnError` payload has no `stack`: a Rust error carries none.

use std::error::Error;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::events::session_events::{
    SessionEvent, SessionEventType, create_model_usage_summary_from_events,
};
use zc_contracts::logging::logger::LogStatus;
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_rt::{CancelGuard, CancelReason, CancelToken};

use super::model_errors::is_model_context_exceeded_error;
use crate::errors::error_payload::{
    ErrorPayloadRole, project_execution_error_payload as project_payload, with_error_payload_role,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::{RuntimeError, ThrownError};

pub use crate::errors::error_payload::project_execution_error_payload;

/// `TurnAbortScope`.
pub struct TurnAbortScope {
    /// The parent's abort listener; dropped by `dispose`.
    guard: Option<CancelGuard>,
    /// `signal`.
    pub signal: CancelToken,
}

impl TurnAbortScope {
    /// `dispose`: removes the listener on the parent signal.
    pub fn dispose(self) {
        drop(self.guard);
    }
}

const EXTERNAL_TURN_FAULT_MARKER: &str = "zcode.externalTurnFault";

/// How deep the cause chain is followed (`depth <= 6`).
const MAX_CAUSE_DEPTH: usize = 6;

/// `createExternalTurnFaultError`: the narrow entry through which the host aborts a turn and
/// asks core to persist a TurnError instead of a user cancellation.
pub fn create_external_turn_fault_error(code: &str, message: Option<&str>) -> RuntimeError {
    RuntimeError::Thrown(ThrownError {
        name: "Error".to_string(),
        message: message.unwrap_or(code).to_string(),
        code: Some(code.to_string()),
        core: None,
        cause: None,
        turn_fault: true,
        context: None,
    })
}

/// The JSON record of a thrown value, as the original reads it by property access.
pub(crate) fn error_record(error: &RuntimeError) -> Value {
    match error {
        RuntimeError::Cancelled(reason) => cancel_reason_record(reason),
        RuntimeError::Thrown(thrown) => {
            if let Some(core) = &thrown.core {
                let mut record = core_error_record(core);
                if core.cause.is_none()
                    && let (Value::Object(map), Some(cause)) = (&mut record, &thrown.cause)
                {
                    map.insert("cause".to_string(), error_record(cause));
                }
                return record;
            }
            let mut record = Map::new();
            record.insert("name".to_string(), json!(thrown.name));
            record.insert("message".to_string(), json!(thrown.message));
            if let Some(code) = &thrown.code {
                record.insert("code".to_string(), json!(code));
            }
            // `error.context`, read by property access like the other fields.
            if let Some(context) = &thrown.context {
                record.insert("context".to_string(), Value::Object((**context).clone()));
            }
            if thrown.turn_fault {
                record.insert(
                    "zcodeTurnFault".to_string(),
                    json!(EXTERNAL_TURN_FAULT_MARKER),
                );
            }
            if let Some(cause) = &thrown.cause {
                record.insert("cause".to_string(), error_record(cause));
            }
            Value::Object(record)
        }
    }
}

/// The record of an abort reason: a fault error, or the default `AbortError`.
fn cancel_reason_record(reason: &CancelReason) -> Value {
    match reason {
        CancelReason::Fault { code, message } => json!({
            "name": "Error",
            "message": message,
            "code": code,
            "zcodeTurnFault": EXTERNAL_TURN_FAULT_MARKER,
        }),
        _ => json!({
            "name": "AbortError",
            "message": "The operation was aborted.",
            "code": 20,
        }),
    }
}

/// The record of a `CoreError` (its `name` is `"Error"`).
fn core_error_record(core: &CoreError) -> Value {
    let mut record = Map::new();
    record.insert("name".to_string(), json!("Error"));
    record.insert("message".to_string(), json!(core.message));
    record.insert("type".to_string(), json!(core.type_.as_str()));
    record.insert("code".to_string(), json!(core.code));
    if let Some(context) = &core.context {
        record.insert("context".to_string(), Value::Object(context.clone()));
    }
    record.insert("recoverable".to_string(), json!(core.recoverable));
    record.insert("retryable".to_string(), json!(core.retryable));
    if let Some(cause) = &core.cause {
        record.insert("cause".to_string(), dyn_error_record(cause.as_ref()));
    }
    Value::Object(record)
}

/// The record of a `cause` of a `CoreError`.
fn dyn_error_record(error: &(dyn Error + 'static)) -> Value {
    if let Some(error) = error.downcast_ref::<RuntimeError>() {
        return error_record(error);
    }
    if let Some(core) = error.downcast_ref::<CoreError>() {
        return core_error_record(core);
    }
    json!({ "name": "Error", "message": error.to_string() })
}

/// `findExternalTurnFault`: the fault record in the cause chain.
fn find_external_turn_fault(error: &Value) -> Option<&Value> {
    let mut current = error;
    for _ in 0..=MAX_CAUSE_DEPTH {
        let Value::Object(record) = current else {
            return None;
        };
        if record.get("zcodeTurnFault") == Some(&json!(EXTERNAL_TURN_FAULT_MARKER))
            && record.get("code").is_some_and(Value::is_string)
        {
            return Some(current);
        }
        current = record.get("cause")?;
    }
    None
}

/// The fault of an abort reason or of a thrown value, as the fault error.
fn external_turn_fault(
    error: &RuntimeError,
    abort_signal: Option<&CancelToken>,
) -> Option<RuntimeError> {
    let reason = abort_signal
        .and_then(CancelToken::reason)
        .map(|reason| cancel_reason_record(&reason));
    let error = error_record(error);
    let fault = reason
        .as_ref()
        .and_then(find_external_turn_fault)
        .or_else(|| find_external_turn_fault(&error))?;
    let text = |key: &str| fault.get(key).and_then(Value::as_str).map(str::to_string);
    Some(RuntimeError::Thrown(ThrownError {
        name: text("name").unwrap_or_else(|| "Error".to_string()),
        message: text("message").unwrap_or_default(),
        code: text("code"),
        core: None,
        cause: None,
        turn_fault: true,
        context: None,
    }))
}

/// `error instanceof Error ? error : undefined`: a thrown `CoreError` is passed on as itself.
fn error_cause(error: &RuntimeError) -> Option<Arc<dyn Error + Send + Sync>> {
    match error {
        RuntimeError::Thrown(ThrownError {
            core: Some(core), ..
        }) => Some(Arc::new((**core).clone())),
        _ => Some(Arc::new(error.clone())),
    }
}

/// The `CoreError` a thrown value is, if it is one.
fn thrown_core_error(error: &RuntimeError) -> Option<&CoreError> {
    match error {
        RuntimeError::Thrown(thrown) => thrown.core.as_deref(),
        RuntimeError::Cancelled(_) => None,
    }
}

/// `createTurnAbortScope`: a turn signal that follows the parent's abort and its reason.
pub fn create_turn_abort_scope(parent_signal: Option<&CancelToken>) -> TurnAbortScope {
    let controller = CancelToken::new();

    let Some(parent_signal) = parent_signal else {
        return TurnAbortScope {
            guard: None,
            signal: controller,
        };
    };
    if let Some(reason) = parent_signal.reason() {
        controller.cancel(reason);
        return TurnAbortScope {
            guard: None,
            signal: controller,
        };
    }

    let turn = controller.clone();
    let guard = parent_signal.on_cancel(move |reason| {
        if !turn.is_cancelled() {
            turn.cancel(reason.clone());
        }
    });

    TurnAbortScope {
        guard: Some(guard),
        signal: controller,
    }
}

/// `throwIfTurnAborted`.
pub fn throw_if_turn_aborted(signal: Option<&CancelToken>) -> Result<(), Box<CoreError>> {
    let Some(reason) = signal.and_then(CancelToken::reason) else {
        return Ok(());
    };
    Err(Box::new(create_turn_cancelled_error(
        &RuntimeError::Cancelled(reason),
    )))
}

/// `createTurnFailureError`.
pub fn create_turn_failure_error(
    error: &RuntimeError,
    abort_signal: Option<&CancelToken>,
    fallback_message: &str,
) -> CoreError {
    if let Some(external_fault) = external_turn_fault(error, abort_signal) {
        return create_core_error(
            CoreErrorType::UnknownError,
            &external_fault.to_string(),
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(external_fault)),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        );
    }
    if is_turn_cancellation_error(error, abort_signal) {
        return create_turn_cancelled_error(error);
    }

    if let Some(core) = thrown_core_error(error)
        && (core.type_ == CoreErrorType::ModelContextExceeded
            || (fallback_message == "Turn execution failed"
                && core.type_ == CoreErrorType::ModelError))
    {
        return core.clone();
    }

    if is_model_context_exceeded_error(&error_record(error)) {
        return create_core_error(
            CoreErrorType::ModelContextExceeded,
            "Model request exceeded the provider context window.",
            Some(CreateCoreErrorOptions {
                cause: error_cause(error),
                recoverable: Some(true),
                retryable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        );
    }

    create_core_error(
        CoreErrorType::UnknownError,
        fallback_message,
        Some(CreateCoreErrorOptions {
            cause: error_cause(error),
            // A turn-level UnknownError is only the shared lifecycle wrapper; the UI and the
            // error payload show the user-readable root cause of the provider or tool below,
            // which the generic text must not displace from the summary.
            context: Some(with_error_payload_role(None, ErrorPayloadRole::Wrapper)),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `createTurnCancelledError`.
pub fn create_turn_cancelled_error(error: &RuntimeError) -> CoreError {
    if let Some(core) = thrown_core_error(error)
        && core.type_ == CoreErrorType::TurnCancelled
    {
        return core.clone();
    }

    create_core_error(
        CoreErrorType::TurnCancelled,
        "Turn was cancelled.",
        Some(CreateCoreErrorOptions {
            cause: error_cause(error),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// The `params` of [`append_turn_outcome_event`].
pub struct AppendTurnOutcomeEventParams<'a> {
    /// `coreError`.
    pub core_error: &'a CoreError,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `durationMs`.
    pub duration_ms: i64,
    /// `turnPhase`.
    pub turn_phase: &'a str,
    /// `inputId`.
    pub input_id: Option<&'a str>,
    /// `highspeedCardId`.
    pub highspeed_card_id: Option<&'a str>,
    /// `highspeedFallbackUnavailable`.
    pub highspeed_fallback_unavailable: Option<bool>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
    /// `fallbackMessage`.
    pub fallback_message: &'a str,
    /// `logEvent`.
    pub log_event: &'a str,
    /// `logLabel`.
    pub log_label: &'a str,
    /// `preserveQueueAutoDrainOnCancel`.
    pub preserve_queue_auto_drain_on_cancel: Option<bool>,
    /// `backgroundSubagentResultConsumed`.
    pub background_subagent_result_consumed: Option<bool>,
    /// `workflowResultConsumed`.
    pub workflow_result_consumed: Option<bool>,
    /// `historyRoundCount`.
    pub history_round_count: Option<i64>,
}

/// `appendTurnOutcomeEvent`: a user interruption (TurnCancelled) is a normal end and is not
/// recorded as an error. The turn, compact and rewind catches all used to emit TurnError
/// unconditionally, which the reducer, UI and desktop map to `turn.failed`; here a cancellation
/// emits TurnComplete(resultType "cancelled") so that the state returns cleanly to idle, and only
/// a real error emits TurnError. The caller still throws the core error and records usage.
pub fn append_turn_outcome_event(
    runtime: &AgentRuntime,
    params: AppendTurnOutcomeEventParams<'_>,
) -> Result<(), RuntimeError> {
    let core_error = params.core_error;
    let trace_context = params.trace_context;
    let cancelled = core_error.type_ == CoreErrorType::TurnCancelled;
    let core_record = core_error_record(core_error);
    let external_fault = find_external_turn_fault(&core_record);
    let projected_error = project_payload(&core_record, Some(params.fallback_message));

    let outcome_event = if cancelled {
        let mut payload = Map::new();
        payload.insert("response".to_string(), json!(""));
        payload.insert("tokenCount".to_string(), json!(0));
        if let Some(usage) = create_model_usage_summary_from_events(params.events) {
            payload.insert(
                "usage".to_string(),
                serde_json::to_value(usage).unwrap_or(Value::Null),
            );
        }
        payload.insert("toolCallCount".to_string(), json!(0));
        payload.insert(
            "historyRoundCount".to_string(),
            json!(params.history_round_count.unwrap_or(0)),
        );
        payload.insert("duration".to_string(), json!(params.duration_ms));
        payload.insert("resultType".to_string(), json!("cancelled"));
        if let Some(input_id) = params.input_id {
            payload.insert("inputId".to_string(), json!(input_id));
        }
        if params.background_subagent_result_consumed == Some(true) {
            payload.insert("backgroundSubagentResultConsumed".to_string(), json!(true));
        }
        if params.workflow_result_consumed == Some(true) {
            payload.insert("workflowResultConsumed".to_string(), json!(true));
        }
        if params.preserve_queue_auto_drain_on_cancel == Some(true) {
            payload.insert("preserveQueueAutoDrainOnCancel".to_string(), json!(true));
        }
        create_event(
            runtime,
            SessionEventType::TurnComplete,
            Value::Object(payload),
            trace_context,
        )
    } else {
        let mut error = Map::new();
        let type_ = external_fault
            .and_then(|fault| fault.get("code").cloned())
            .unwrap_or_else(|| json!(core_error.type_.as_str()));
        error.insert("type".to_string(), type_);
        // coreError.message is often generic text; the real provider or network reason is in
        // the cause chain, and the readable payload fields let the desktop and recovery show
        // the root cause.
        if let Ok(Value::Object(projected)) = serde_json::to_value(&projected_error) {
            error.extend(projected);
        }
        let mut attribution = match error.get("attribution") {
            Some(Value::Object(attribution)) => attribution.clone(),
            _ => Map::new(),
        };
        // Root cause of a bug: at creation there is no userInput row yet. Every new error
        // publishes a string or null, so the renderer can tell an ordinary turn from an old
        // agent without the field.
        attribution.insert(
            "highspeedCardId".to_string(),
            params.highspeed_card_id.map_or(Value::Null, |id| json!(id)),
        );
        // With nowhere to fall back there is no fallback event, and the code of a request-time
        // failure is a provider code; the renderer cannot infer the card from it, so core
        // publishes "attributed and nowhere to fall back" as a structured fact.
        if params.highspeed_fallback_unavailable == Some(true) {
            attribution.insert("highspeedFallbackUnavailable".to_string(), json!(true));
        }
        error.insert("attribution".to_string(), Value::Object(attribution));

        let mut payload = Map::new();
        payload.insert("error".to_string(), Value::Object(error));
        payload.insert("turnPhase".to_string(), json!(params.turn_phase));
        if let Some(input_id) = params.input_id {
            payload.insert("inputId".to_string(), json!(input_id));
        }
        if params.background_subagent_result_consumed == Some(true) {
            payload.insert("backgroundSubagentResultConsumed".to_string(), json!(true));
        }
        if params.workflow_result_consumed == Some(true) {
            payload.insert("workflowResultConsumed".to_string(), json!(true));
        }
        create_event(
            runtime,
            SessionEventType::TurnError,
            Value::Object(payload),
            trace_context,
        )
    };
    append_event(runtime, outcome_event.clone(), trace_context)?;
    params.events.push(outcome_event);

    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        let mut context = trace_context_to_log_context(trace_context);
        context.event = Some(params.log_event.to_string());
        context.module = Some("core.runtime".to_string());
        context.status = Some(if cancelled {
            LogStatus::Cancelled
        } else {
            LogStatus::Failed
        });
        context
            .extra
            .insert("turnPhase".to_string(), json!(params.turn_phase));
        logger.error(
            &format!("{} failed", params.log_label),
            Some(core_error),
            Some(&context),
        );
    }
    Ok(())
}

/// `isTurnCancellationError`.
pub fn is_turn_cancellation_error(
    error: &RuntimeError,
    abort_signal: Option<&CancelToken>,
) -> bool {
    if external_turn_fault(error, abort_signal).is_some() {
        return false;
    }
    if abort_signal.is_some_and(CancelToken::is_cancelled) {
        return true;
    }

    let record = error_record(error);
    let mut current = &record;
    for _ in 0..=MAX_CAUSE_DEPTH {
        let Value::Object(record) = current else {
            return false;
        };
        let text = |key: &str| record.get(key).and_then(Value::as_str);
        let turn_cancelled = CoreErrorType::TurnCancelled.as_str();
        let code = text("code");
        if text("type") == Some(turn_cancelled)
            || code == Some(turn_cancelled)
            || code == Some("MODEL_REQUEST_CANCELLED")
            || code == Some("model_request_cancelled")
            || code == Some("ABORT_ERR")
            || text("name") == Some("AbortError")
        {
            return true;
        }

        let Some(cause) = record.get("cause") else {
            return false;
        };
        current = cause;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thrown(message: &str, code: Option<&str>, cause: Option<RuntimeError>) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: "Error".to_string(),
            message: message.to_string(),
            code: code.map(str::to_string),
            core: None,
            cause: cause.map(Box::new),
            turn_fault: false,
            context: None,
        })
    }

    fn named(name: &str) -> RuntimeError {
        RuntimeError::named(name, "m")
    }

    // Expected values: lanes/t6/run7_error_record_probe.ts (the original reads `error.context`
    // of createTurnFailureError's cause).
    #[test]
    fn records_the_context_of_a_thrown_value_like_the_original() {
        let mut with = thrown("boom", None, None);
        if let RuntimeError::Thrown(inner) = &mut with {
            let context = json!({"tool": "Bash", "attempt": 2});
            inner.context = context.as_object().cloned().map(Box::new);
        }
        let core_error = RuntimeError::from(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "core failed",
            Some(zc_contracts::errors::index::CreateCoreErrorOptions {
                context: json!({"path": "a.txt"}).as_object().cloned(),
                ..Default::default()
            }),
        ));
        let rows: [(&RuntimeError, Option<Value>); 3] = [
            (&with, Some(json!({"tool": "Bash", "attempt": 2}))),
            (&thrown("plain", None, None), None),
            (&core_error, Some(json!({"path": "a.txt"}))),
        ];
        for (error, expected) in rows {
            assert_eq!(error_record(error).get("context").cloned(), expected);
        }
    }

    fn core(type_: CoreErrorType, message: &str) -> RuntimeError {
        RuntimeError::from(create_core_error(type_, message, None))
    }

    fn cancelled(reason: CancelReason) -> CancelToken {
        let token = CancelToken::new();
        token.cancel(reason);
        token
    }

    fn fault_reason() -> CancelReason {
        CancelReason::Fault {
            code: "HOST_FAULT".to_string(),
            message: "host stopped".to_string(),
        }
    }

    /// The fields the probe prints: `type`, `code`, `message`, `context`, `recoverable`,
    /// `retryable` and the cause's `name`, `message`, `code`.
    fn brief(error: &CoreError) -> Value {
        let Value::Object(mut record) = core_error_record(error) else {
            unreachable!("a core error record is an object")
        };
        record.remove("name");
        if let Some(Value::Object(cause)) = record.get_mut("cause") {
            cause.retain(|key, _| key == "name" || key == "message" || key == "code");
        }
        Value::Object(record)
    }

    // Expected values: lanes/t6/run5_probe.ts, rows "te ...".
    #[test]
    fn turn_failure_errors() {
        let plain = thrown("boom", None, None);
        let cases: Vec<(&str, RuntimeError, Option<CancelToken>, &str, Value)> = vec![
            (
                "plain",
                plain.clone(),
                None,
                "Turn execution failed",
                json!({"type":"unknown_error","code":"UNKNOWN_ERROR","message":"Turn execution failed","context":{"errorPayloadRole":"wrapper"},"recoverable":false,"retryable":false,"cause":{"name":"Error","message":"boom"}}),
            ),
            (
                "aborted",
                plain.clone(),
                Some(cancelled(CancelReason::User)),
                "Turn execution failed",
                json!({"type":"turn_cancelled","code":"TURN_CANCELLED","message":"Turn was cancelled.","recoverable":true,"retryable":false,"cause":{"name":"Error","message":"boom"}}),
            ),
            (
                "fault signal",
                plain.clone(),
                Some(cancelled(fault_reason())),
                "Turn execution failed",
                json!({"type":"unknown_error","code":"UNKNOWN_ERROR","message":"host stopped","recoverable":true,"retryable":false,"cause":{"name":"Error","message":"host stopped","code":"HOST_FAULT"}}),
            ),
            (
                "fault cause",
                thrown(
                    "x",
                    None,
                    Some(create_external_turn_fault_error(
                        "HOST_FAULT",
                        Some("host stopped"),
                    )),
                ),
                None,
                "Turn execution failed",
                json!({"type":"unknown_error","code":"UNKNOWN_ERROR","message":"host stopped","recoverable":true,"retryable":false,"cause":{"name":"Error","message":"host stopped","code":"HOST_FAULT"}}),
            ),
            (
                "core model",
                core(CoreErrorType::ModelError, "model down"),
                None,
                "Turn execution failed",
                json!({"type":"model_error","code":"MODEL_ERROR","message":"model down","recoverable":false,"retryable":false}),
            ),
            (
                "core model other",
                core(CoreErrorType::ModelError, "model down"),
                None,
                "Compact failed",
                json!({"type":"unknown_error","code":"UNKNOWN_ERROR","message":"Compact failed","context":{"errorPayloadRole":"wrapper"},"recoverable":false,"retryable":false,"cause":{"name":"Error","message":"model down","code":"MODEL_ERROR"}}),
            ),
            (
                "context",
                thrown(
                    "prompt is too long: 300000 tokens > 200000 maximum",
                    None,
                    None,
                ),
                None,
                "Turn execution failed",
                json!({"type":"model_context_exceeded","code":"MODEL_CONTEXT_EXCEEDED","message":"Model request exceeded the provider context window.","recoverable":true,"retryable":true,"cause":{"name":"Error","message":"prompt is too long: 300000 tokens > 200000 maximum"}}),
            ),
            (
                "wrapped abort",
                thrown(
                    "outer",
                    None,
                    Some(thrown("inner", Some("ABORT_ERR"), None)),
                ),
                None,
                "Turn execution failed",
                json!({"type":"turn_cancelled","code":"TURN_CANCELLED","message":"Turn was cancelled.","recoverable":true,"retryable":false,"cause":{"name":"Error","message":"outer"}}),
            ),
        ];
        for (label, error, signal, fallback, expected) in cases {
            let failure = create_turn_failure_error(&error, signal.as_ref(), fallback);
            assert_eq!(brief(&failure), expected, "{label}");
        }

        let already = create_turn_cancelled_error(&core(CoreErrorType::TurnCancelled, "already"));
        assert_eq!(
            brief(&already),
            json!({"type":"turn_cancelled","code":"TURN_CANCELLED","message":"already","recoverable":false,"retryable":false})
        );
    }

    #[test]
    fn turn_cancellation_errors() {
        let plain = thrown("boom", None, None);
        let user = cancelled(CancelReason::User);
        let fault = cancelled(fault_reason());
        let cases = [
            is_turn_cancellation_error(&plain, None),
            is_turn_cancellation_error(&plain, Some(&user)),
            is_turn_cancellation_error(&plain, Some(&fault)),
            is_turn_cancellation_error(
                &thrown(
                    "outer",
                    None,
                    Some(thrown("inner", Some("ABORT_ERR"), None)),
                ),
                None,
            ),
            is_turn_cancellation_error(&thrown("m", Some("MODEL_REQUEST_CANCELLED"), None), None),
            is_turn_cancellation_error(&thrown("m", Some("model_request_cancelled"), None), None),
            is_turn_cancellation_error(&named("AbortError"), None),
            is_turn_cancellation_error(&core(CoreErrorType::TurnCancelled, "c"), None),
        ];
        assert_eq!(cases, [false, true, false, true, true, true, true, true]);
    }

    #[test]
    fn the_turn_scope_follows_the_parent() {
        let parent = CancelToken::new();
        let scope = create_turn_abort_scope(Some(&parent));
        assert!(throw_if_turn_aborted(Some(&scope.signal)).is_ok());
        parent.cancel(fault_reason());
        assert_eq!(scope.signal.reason(), Some(fault_reason()));
        let error = throw_if_turn_aborted(Some(&scope.signal)).expect_err("aborted");
        assert_eq!(error.type_, CoreErrorType::TurnCancelled);
        scope.dispose();

        let already = create_turn_abort_scope(Some(&cancelled(CancelReason::User)));
        assert_eq!(already.signal.reason(), Some(CancelReason::User));
    }
}
