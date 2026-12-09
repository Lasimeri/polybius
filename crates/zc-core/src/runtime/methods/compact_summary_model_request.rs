//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-summary-model-request.ts`:
//! the summary request is streamed first; when the stream fails before any content block was
//! committed it is sent once more without streaming, unless it was cancelled, overflowed the
//! window, carried too large media, or the request itself was rejected at setup (those errors
//! belong to the request and a second transport must not hide them).
//!
//! Differences: the model is a [`CompactSummaryModel`] port. Its `stream_text` folds the
//! provider's stream into one [`CompactSummaryResult`] and reports the original's stream checks
//! as a failure ("Compact summary stream ended before finish", "... without a complete provider
//! response") together with whether a content block was committed; the AI SDK event state
//! machine (`applyCompactSummaryStreamEvent`, provider boundaries) lives in that port. Logical
//! call ids, invocation context, status sink and the fallback's log line are not ported (no
//! telemetry in the port). An error is a [`CompactRequestError`]: the parts of the original's
//! `unknown` error that the checks read.

use zc_contracts::errors::index::CoreErrorType;
use zc_rt::CancelToken;

use crate::compact::manual::TokenUsageLike;
use crate::runtime::helpers::compact_selection::PromptTooLongCause;

/// Why a model call was made (`modelCall.callCause`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactCallCause {
    /// The streamed request.
    Initial,
    /// The non-streamed retry after a failed stream.
    FallbackReplacement,
}

/// One summary request (`CompactSummaryModelRequest` after `cleanRequest`): the messages, and
/// the output limit (`options.maxOutputTokens`). The tools are the port's (the turn's tools).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactSummaryModelRequest<M> {
    /// The provider messages: the selected history and the compaction prompt.
    pub messages: Vec<M>,
    /// The output limit.
    pub max_output_tokens: Option<i64>,
    /// Streamed or the fallback.
    pub call_cause: CompactCallCause,
}

/// The answer of a summary request (`RuntimeModelTextResult`, the fields compaction reads).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactSummaryResult {
    /// The text.
    pub text: String,
    /// The finish reason.
    pub finish_reason: String,
    /// `providerMetadata.rawFinishReason`.
    pub raw_finish_reason: Option<String>,
    /// The names of the tool calls in the answer.
    pub tool_call_names: Vec<String>,
    /// The usage.
    pub usage: TokenUsageLike,
}

/// What compaction reads of an error (the original walks `unknown` values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactRequestError {
    /// The error's message (`error.message`).
    pub message: String,
    /// The `message` of every level of the error chain, outermost first (the message rule of
    /// `isModelContextExceededError`).
    pub messages: Vec<String>,
    /// Every `type`, `code`, `reason`, `stopReason` and context `type`/`code`/`reason` value of
    /// the chain (the marker rule).
    pub markers: Vec<String>,
    /// The texts `getPromptTooLongTokenGap` reads.
    pub cause: PromptTooLongCause,
    /// A core error's type (`isCoreError`).
    pub core_type: Option<CoreErrorType>,
    /// A core error's `retryable`; `None` for any other error.
    pub retryable: Option<bool>,
    /// The turn was cancelled (`isTurnCancellationError`).
    pub cancelled: bool,
    /// `isModelMediaTooLargeError`.
    pub media_too_large: bool,
    /// `isCompactSummarySetupFailure`: the request was rejected at setup (a model selection or
    /// configuration error, or an HTTP rejection other than 404 before the response body).
    pub setup_failure: bool,
}

impl CompactRequestError {
    /// An error of one message (a plain `Error`).
    pub fn plain(message: &str) -> CompactRequestError {
        CompactRequestError {
            message: message.to_string(),
            messages: vec![message.to_string()],
            cause: PromptTooLongCause::message(message),
            ..CompactRequestError::default()
        }
    }
}

/// A failed stream: the error and whether a content block had been committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactStreamFailure {
    /// The error.
    pub error: CompactRequestError,
    /// Content was committed: the request must not be replayed.
    pub committed_content_block: bool,
}

/// The model of the summary request.
pub trait CompactSummaryModel<M> {
    /// The streamed request, folded into one answer.
    fn stream_text(
        &mut self,
        request: &CompactSummaryModelRequest<M>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactStreamFailure>;
    /// The non-streamed request.
    fn generate_text(
        &mut self,
        request: &CompactSummaryModelRequest<M>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactRequestError>;
}

/// `runCompactSummaryModelRequest`: the streamed request, then at most one non-streamed retry.
pub fn run_compact_summary_model_request<M: Clone>(
    model: &mut dyn CompactSummaryModel<M>,
    request: &CompactSummaryModelRequest<M>,
    cancel: &CancelToken,
) -> Result<CompactSummaryResult, CompactRequestError> {
    let streaming = CompactSummaryModelRequest {
        call_cause: CompactCallCause::Initial,
        ..request.clone()
    };
    match model.stream_text(&streaming, cancel) {
        Ok(result) => Ok(result),
        Err(failure) => handle_compact_summary_stream_failure(model, &streaming, failure, cancel),
    }
}

fn handle_compact_summary_stream_failure<M: Clone>(
    model: &mut dyn CompactSummaryModel<M>,
    request: &CompactSummaryModelRequest<M>,
    failure: CompactStreamFailure,
    cancel: &CancelToken,
) -> Result<CompactSummaryResult, CompactRequestError> {
    let error = failure.error;
    if error.cancelled
        || cancel.is_cancelled()
        || is_model_context_exceeded_error(&error)
        || error.media_too_large
        || error.setup_failure
        || failure.committed_content_block
    {
        return Err(error);
    }
    // The stream's deltas never reached the session or the screen, so before a content block
    // is committed the request can be dropped and sent again without streaming.
    let fallback = CompactSummaryModelRequest {
        call_cause: CompactCallCause::FallbackReplacement,
        ..request.clone()
    };
    model.generate_text(&fallback, cancel)
}

/// The markers of a context overflow (`MODEL_CONTEXT_EXCEEDED_MARKERS`, model-errors.ts).
const MODEL_CONTEXT_EXCEEDED_MARKERS: &[&str] = &[
    "model_context_exceeded",
    "context_exceeded",
    "context_length_exceeded",
    "context_window_exceeded",
    "model_context_window_exceeded",
    "prompt_too_long",
];

/// `isModelContextExceededMarker` (model-errors.ts; that file is not ported and not lane t2's,
/// so the rule is here).
pub fn is_model_context_exceeded_marker(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase();
        MODEL_CONTEXT_EXCEEDED_MARKERS.contains(&value.as_str())
    })
}

/// `isModelContextExceededMessage` (model-errors.ts): "context" with "exceed" or "too long", or
/// "prompt" with "too long".
pub fn is_model_context_exceeded_message(value: &str) -> bool {
    let message = value
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase();
    !message.is_empty()
        && ((message.contains("context") && message.contains("exceed"))
            || (message.contains("context") && message.contains("too long"))
            || (message.contains("prompt") && message.contains("too long")))
}

/// `isModelContextExceededError` (model-errors.ts): a core error of that type, a marker, or a
/// message of the chain.
pub fn is_model_context_exceeded_error(error: &CompactRequestError) -> bool {
    error.core_type == Some(CoreErrorType::ModelContextExceeded)
        || error
            .markers
            .iter()
            .any(|marker| is_model_context_exceeded_marker(Some(marker)))
        || error
            .messages
            .iter()
            .any(|message| is_model_context_exceeded_message(message))
}

/// `runCompactSummaryModelRequest({ logger, model, request })` as the runtime calls it: the
/// core above over a [`CompactSummaryModel`] implementation for the runtime's `Model`
/// (`RuntimeSummaryModel`), which folds the provider stream with the original's state machine
/// (`applyCompactSummaryStreamEvent`, `applyCompactProviderBoundary`, the two stream checks),
/// sends the original's request object (invocation context with the model call, status sink,
/// header refresh, preserved stream boundaries) and keeps the full result and the thrown error
/// object, which the entry point returns as the original returns and rethrows them. The
/// error the core decides on is projected by the runtime's own predicates
/// (`isTurnCancellationError`, `isModelContextExceededError`, `isModelMediaTooLargeError`,
/// `isCompactSummarySetupFailure`).
pub mod on_runtime {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    use serde_json::{Map, Value, json};
    use zc_contracts::compact::index::CompactTrigger;
    use zc_contracts::events::session_events::random_uuid;
    use zc_contracts::logging::logger::{LogContext, Logger};
    use zc_contracts::model::index::{
        CompactStreamBoundary, ModelInputMessage, ModelStatusSink, ModelStreamEvent, ModelToolCall,
        ModelToolContract,
    };
    use zc_contracts::model::invocation_context::{
        ModelInvocationContext, RefreshRuntimeHeadersBeforeAttempt,
    };
    use zc_contracts::model::model::{Model, ModelOptions, ModelRequest};
    use zc_contracts::telemetry::index::{
        ModelApiCallCause, ModelApiCallObservation, ModelApiCustomAttributes, ModelApiOperation,
    };
    use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
    use zc_rt::CancelToken;

    use super::{
        CompactCallCause, CompactRequestError, CompactStreamFailure, CompactSummaryModel,
        CompactSummaryModelRequest, CompactSummaryResult,
        run_compact_summary_model_request as run_core,
    };
    use crate::compact::manual::TokenUsageLike;
    use crate::runtime::helpers::compact_selection::on_runtime::prompt_too_long_cause_from_error;
    use crate::runtime::helpers::model_errors::{
        is_model_context_exceeded_error, is_model_media_too_large_error, normalize_stream_error,
    };
    use crate::runtime::helpers::model_tool_call_validation::{
        ModelToolCallValidationContext, ModelToolCallValidationModel,
        normalize_model_tool_calls_for_runtime,
    };
    use crate::runtime::helpers::turn_errors::{error_record, is_turn_cancellation_error};
    use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

    /// `COMPACT_SUMMARY_SETUP_ERROR_CODES`.
    const COMPACT_SUMMARY_SETUP_ERROR_CODES: &[&str] = &[
        "invalid_model_selection",
        "model_config_missing",
        "provider_not_found",
        "provider_not_configured",
        "model_not_found",
        "invalid_model_request",
    ];

    /// The runtime's `CompactSummaryModelRequest` (compact-active.ts builds it).
    pub struct RuntimeCompactModelRequest {
        /// `abortSignal`.
        pub abort_signal: Option<CancelToken>,
        /// `maxOutputTokens`.
        pub max_output_tokens: i64,
        /// `messages`.
        pub messages: Vec<ModelInputMessage>,
        /// `metadata` (`traceContextToLogContext(modelTraceContext)`).
        pub metadata: LogContext,
        /// `modelCall.attributes.compactionOuterAttempt`.
        pub compaction_outer_attempt: i64,
        /// `modelCall.attributes.compactionTrigger`.
        pub compaction_trigger: CompactTrigger,
        /// `modelCall.operationId`.
        pub operation_id: String,
        /// `statusSink`.
        pub status_sink: Arc<dyn ModelStatusSink>,
        /// `preserveProviderStreamBoundaries`.
        pub preserve_provider_stream_boundaries: bool,
        /// `traceContext`.
        pub trace_context: TraceContext,
        /// `tools`.
        pub tools: Vec<ModelToolContract>,
        /// `toolSearchEnabled`.
        pub tool_search_enabled: bool,
        /// `refreshRuntimeHeadersBeforeAttempt`.
        pub refresh_runtime_headers_before_attempt: Option<RefreshRuntimeHeadersBeforeAttempt>,
    }

    /// `CompactSummaryFinish`.
    struct CompactSummaryFinish {
        finish_reason: String,
        provider_metadata: Option<Map<String, Value>>,
        usage: zc_contracts::model::index::ModelUsage,
    }

    /// `CompactSummaryStreamState` (`createCompactSummaryStreamState`).
    #[derive(Default)]
    struct CompactSummaryStreamState {
        committed_text: String,
        committed_content_block: bool,
        current_text_block_id: Option<String>,
        finish: Option<CompactSummaryFinish>,
        pending_text_by_id: HashMap<Option<String>, String>,
        provider_content_block_types: HashMap<i64, String>,
        provider_message_protocol_observed: bool,
        provider_response_started: bool,
        provider_stop_reason_present: bool,
        saw_delta: bool,
        tool_call_ids: HashSet<String>,
        tool_calls: Vec<ModelToolCall>,
    }

    /// `commitNormalizedContentBlock(state)`.
    fn commit_normalized_content_block(state: &mut CompactSummaryStreamState) {
        if !state.provider_message_protocol_observed {
            state.committed_content_block = true;
        }
    }

    /// `hasCompactSummaryStopReason(state)`.
    fn has_compact_summary_stop_reason(state: &CompactSummaryStreamState) -> bool {
        if state.provider_message_protocol_observed {
            return state.provider_stop_reason_present;
        }
        let raw_finish_reason = state
            .finish
            .as_ref()
            .and_then(|finish| finish.provider_metadata.as_ref())
            .and_then(|metadata| metadata.get("rawFinishReason"))
            .and_then(Value::as_str);
        if raw_finish_reason.is_some_and(|raw| {
            !raw.trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        }) {
            return true;
        }
        state.finish.as_ref().is_some_and(|finish| {
            let reason = finish
                .finish_reason
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_lowercase();
            !reason.is_empty() && reason != "other"
        })
    }

    /// `isProviderContentBlockDeltaCompatible(blockType, deltaType)`.
    fn is_provider_content_block_delta_compatible(
        block_type: &str,
        delta_type: Option<&str>,
    ) -> bool {
        match delta_type {
            Some("text_delta") => block_type == "text",
            Some("input_json_delta") => block_type == "tool_use" || block_type == "server_tool_use",
            Some("signature_delta") => block_type == "thinking",
            Some("thinking_delta") => block_type == "thinking" || block_type == "redacted_thinking",
            _ => true,
        }
    }

    /// `applyCompactProviderBoundary(state, event)`.
    fn apply_compact_provider_boundary(
        state: &mut CompactSummaryStreamState,
        boundary: &CompactStreamBoundary,
    ) -> Result<(), RuntimeError> {
        if *boundary == CompactStreamBoundary::InferredContentBlockStop {
            commit_normalized_content_block(state);
            return Ok(());
        }
        if !state.provider_message_protocol_observed {
            state.committed_content_block = false;
        }
        state.provider_message_protocol_observed = true;
        match boundary {
            CompactStreamBoundary::InferredContentBlockStop => {}
            CompactStreamBoundary::ProviderStopReason { present } => {
                state.provider_stop_reason_present = *present;
            }
            CompactStreamBoundary::ProviderResponseStart => {
                state.provider_response_started = true;
            }
            CompactStreamBoundary::ProviderContentBlockStart { block_type, index } => {
                let (Some(index), Some(block_type)) = (index, block_type) else {
                    return Err(RuntimeError::new(
                        "Invalid compact provider content block start",
                    ));
                };
                state
                    .provider_content_block_types
                    .insert(*index, block_type.clone());
            }
            CompactStreamBoundary::ProviderContentBlockDelta { delta_type, index } => {
                let block_type =
                    index.and_then(|index| state.provider_content_block_types.get(&index));
                let compatible = block_type.is_some_and(|block_type| {
                    is_provider_content_block_delta_compatible(block_type, delta_type.as_deref())
                });
                if !compatible {
                    return Err(RuntimeError::new(
                        "Invalid compact provider content block delta",
                    ));
                }
            }
            CompactStreamBoundary::ProviderContentBlockStop { index } => {
                let known = index
                    .is_some_and(|index| state.provider_content_block_types.contains_key(&index));
                if !state.provider_response_started || !known {
                    return Err(RuntimeError::new(
                        "Invalid compact provider content block stop",
                    ));
                }
                state.committed_content_block = true;
            }
        }
        Ok(())
    }

    /// `isCompactSummarySetupFailure(error)`.
    fn is_compact_summary_setup_failure(error: &RuntimeError) -> bool {
        let record = error_record(error);
        let context = record.get("context").and_then(Value::as_object);
        let phase = context
            .and_then(|context| context.get("streamFailurePhase"))
            .and_then(Value::as_str);
        if phase == Some("response_body") {
            return false;
        }
        if phase == Some("request_setup") {
            // A 404 can be a missing streaming endpoint; the fallback may still succeed.
            return context.and_then(|context| context.get("httpResponseStatus"))
                != Some(&json!(404));
        }
        record
            .get("code")
            .and_then(Value::as_str)
            .is_some_and(|code| COMPACT_SUMMARY_SETUP_ERROR_CODES.contains(&code))
    }

    /// What the core reads of a thrown error, by the runtime's predicates.
    fn compact_request_error(
        error: &RuntimeError,
        abort_signal: Option<&CancelToken>,
    ) -> CompactRequestError {
        let record = error_record(error);
        let core = match error {
            RuntimeError::Thrown(thrown) => thrown.core.as_deref(),
            RuntimeError::Cancelled(_) => None,
        };
        CompactRequestError {
            message: error.message(),
            messages: Vec::new(),
            markers: if is_model_context_exceeded_error(&record) {
                vec!["model_context_exceeded".to_string()]
            } else {
                Vec::new()
            },
            cause: prompt_too_long_cause_from_error(error),
            core_type: core.map(|core| core.type_),
            retryable: core.map(|core| core.retryable),
            cancelled: is_turn_cancellation_error(error, abort_signal),
            media_too_large: is_model_media_too_large_error(&record),
            setup_failure: is_compact_summary_setup_failure(error),
        }
    }

    /// The fields of a runtime result the summary core reads.
    pub fn summary_of(result: &RuntimeModelTextResult) -> CompactSummaryResult {
        CompactSummaryResult {
            text: result.text.clone(),
            finish_reason: result.finish_reason.clone(),
            raw_finish_reason: result
                .provider_metadata
                .as_ref()
                .and_then(|metadata| metadata.get("rawFinishReason"))
                .and_then(Value::as_str)
                .map(str::to_string),
            tool_call_names: result
                .tool_calls
                .iter()
                .flatten()
                .map(|tool_call| tool_call.name.clone())
                .collect(),
            usage: TokenUsageLike::default(),
        }
    }

    /// The `Model` behind the core, with the request object and what the original keeps of
    /// the calls (the result, the thrown error, the stream's partial-output flag).
    struct RuntimeSummaryModel<'a> {
        logger: Option<&'a dyn Logger>,
        model: &'a dyn Model,
        request: &'a RuntimeCompactModelRequest,
        streaming_logical_call_id: String,
        result: Option<RuntimeModelTextResult>,
        error: Option<RuntimeError>,
        saw_delta: bool,
    }

    impl RuntimeSummaryModel<'_> {
        /// `cleanRequest(request)`.
        fn clean_request(&self, messages: &[ModelInputMessage]) -> ModelRequest {
            ModelRequest {
                tool_search_enabled: Some(self.request.tool_search_enabled),
                messages: messages.to_vec(),
                tools: Some(self.request.tools.clone()),
                response_json_schema: None,
                options: Some(ModelOptions {
                    max_output_tokens: Some(self.request.max_output_tokens),
                    ..ModelOptions::default()
                }),
                cancel: self.request.abort_signal.clone(),
            }
        }

        /// `invocationContext(request)` with the request's `modelCall`.
        fn invocation_context(&self, call_cause: CompactCallCause) -> ModelInvocationContext {
            let (call_cause, logical_call_id, previous_logical_call_id) = match call_cause {
                CompactCallCause::Initial => (
                    ModelApiCallCause::Initial,
                    self.streaming_logical_call_id.clone(),
                    None,
                ),
                CompactCallCause::FallbackReplacement => (
                    ModelApiCallCause::FallbackReplacement,
                    random_uuid(),
                    Some(self.streaming_logical_call_id.clone()),
                ),
            };
            ModelInvocationContext {
                metadata: serde_json::to_value(&self.request.metadata)
                    .ok()
                    .and_then(|value| match value {
                        Value::Object(map) => Some(map),
                        _ => None,
                    }),
                model_call: Some(ModelApiCallObservation {
                    attributes: Some(ModelApiCustomAttributes {
                        compaction_outer_attempt: Some(self.request.compaction_outer_attempt),
                        compaction_trigger: Some(
                            self.request.compaction_trigger.as_str().to_string(),
                        ),
                        ..ModelApiCustomAttributes::default()
                    }),
                    operation: Some(ModelApiOperation::ContextCompaction),
                    operation_id: Some(self.request.operation_id.clone()),
                    call_cause: Some(call_cause),
                    logical_call_id: Some(logical_call_id),
                    previous_logical_call_id,
                    ..ModelApiCallObservation::default()
                }),
                status_sink: Some(Arc::clone(&self.request.status_sink)),
                trace_context: Some(self.request.trace_context.clone()),
                preserve_provider_stream_boundaries: Some(
                    self.request.preserve_provider_stream_boundaries,
                ),
                refresh_runtime_headers_before_attempt: self
                    .request
                    .refresh_runtime_headers_before_attempt
                    .clone(),
                ..ModelInvocationContext::default()
            }
        }

        /// `applyCompactSummaryStreamEvent(state, event, input)`.
        fn apply_event(
            &self,
            state: &mut CompactSummaryStreamState,
            event: ModelStreamEvent,
        ) -> Result<(), RuntimeError> {
            match event {
                ModelStreamEvent::Start
                | ModelStreamEvent::ReasoningStart { .. }
                | ModelStreamEvent::ToolInputStart { .. } => {}
                ModelStreamEvent::CompactStreamBoundary(boundary) => {
                    apply_compact_provider_boundary(state, &boundary)?;
                }
                ModelStreamEvent::TextStart { id } => {
                    state.current_text_block_id = Some(id.clone());
                    state.pending_text_by_id.insert(Some(id), String::new());
                }
                ModelStreamEvent::ToolInputEnd { .. } => commit_normalized_content_block(state),
                ModelStreamEvent::TextDelta { id, text } => {
                    state.saw_delta = true;
                    let text_block_id = id.or_else(|| state.current_text_block_id.clone());
                    state
                        .pending_text_by_id
                        .entry(text_block_id)
                        .or_default()
                        .push_str(&text);
                }
                ModelStreamEvent::TextEnd { id } => {
                    let key = Some(id.clone());
                    let text = state
                        .pending_text_by_id
                        .get(&key)
                        .or_else(|| state.pending_text_by_id.get(&None))
                        .cloned()
                        .unwrap_or_default();
                    state.committed_text.push_str(&text);
                    state.pending_text_by_id.remove(&key);
                    state.pending_text_by_id.remove(&None);
                    if state.current_text_block_id.as_deref() == Some(id.as_str()) {
                        state.current_text_block_id = None;
                    }
                    commit_normalized_content_block(state);
                }
                ModelStreamEvent::ReasoningDelta { .. }
                | ModelStreamEvent::ToolInputDelta { .. } => {
                    state.saw_delta = true;
                }
                ModelStreamEvent::ReasoningEnd { .. } => commit_normalized_content_block(state),
                ModelStreamEvent::ToolCall { tool_call } => {
                    commit_normalized_content_block(state);
                    let normalized = normalize_model_tool_calls_for_runtime(
                        Some(std::slice::from_ref(&tool_call)),
                        &ModelToolCallValidationContext {
                            logger: self.logger,
                            model: ModelToolCallValidationModel {
                                provider_id: self.model.provider_id().as_str(),
                                model_id: self.model.model_id().as_str(),
                            },
                            source: "compactStreamText",
                            trace_context: &self.request.trace_context,
                        },
                    )
                    .map_err(|error| RuntimeError::from(*error))?;
                    let Some(tool_call) = normalized.and_then(|calls| calls.into_iter().next())
                    else {
                        return Ok(());
                    };
                    if state.tool_call_ids.contains(&tool_call.id) {
                        return Ok(());
                    }
                    state.tool_call_ids.insert(tool_call.id.clone());
                    state.tool_calls.push(tool_call);
                }
                ModelStreamEvent::Finish {
                    finish_reason,
                    provider_metadata,
                    usage,
                } => {
                    state.finish = Some(CompactSummaryFinish {
                        finish_reason,
                        provider_metadata,
                        usage,
                    });
                }
                ModelStreamEvent::Error { error } => return Err(normalize_stream_error(&error)),
            }
            Ok(())
        }

        /// The streamed request of `runCompactSummaryModelRequest`, folded.
        fn stream(
            &self,
            state: &mut CompactSummaryStreamState,
            messages: &[ModelInputMessage],
            cancel: &CancelToken,
        ) -> Result<RuntimeModelTextResult, RuntimeError> {
            let mut stream = self.model.stream_text(
                &self.clean_request(messages),
                &self.invocation_context(CompactCallCause::Initial),
            )?;
            while let Some(event) = stream.next(cancel)? {
                self.apply_event(state, event)?;
            }
            let Some(finish) = state.finish.as_ref() else {
                return Err(RuntimeError::new(
                    "Compact summary stream ended before finish",
                ));
            };
            if (state.provider_message_protocol_observed && !state.provider_response_started)
                || (!state.committed_content_block && !has_compact_summary_stop_reason(state))
            {
                return Err(RuntimeError::new(
                    "Compact summary stream ended without a complete provider response",
                ));
            }
            // `compactSummaryStreamResult(state, finish)`.
            Ok(RuntimeModelTextResult {
                context_usage_breakdown: None,
                finish_reason: finish.finish_reason.clone(),
                provider_metadata: finish.provider_metadata.clone(),
                reasoning: None,
                text: state.committed_text.clone(),
                tool_calls: (!state.tool_calls.is_empty()).then(|| state.tool_calls.clone()),
                usage: finish.usage,
            })
        }
    }

    impl CompactSummaryModel<ModelInputMessage> for RuntimeSummaryModel<'_> {
        fn stream_text(
            &mut self,
            request: &CompactSummaryModelRequest<ModelInputMessage>,
            cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactStreamFailure> {
            let mut state = CompactSummaryStreamState::default();
            match self.stream(&mut state, &request.messages, cancel) {
                Ok(result) => {
                    let summary = summary_of(&result);
                    self.result = Some(result);
                    Ok(summary)
                }
                Err(error) => {
                    self.saw_delta = state.saw_delta;
                    let projected =
                        compact_request_error(&error, self.request.abort_signal.as_ref());
                    self.error = Some(error);
                    Err(CompactStreamFailure {
                        error: projected,
                        committed_content_block: state.committed_content_block,
                    })
                }
            }
        }

        fn generate_text(
            &mut self,
            request: &CompactSummaryModelRequest<ModelInputMessage>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactRequestError> {
            if let Some(logger) = self.logger {
                let mut context =
                    serde_json::to_value(trace_context_to_log_context(&self.request.trace_context))
                        .unwrap_or(Value::Null);
                if let Value::Object(map) = &mut context {
                    map.insert(
                        "errorMessage".into(),
                        json!(self.error.as_ref().map(RuntimeError::message)),
                    );
                    map.insert(
                        "event".into(),
                        json!("compact.summary.stream_to_non_stream_fallback"),
                    );
                    map.insert(
                        "model".into(),
                        json!(format!(
                            "{}/{}",
                            self.model.provider_id(),
                            self.model.model_id()
                        )),
                    );
                    map.insert("module".into(), json!("core.runtime"));
                    map.insert("observedPartialOutput".into(), json!(self.saw_delta));
                }
                let context: Option<LogContext> = serde_json::from_value(context).ok();
                logger.warn(
                    "Compact summary stream failed; falling back to non-streaming",
                    context.as_ref(),
                );
            }
            match self.model.generate_text(
                &self.clean_request(&request.messages),
                &self.invocation_context(request.call_cause),
            ) {
                Ok(result) => {
                    let result = RuntimeModelTextResult {
                        context_usage_breakdown: None,
                        finish_reason: result.finish_reason,
                        provider_metadata: result.provider_metadata,
                        reasoning: result.reasoning,
                        text: result.text,
                        tool_calls: result.tool_calls,
                        usage: result.usage,
                    };
                    let summary = summary_of(&result);
                    self.result = Some(result);
                    self.error = None;
                    Ok(summary)
                }
                Err(error) => {
                    let error = RuntimeError::from(error);
                    let projected =
                        compact_request_error(&error, self.request.abort_signal.as_ref());
                    self.error = Some(error);
                    Err(projected)
                }
            }
        }
    }

    /// `runCompactSummaryModelRequest({ logger, model, request })`.
    pub fn run_compact_summary_model_request(
        logger: Option<Arc<dyn Logger>>,
        model: &dyn Model,
        request: &RuntimeCompactModelRequest,
    ) -> Result<RuntimeModelTextResult, RuntimeError> {
        let mut summary_model = RuntimeSummaryModel {
            logger: logger.as_deref(),
            model,
            request,
            streaming_logical_call_id: random_uuid(),
            result: None,
            error: None,
            saw_delta: false,
        };
        let core_request = CompactSummaryModelRequest {
            messages: request.messages.clone(),
            max_output_tokens: Some(request.max_output_tokens),
            call_cause: CompactCallCause::Initial,
        };
        let never = CancelToken::new();
        let cancel = request.abort_signal.as_ref().unwrap_or(&never);
        match run_core(&mut summary_model, &core_request, cancel) {
            Ok(_) => summary_model
                .result
                .take()
                .ok_or_else(|| RuntimeError::new("Compact summary request returned no result")),
            Err(projected) => Err(summary_model
                .error
                .take()
                .unwrap_or_else(|| RuntimeError::new(projected.message))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scripted {
        stream: Option<Result<CompactSummaryResult, CompactStreamFailure>>,
        generate: Option<Result<CompactSummaryResult, CompactRequestError>>,
        calls: Vec<CompactCallCause>,
    }

    impl CompactSummaryModel<String> for Scripted {
        fn stream_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactStreamFailure> {
            self.calls.push(request.call_cause);
            self.stream.take().expect("one streamed request")
        }
        fn generate_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactRequestError> {
            self.calls.push(request.call_cause);
            self.generate.take().expect("one fallback request")
        }
    }

    fn answer(text: &str) -> CompactSummaryResult {
        CompactSummaryResult {
            text: text.to_string(),
            finish_reason: "stop".to_string(),
            ..CompactSummaryResult::default()
        }
    }

    fn request() -> CompactSummaryModelRequest<String> {
        CompactSummaryModelRequest {
            messages: vec!["m".to_string()],
            max_output_tokens: Some(20_000),
            call_cause: CompactCallCause::Initial,
        }
    }

    fn failed(error: CompactRequestError, committed: bool) -> CompactStreamFailure {
        CompactStreamFailure {
            error,
            committed_content_block: committed,
        }
    }

    #[test]
    fn a_failed_stream_falls_back_once() {
        let mut model = Scripted {
            stream: Some(Err(failed(
                CompactRequestError::plain("summary endpoint down"),
                false,
            ))),
            generate: Some(Ok(answer("<summary>s</summary>"))),
            calls: Vec::new(),
        };
        let result = run_compact_summary_model_request(&mut model, &request(), &CancelToken::new());
        assert_eq!(
            result.map(|r| r.text).as_deref(),
            Ok("<summary>s</summary>")
        );
        assert_eq!(
            model.calls,
            [
                CompactCallCause::Initial,
                CompactCallCause::FallbackReplacement
            ]
        );
    }

    #[test]
    fn some_stream_failures_do_not_fall_back() {
        let llama = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
        let cases = [
            ("overflow", failed(CompactRequestError::plain(llama), false)),
            ("committed", failed(CompactRequestError::plain("cut"), true)),
            (
                "cancelled",
                failed(
                    CompactRequestError {
                        cancelled: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
            (
                "setup",
                failed(
                    CompactRequestError {
                        setup_failure: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
            (
                "media",
                failed(
                    CompactRequestError {
                        media_too_large: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
        ];
        for (name, failure) in cases {
            let message = failure.error.message.clone();
            let mut model = Scripted {
                stream: Some(Err(failure)),
                generate: None,
                calls: Vec::new(),
            };
            let result =
                run_compact_summary_model_request(&mut model, &request(), &CancelToken::new());
            assert_eq!(result.map_err(|e| e.message), Err(message), "{name}");
            assert_eq!(model.calls, [CompactCallCause::Initial], "{name}");
        }
    }

    /// The probe's `P.overflow`: llama.cpp's message is an overflow, a bare "Bad Request" is
    /// not, a wrapped one is; a finish marker is one, "length" is not.
    #[test]
    fn overflow_recognition_equals_the_probe() {
        let llama = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
        assert!(is_model_context_exceeded_error(
            &CompactRequestError::plain(llama)
        ));
        assert!(!is_model_context_exceeded_error(
            &CompactRequestError::plain("Bad Request")
        ));
        let wrapped = CompactRequestError {
            messages: vec!["wrapper".to_string(), llama.to_string()],
            ..CompactRequestError::plain("wrapper")
        };
        assert!(is_model_context_exceeded_error(&wrapped));
        assert!(!is_model_context_exceeded_marker(Some("length")));
        assert!(is_model_context_exceeded_marker(Some(
            " Model_Context_Window_Exceeded "
        )));
        let typed = CompactRequestError {
            core_type: Some(CoreErrorType::ModelContextExceeded),
            ..CompactRequestError::plain("x")
        };
        assert!(is_model_context_exceeded_error(&typed));
        assert!(is_model_context_exceeded_message("Prompt is too long"));
    }
}

/// The runtime half over a scripted streaming `Model` (built as the end to end turn tests of
/// methods/turn.rs build theirs), pinned by `lanes/t5/compact_summary_stream_probe.ts`.
#[cfg(test)]
mod runtime_tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::compact::index::CompactTrigger;
    use zc_contracts::model::index::{
        ModelId, ModelNetworkStatusEvent, ModelProtocolError, ModelProviderId, ModelStatusSink,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        Model, ModelEvent, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties,
        ModelRequest, ModelResult,
    };
    use zc_rt::CancelToken;
    use zc_shared::model_selection::ModelSelection;

    use super::on_runtime::{RuntimeCompactModelRequest, run_compact_summary_model_request};
    use crate::runtime::agent_runtime::test_support::TestRuntimeModel;

    /// The probe's model: its stream yields the scripted events; every request is recorded as
    /// `{ messages, options }`.
    struct ScriptedModel {
        base: Box<dyn Model>,
        events: Vec<Value>,
        seen: Arc<Mutex<Vec<Value>>>,
    }

    struct ScriptedStream {
        events: std::vec::IntoIter<ModelEvent>,
    }

    impl ModelEventStream for ScriptedStream {
        fn next(
            &mut self,
            _cancel: &CancelToken,
        ) -> Result<Option<ModelEvent>, ModelProtocolError> {
            Ok(self.events.next())
        }
    }

    impl Model for ScriptedModel {
        fn provider_id(&self) -> &ModelProviderId {
            self.base.provider_id()
        }
        fn model_id(&self) -> &ModelId {
            self.base.model_id()
        }
        fn properties(&self) -> &ModelProperties {
            self.base.properties()
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            self.base.option_specs()
        }
        fn options(&self) -> &ModelOptions {
            self.base.options()
        }
        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
            Box::new(ScriptedModel {
                base: self.base.bind(options),
                events: self.events.clone(),
                seen: Arc::clone(&self.seen),
            })
        }
        fn generate_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            self.base.generate_text(request, invocation)
        }
        fn stream_text(
            &self,
            request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            self.seen
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(json!({ "messages": request.messages, "options": request.options }));
            let events = self
                .events
                .iter()
                .map(|event| {
                    serde_json::from_value(event.clone()).expect("a scripted event parses")
                })
                .collect::<Vec<ModelEvent>>();
            Ok(Box::new(ScriptedStream {
                events: events.into_iter(),
            }))
        }
    }

    struct NoStatus;

    impl ModelStatusSink for NoStatus {
        fn publish(&self, _event: &ModelNetworkStatusEvent) {}
    }

    fn scripted(events: Vec<Value>) -> (ScriptedModel, Arc<Mutex<Vec<Value>>>) {
        let selection: ModelSelection =
            serde_json::from_value(json!({ "providerId": "test", "modelId": "summary-model" }))
                .expect("a selection parses");
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            ScriptedModel {
                base: Box::new(TestRuntimeModel::new(&selection)),
                events,
                seen: Arc::clone(&seen),
            },
            seen,
        )
    }

    fn request() -> RuntimeCompactModelRequest {
        RuntimeCompactModelRequest {
            abort_signal: None,
            max_output_tokens: 2000,
            messages: vec![
                serde_json::from_value(
                    json!({ "role": "user", "content": [{ "type": "text", "text": "Summarize." }] }),
                )
                .expect("a message parses"),
            ],
            metadata: Default::default(),
            compaction_outer_attempt: 1,
            compaction_trigger: CompactTrigger::Manual,
            operation_id: "op".to_string(),
            status_sink: Arc::new(NoStatus),
            preserve_provider_stream_boundaries: false,
            trace_context: serde_json::from_value(json!({ "traceId": "trace-1" }))
                .expect("a trace parses"),
            tools: Vec::new(),
            tool_search_enabled: false,
            refresh_runtime_headers_before_attempt: None,
        }
    }

    fn full_stream() -> Vec<Value> {
        vec![
            json!({ "type": "text_start", "id": "txt" }),
            json!({ "type": "text_delta", "id": "txt", "text": "Summary " }),
            json!({ "type": "text_delta", "id": "txt", "text": "of the work." }),
            json!({ "type": "text_end", "id": "txt" }),
            json!({ "type": "finish", "finishReason": "stop",
                    "usage": { "inputTokens": 10, "outputTokens": 5 } }),
        ]
    }

    /// Probe (run 2026-12-09): result `{"finishReason":"stop","text":"Summary of the work.",
    /// "usage":{"inputTokens":10,"outputTokens":5}}`; the model saw the one message and
    /// `options {"maxOutputTokens":2000}`.
    #[test]
    fn a_streamed_summary_folds_into_one_result() {
        let (model, seen) = scripted(full_stream());
        let result = run_compact_summary_model_request(None, &model, &request()).expect("folds");
        assert_eq!(result.finish_reason, "stop");
        assert_eq!(result.text, "Summary of the work.");
        assert_eq!(
            serde_json::to_string(&result.usage).expect("json"),
            r#"{"inputTokens":10,"outputTokens":5}"#
        );
        assert_eq!(result.tool_calls, None);
        assert_eq!(result.provider_metadata, None);
        let seen = seen.lock().unwrap_or_else(|poison| poison.into_inner());
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0]["messages"].to_string(),
            r#"[{"role":"user","content":[{"type":"text","text":"Summarize."}]}]"#
        );
        assert_eq!(seen[0]["options"]["maxOutputTokens"], json!(2000));
    }

    /// Probe (run 2026-12-09): `Compact summary stream ended before finish`.
    #[test]
    fn a_stream_without_finish_fails() {
        let mut events = full_stream();
        events.pop();
        let (model, _) = scripted(events);
        let error = run_compact_summary_model_request(None, &model, &request()).expect_err("fails");
        assert_eq!(
            error.to_string(),
            "Compact summary stream ended before finish"
        );
    }
}
