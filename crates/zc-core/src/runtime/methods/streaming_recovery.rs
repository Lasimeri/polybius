//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/streaming-recovery.ts` (370
//! lines): the stream-recovery budget, the Start Plan busy classification and admission retry,
//! the recovery events and the partial-output recovery of a model step. Written, not compiled
//! (wrapped).
//!
//! Differences, each forced by the port:
//! - `walkErrorRecords(error)` walks the JSON record of a `RuntimeError` along `cause` (the
//!   record `helpers::turn_errors::error_record` builds, request R-T10-6 to make it public),
//!   at most 7 records deep; the `WeakSet` cycle guard is moot (a `RuntimeError` cause chain is
//!   owned, so it has no cycle).
//! - `createStartPlanBusyAutoRetryExhaustedError` needs a thrown value with `code` and
//!   `context`; `ThrownError` has no `context` field (request R-T10-7 to lane t5's types.rs):
//!   the function is gated in place on it.
//! - The three regular expressions are the original's patterns through `zc_regex::JsRegex`
//!   (run 5 replaced the hand-written scans; every feature they use, `\b`, alternation and the
//!   `i` flag, is supported per docs/FOUNDATIONS.md), each compiled once in a `OnceLock`.
//!   Pinned by lanes/t10/streaming_recovery_regex_probe.ts.
//!
//! RUN 6: the whole file compiles (R-T10-6 and R-T10-7 landed). `abortController.abort()`
//! without a reason is `CancelReason::Other("This operation was aborted")`.

pub use recovery::*;

mod recovery {
    use serde_json::{Map, Value, json};
    use zc_contracts::interfaces::shared::{MessageId, ToolCallId};
    use zc_contracts::model::model::Model;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_regex::JsRegex;
    use zc_rt::{CancelGuard, CancelReason, CancelToken, Clock, SystemClock};

    use std::sync::{Arc, OnceLock};

    use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::{
        STREAM_RECOVERY_DISCARDED_ERROR_NAME, STREAM_RECOVERY_DISCARDED_FINISH, SessionEventType,
    };
    use crate::runtime::helpers::index::{
        create_stream_recovery_anchor_id, create_streaming_tool_attempt_id,
    };
    use crate::runtime::helpers::turn_errors::error_record;
    use crate::runtime::internal_turn_methods::{
        AssistantMessageUpdate, AssistantMessageUpdateError,
    };
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::methods::message_persistence::persist_assistant_message;
    use crate::runtime::methods::turn_loop_state::{
        PendingStreamRecoveryRequest, RegularTurnLoopState, record_model_history_round,
    };
    use crate::runtime::types::{RuntimeError, ThrownError};

    /// `STREAM_RECOVERY_MAX_RETRIES`: past the adapter's retry boundary an SSE stall can only
    /// reopen the stream from a safe anchor through core recovery; one recovery would fail on
    /// consecutive short jitters, far from the model's default 10 retries.
    pub const STREAM_RECOVERY_MAX_RETRIES: i64 = 10;
    const PREVIOUS_MESSAGE_ANCHOR_SUFFIX: &str = "previous-message-anchor";
    const START_PLAN_BUSY_PROVIDER_CODES: [&str; 3] = ["3008", "3009", "3010"];
    const START_PLAN_BUSY_RETRY_PROVIDER_IDS: [&str; 2] =
        ["account:bigmodel-start-plan", "account:zai-start-plan"];
    const START_PLAN_BUSY_MAIN_TURN_ADMISSION_RETRY_DELAYS_MS: [i64; 2] = [1_000, 2_000];
    /// `START_PLAN_BUSY_AUTO_RETRY_EXHAUSTED_MESSAGE`.
    pub const START_PLAN_BUSY_AUTO_RETRY_EXHAUSTED_MESSAGE: &str =
        "Start Plan is busy and automatic model stream recovery reached the maximum retry count.";
    const TRANSIENT_ERROR_CODES: [&str; 8] = [
        "model_request_timeout",
        "model_rate_limited",
        "model_server_error",
        "model_network_error",
        "MODEL_REQUEST_TIMEOUT",
        "MODEL_RATE_LIMITED",
        "MODEL_SERVER_ERROR",
        "MODEL_NETWORK_ERROR",
    ];
    const TRANSIENT_ERROR_REASONS: [&str; 5] = [
        "stream_idle_timeout",
        "rate_limited",
        "server_error",
        "network_error",
        "timeout",
    ];

    /// `StreamRecoveryAttempt`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct StreamRecoveryAttempt {
        /// `maxRetries`.
        pub max_retries: i64,
        /// `retryNumber`.
        pub retry_number: i64,
    }

    /// The `options` of the two emitters: `{ assistantMessageId, failedRequestId?, traceContext }`.
    #[derive(Clone, Debug)]
    pub struct EmitStreamRecoveryOptions {
        /// `assistantMessageId`.
        pub assistant_message_id: MessageId,
        /// `failedRequestId?` (an empty string is never stored: the original spreads it only when
        /// truthy).
        pub failed_request_id: Option<String>,
        /// `traceContext`.
        pub trace_context: TraceContext,
    }

    /// `recovery` of `emitStreamRecoveryRetryEvents`.
    #[derive(Clone, Debug)]
    pub struct StreamRecoveryRetryDetails {
        /// `...recoveryAttempt`.
        pub attempt: StreamRecoveryAttempt,
        /// `discardedReasoningBytes`.
        pub discarded_reasoning_bytes: usize,
        /// `discardedTextBytes`.
        pub discarded_text_bytes: usize,
        /// `reason: "latest_committed_tool_result" | "no_tool_committed"`.
        pub reason: String,
        /// `toolCallIds`.
        pub tool_call_ids: Vec<ToolCallId>,
    }

    /// The input of [`get_start_plan_busy_admission_retry_delay_ms`].
    pub struct StartPlanBusyAdmissionRetryDelayInput<'a> {
        /// `error`.
        pub error: &'a RuntimeError,
        /// `providerId`.
        pub provider_id: &'a str,
        /// `state`.
        pub state: &'a RegularTurnLoopState,
        /// `turnNumber`.
        pub turn_number: i64,
    }

    /// The input of [`recover_partial_assistant_output_failure`] (`runtime` and `state` are
    /// arguments).
    pub struct RecoverPartialAssistantOutputFailureInput<'a> {
        /// `abortController`.
        pub abort_controller: CancelToken,
        /// `assistantCreatedAt`.
        pub assistant_created_at: i64,
        /// `discardedReasoningBytes`.
        pub discarded_reasoning_bytes: usize,
        /// `discardedTextBytes`.
        pub discarded_text_bytes: usize,
        /// `error`.
        pub error: &'a RuntimeError,
        /// `options.model`.
        pub model: Arc<dyn Model>,
        /// `options` without `model`.
        pub options: EmitStreamRecoveryOptions,
        /// `turnAbortListener`: dropping the guard removes the listener.
        pub turn_abort_listener: Option<CancelGuard>,
    }

    /// `hasStreamRecoveryBudget(state)`.
    pub fn has_stream_recovery_budget(state: &RegularTurnLoopState) -> bool {
        state.stream_recovery_retry_count < STREAM_RECOVERY_MAX_RETRIES
    }

    /// `isStartPlanBusyStreamRecoveryFailure(error)`.
    pub fn is_start_plan_busy_stream_recovery_failure(error: &RuntimeError) -> bool {
        for record in walk_error_records(error) {
            let context = record.get("context").and_then(Value::as_object);
            let provider_code = string_value(record.get("providerCode"))
                .or_else(|| string_value(context.and_then(|context| context.get("providerCode"))))
                .or_else(|| string_value(record.get("code")))
                .or_else(|| string_value(context.and_then(|context| context.get("code"))));
            if provider_code.is_some_and(|code| START_PLAN_BUSY_PROVIDER_CODES.contains(&code)) {
                return true;
            }
        }
        false
    }

    /// `createStartPlanBusyAutoRetryExhaustedError(error)`.
    pub fn create_start_plan_busy_auto_retry_exhausted_error(error: &RuntimeError) -> RuntimeError {
        let provider_code =
            find_start_plan_busy_provider_code(error).unwrap_or_else(|| "3010".to_owned());
        let mut context = Map::new();
        context.insert("providerCode".into(), json!(provider_code));
        context.insert("reason".into(), json!("rate_limited"));
        context.insert("retryable".into(), json!(false));
        context.insert("startPlanBusyAutoRetryExhausted".into(), json!(true));
        RuntimeError::Thrown(ThrownError {
            name: "StartPlanBusyAutoRetryExhaustedError".to_owned(),
            message: START_PLAN_BUSY_AUTO_RETRY_EXHAUSTED_MESSAGE.to_owned(),
            code: Some("model_rate_limited".to_owned()),
            core: None,
            // `cause: error instanceof Error ? error : undefined`: every RuntimeError is an Error.
            cause: Some(Box::new(error.clone())),
            turn_fault: false,
            context: Some(Box::new(context)),
        })
    }

    /// `beginStreamRecoveryAttempt(state)`.
    pub fn begin_stream_recovery_attempt(
        state: &mut RegularTurnLoopState,
    ) -> StreamRecoveryAttempt {
        state.stream_recovery_retry_count += 1;
        StreamRecoveryAttempt {
            retry_number: state.stream_recovery_retry_count,
            max_retries: STREAM_RECOVERY_MAX_RETRIES,
        }
    }

    /// `beginStartPlanBusyAdmissionRetryAttempt(state)`.
    pub fn begin_start_plan_busy_admission_retry_attempt(
        state: &mut RegularTurnLoopState,
    ) -> StreamRecoveryAttempt {
        state.stream_recovery_retry_count += 1;
        StreamRecoveryAttempt {
            retry_number: state.stream_recovery_retry_count,
            max_retries: START_PLAN_BUSY_MAIN_TURN_ADMISSION_RETRY_DELAYS_MS.len() as i64,
        }
    }

    /// `getStartPlanBusyAdmissionRetryDelayMs(input)`.
    pub fn get_start_plan_busy_admission_retry_delay_ms(
        input: StartPlanBusyAdmissionRetryDelayInput<'_>,
    ) -> Option<i64> {
        if input.turn_number <= 0 {
            return None;
        }
        if !START_PLAN_BUSY_RETRY_PROVIDER_IDS.contains(&input.provider_id) {
            return None;
        }
        if !is_start_plan_busy_stream_recovery_failure(input.error) {
            return None;
        }
        usize::try_from(input.state.stream_recovery_retry_count)
            .ok()
            .and_then(|index| START_PLAN_BUSY_MAIN_TURN_ADMISSION_RETRY_DELAYS_MS.get(index))
            .copied()
    }

    /// `emitStreamRecoveryStarted(runtime, state, options, error, recoveryAttempt)`.
    pub fn emit_stream_recovery_started(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: &EmitStreamRecoveryOptions,
        error: &RuntimeError,
        recovery_attempt: &StreamRecoveryAttempt,
    ) -> Result<(), RuntimeError> {
        let mut payload = Map::new();
        payload.insert(
            "attemptId".into(),
            json!(create_streaming_tool_attempt_id(
                &options.assistant_message_id
            )),
        );
        payload.insert(
            "assistantMessageId".into(),
            json!(options.assistant_message_id),
        );
        payload.insert(
            "failureKind".into(),
            json!(classify_stream_recovery_failure(error)),
        );
        payload.insert("message".into(), json!(error.message()));
        payload.insert("retryNumber".into(), json!(recovery_attempt.retry_number));
        payload.insert("maxRetries".into(), json!(recovery_attempt.max_retries));
        if let Some(failed_request_id) = options.failed_request_id.as_ref() {
            payload.insert("failedRequestId".into(), json!(failed_request_id));
        }
        let event = create_event(
            runtime,
            SessionEventType::StreamRecoveryStarted,
            Value::Object(payload),
            &options.trace_context,
        );
        append_event(runtime, event.clone(), &options.trace_context)?;
        state.events.push(event);
        Ok(())
    }

    /// `emitStreamRecoveryRetryEvents(runtime, state, options, recovery)`.
    pub fn emit_stream_recovery_retry_events(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: &EmitStreamRecoveryOptions,
        recovery: StreamRecoveryRetryDetails,
    ) -> Result<(), RuntimeError> {
        let anchor_id = match recovery.tool_call_ids.last() {
            Some(latest_tool_call_id) => {
                create_stream_recovery_anchor_id(&options.assistant_message_id, latest_tool_call_id)
            }
            None => create_previous_message_recovery_anchor_id(&options.assistant_message_id),
        };
        let attempt_id = create_streaming_tool_attempt_id(&options.assistant_message_id);
        let mut retry_started = Map::new();
        retry_started.insert("attemptId".into(), json!(attempt_id));
        retry_started.insert("anchorId".into(), json!(anchor_id));
        retry_started.insert("retryNumber".into(), json!(recovery.attempt.retry_number));
        retry_started.insert("maxRetries".into(), json!(recovery.attempt.max_retries));
        retry_started.insert("streamMode".into(), json!("sse"));
        if let Some(failed_request_id) = options.failed_request_id.as_ref() {
            retry_started.insert("failedRequestId".into(), json!(failed_request_id));
        }
        let recovery_events = [
            create_event(
                runtime,
                SessionEventType::StreamRecoveryAnchorSelected,
                json!({
                    "attemptId": attempt_id,
                    "anchorId": anchor_id,
                    "reason": recovery.reason,
                    "committedToolCallIds": recovery.tool_call_ids,
                }),
                &options.trace_context,
            ),
            create_event(
                runtime,
                SessionEventType::StreamRecoveryTailDiscarded,
                json!({
                    "attemptId": attempt_id,
                    "anchorId": anchor_id,
                    "assistantMessageId": options.assistant_message_id,
                    "discardedReasoningBytes": recovery.discarded_reasoning_bytes,
                    "discardedTextBytes": recovery.discarded_text_bytes,
                    "discardedToolCallIds": [],
                }),
                &options.trace_context,
            ),
            create_event(
                runtime,
                SessionEventType::StreamRecoveryRetryStarted,
                Value::Object(retry_started),
                &options.trace_context,
            ),
        ];
        for event in recovery_events {
            append_event(runtime, event.clone(), &options.trace_context)?;
            state.events.push(event);
        }
        // Once SSE has emitted part of its events, the next request is a new model request that
        // core recovery starts, not an adapter attempt=2; the source requestId must be attached
        // to the next model_request_started explicitly, so the user can see that recovery request
        // B really went out after the old request A timed out.
        state.pending_stream_recovery_request = Some(PendingStreamRecoveryRequest {
            attempt_id,
            anchor_id: Some(anchor_id),
            max_retries: recovery.attempt.max_retries,
            retry_number: recovery.attempt.retry_number,
            recovered_from_request_id: options.failed_request_id.clone(),
        });
        Ok(())
    }

    /// `recoverPartialAssistantOutputFailure(input)`.
    pub fn recover_partial_assistant_output_failure(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        input: RecoverPartialAssistantOutputFailureInput<'_>,
    ) -> Result<bool, RuntimeError> {
        if input.discarded_reasoning_bytes + input.discarded_text_bytes == 0
            || !is_retryable_stream_recovery_failure(input.error)
        {
            return Ok(false);
        }

        // reasoning_delta crosses the adapter's retry boundary for live display, but the old
        // Core counted only the body, so a thinking stream that broke before the body failed
        // outright. Without tools the body and the thinking are both an uncommitted assistant
        // tail and must reopen from the previous provider-safe anchor together.
        // `abortController.abort()` without a reason: the default AbortError message.
        input.abort_controller.cancel(CancelReason::Other(
            "This operation was aborted".to_string(),
        ));
        let recovery_attempt = begin_stream_recovery_attempt(state);
        emit_stream_recovery_started(
            runtime,
            state,
            &input.options,
            input.error,
            &recovery_attempt,
        )?;
        persist_assistant_message(
            runtime,
            &input.options.assistant_message_id,
            &state.current_user_message_id,
            input.assistant_created_at,
            Some(AssistantMessageUpdate {
                completed: Some(SystemClock::new().wall_ms()),
                error: Some(AssistantMessageUpdateError {
                    name: STREAM_RECOVERY_DISCARDED_ERROR_NAME.to_owned(),
                    data: json!({
                        "message": "Partial assistant output was discarded before a streaming retry.",
                        "retryNumber": recovery_attempt.retry_number,
                    })
                    .as_object()
                    .cloned(),
                }),
                finish: Some(STREAM_RECOVERY_DISCARDED_FINISH.to_owned()),
                ..Default::default()
            }),
            &input.options.trace_context,
            Some(&input.model),
        )?;
        state.model_response = String::new();
        state.model_step_count += 1;
        record_model_history_round(state);
        let received = state
            .turn_machine
            .receive_model_response("")
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(received);
        let aggregated = state
            .turn_machine
            .aggregate_results()
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(aggregated);
        emit_stream_recovery_retry_events(
            runtime,
            state,
            &input.options,
            StreamRecoveryRetryDetails {
                attempt: recovery_attempt,
                discarded_reasoning_bytes: input.discarded_reasoning_bytes,
                discarded_text_bytes: input.discarded_text_bytes,
                reason: "no_tool_committed".to_owned(),
                tool_call_ids: Vec::new(),
            },
        )?;
        drop(input.turn_abort_listener);
        Ok(true)
    }

    fn create_previous_message_recovery_anchor_id(assistant_message_id: &MessageId) -> String {
        format!("{assistant_message_id}:{PREVIOUS_MESSAGE_ANCHOR_SUFFIX}")
    }

    fn find_start_plan_busy_provider_code(error: &RuntimeError) -> Option<String> {
        for record in walk_error_records(error) {
            let context = record.get("context").and_then(Value::as_object);
            let candidates = [
                string_value(record.get("providerCode")),
                string_value(context.and_then(|context| context.get("providerCode"))),
                string_value(record.get("code")),
                string_value(context.and_then(|context| context.get("code"))),
            ];
            if let Some(code) = candidates
                .into_iter()
                .flatten()
                .find(|code| START_PLAN_BUSY_PROVIDER_CODES.contains(code))
            {
                return Some(code.to_owned());
            }
        }
        None
    }

    fn is_retryable_stream_recovery_failure(error: &RuntimeError) -> bool {
        for record in walk_error_records(error) {
            if record.get("retryable") == Some(&Value::Bool(true)) {
                return true;
            }
            let context = record.get("context").and_then(Value::as_object);
            if context.and_then(|context| context.get("retryable")) == Some(&Value::Bool(true)) {
                return true;
            }
            let code = string_value(record.get("code"))
                .or_else(|| string_value(context.and_then(|context| context.get("code"))));
            if code.is_some_and(|code| TRANSIENT_ERROR_CODES.contains(&code)) {
                return true;
            }
            let reason = string_value(record.get("reason"))
                .or_else(|| string_value(context.and_then(|context| context.get("reason"))));
            if reason.is_some_and(|reason| TRANSIENT_ERROR_REASONS.contains(&reason)) {
                return true;
            }
            if string_value(record.get("name")) == Some("ModelStreamIdleTimeoutError") {
                return true;
            }
            if string_value(record.get("message")).is_some_and(is_transient_message) {
                return true;
            }
        }
        false
    }

    /// `classifyStreamRecoveryFailure(error)`.
    pub fn classify_stream_recovery_failure(error: &RuntimeError) -> &'static str {
        for record in walk_error_records(error) {
            let context = record.get("context").and_then(Value::as_object);
            let reason = string_value(record.get("reason"))
                .or_else(|| string_value(context.and_then(|context| context.get("reason"))));
            let code = string_value(record.get("code"))
                .or_else(|| string_value(context.and_then(|context| context.get("code"))));
            let name = string_value(record.get("name"));
            let message = string_value(record.get("message"));
            if reason == Some("stream_idle_timeout")
                || code == Some("model_request_timeout")
                || code == Some("MODEL_REQUEST_TIMEOUT")
                || name == Some("ModelStreamIdleTimeoutError")
                || message.is_some_and(|message| {
                    regex(&TIMEOUT_MESSAGE, r"\btimeout|timed out|stalled\b", "i").is_match(message)
                })
            {
                return "provider_timeout";
            }
            if reason == Some("network_error")
                || code == Some("model_network_error")
                || code == Some("MODEL_NETWORK_ERROR")
                || message.is_some_and(|message| {
                    regex(&NETWORK_MESSAGE, r"\bECONNRESET|EPIPE|ETIMEDOUT\b", "i")
                        .is_match(message)
                })
            {
                return "provider_network_error";
            }
        }
        // `error instanceof Error`: every RuntimeError is one.
        "provider_stream_error"
    }

    /// `/\b(stream idle|stream stalled|timeout|timed out|ECONNRESET|EPIPE|ETIMEDOUT)\b/i`.
    fn is_transient_message(message: &str) -> bool {
        regex(
            &TRANSIENT_MESSAGE,
            r"\b(stream idle|stream stalled|timeout|timed out|ECONNRESET|EPIPE|ETIMEDOUT)\b",
            "i",
        )
        .is_match(message)
    }

    static TIMEOUT_MESSAGE: OnceLock<JsRegex> = OnceLock::new();
    static NETWORK_MESSAGE: OnceLock<JsRegex> = OnceLock::new();
    static TRANSIENT_MESSAGE: OnceLock<JsRegex> = OnceLock::new();

    /// The original's regex literals, each compiled once through `zc_regex` (JS syntax: `\b` is
    /// the ASCII word boundary, the `i` flag, the alternation binding loosest).
    fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
        slot.get_or_init(|| {
            JsRegex::new(pattern, flags).expect("the pattern is a supported JS expression")
        })
    }

    /// `walkErrorRecords(error)`: the record and its `cause` chain, depth 0 to 6.
    fn walk_error_records(error: &RuntimeError) -> Vec<Map<String, Value>> {
        let mut records = Vec::new();
        let mut current = Some(error_record(error));
        for _depth in 0..=6 {
            let Some(Value::Object(record)) = current.take() else {
                break;
            };
            current = record.get("cause").cloned();
            records.push(record);
        }
        records
    }

    /// `stringValue(value)`: a non-empty string.
    fn string_value(value: Option<&Value>) -> Option<&str> {
        value
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    }
}

#[cfg(test)]
mod busy_tests {
    use super::is_start_plan_busy_stream_recovery_failure;
    use crate::runtime::types::{RuntimeError, ThrownError};

    fn err(code: Option<&str>, cause: Option<RuntimeError>) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: "Error".to_string(),
            message: "boom".to_string(),
            code: code.map(str::to_string),
            core: None,
            cause: cause.map(Box::new),
            ..ThrownError::default()
        })
    }

    fn chain(depth: usize, code: &str) -> RuntimeError {
        (0..depth).fold(err(Some(code), None), |inner, _| err(None, Some(inner)))
    }

    // Expected values pinned by lanes/t10/streaming_recovery_busy_probe.ts (2026-12-08).
    #[test]
    fn start_plan_busy_classification_equals_the_original() {
        let rows = [
            ("code3010", err(Some("3010"), None), true),
            ("code3009", err(Some("3009"), None), true),
            ("code4000", err(Some("4000"), None), false),
            ("emptyCode", err(Some(""), None), false),
            ("noCode", err(None, None), false),
            (
                "causeDepth1",
                err(None, Some(err(Some("3008"), None))),
                true,
            ),
            ("causeDepth6", chain(6, "3008"), true),
            ("causeDepth7", chain(7, "3008"), false),
            (
                "outerWinsFirstNonBusy",
                err(Some("4000"), Some(err(Some("3009"), None))),
                true,
            ),
        ];
        for (name, error, expected) in rows {
            assert_eq!(
                is_start_plan_busy_stream_recovery_failure(&error),
                expected,
                "{name}"
            );
        }
    }
}

#[cfg(test)]
mod regex_tests {
    use zc_regex::JsRegex;

    // The literals of streaming-recovery.ts lines 328, 336, 345 and turn-model-step.ts line 815,
    // exactly as the wrapped code passes them to `JsRegex::new`. Expected rows pinned by
    // lanes/t10/streaming_recovery_regex_probe.ts (timeout, network, transient, han).
    #[test]
    fn the_original_literals_match_as_in_javascript() {
        let timeout = JsRegex::new(r"\btimeout|timed out|stalled\b", "i").unwrap();
        let network = JsRegex::new(r"\bECONNRESET|EPIPE|ETIMEDOUT\b", "i").unwrap();
        let transient = JsRegex::new(
            r"\b(stream idle|stream stalled|timeout|timed out|ECONNRESET|EPIPE|ETIMEDOUT)\b",
            "i",
        )
        .unwrap();
        let han = JsRegex::new(r"\p{Script=Han}", "u").unwrap();
        let rows: [(&str, [bool; 4]); 23] = [
            ("Request TIMEOUT", [true, false, true, false]),
            ("requesttimeout", [false, false, false, false]),
            ("timeouts", [true, false, false, false]),
            ("_timeout", [false, false, false, false]),
            ("it timed out", [true, false, true, false]),
            ("xtimed outx", [true, false, false, false]),
            ("stalledx", [false, false, false, false]),
            ("xstalled", [true, false, false, false]),
            ("Stream Idle for 30s", [false, false, true, false]),
            ("read ECONNRESET", [false, true, true, false]),
            ("xECONNRESETx", [false, false, false, false]),
            ("ECONNRESETx", [false, true, false, false]),
            ("EPIPEx", [false, true, false, false]),
            ("xepipe", [false, true, false, false]),
            ("etimedout", [false, true, true, false]),
            ("xETIMEDOUT", [false, true, false, false]),
            ("ETIMEDOUTx", [false, false, false, false]),
            ("", [false, false, false, false]),
            ("\u{6c49}\u{5b57}", [false, false, false, true]),
            ("\u{3005}", [false, false, false, true]),
            ("\u{30a2}", [false, false, false, false]),
            ("\u{ac00}", [false, false, false, false]),
            ("\u{20000}", [false, false, false, true]),
        ];
        for (input, expected) in rows {
            let got = [
                timeout.is_match(input),
                network.is_match(input),
                transient.is_match(input),
                han.is_match(input),
            ];
            assert_eq!(got, expected, "{input:?}");
        }
    }
}
