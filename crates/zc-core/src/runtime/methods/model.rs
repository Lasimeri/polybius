//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model.ts` (520 lines):
//! `runModelTextRequest`, one model request of a turn step (generate or stream), with the
//! media projections, the invocation context and the streaming event queue.
//!
//! Differences, each forced by the port:
//! - `runWithModelInvocationContext(ctx, fn)` is the explicit `invocation` argument of
//!   `Model::generate_text` / `Model::stream_text` (no AsyncLocalStorage, deps.rs C1); the
//!   session type, retry budget and admission are merged in by the handle of
//!   `create_runtime_model`, as in the original.
//! - `modelCall.actorKind` comes from `this.agentTelemetry`, which is not ported (PORTING
//!   section 7): the field is left out.
//! - `options.events` is the caller's shared list (`Arc<Mutex<Vec<SessionEvent>>>`, request
//!   R-T10-5 to lane t5's types.rs, as R-T10-3 for the status sink).
//! - The tool input delta buffers are an insertion-ordered `Vec` (JS `Map` order is visible
//!   in `flushAllToolInputDeltas`).
//!
//! - The media projections take the contracts' `ModelInputMessage` and the options carry the
//!   agent's: the list is converted on the way in, and a projected list keeps each message's
//!   `modelCallWrapper` by index (the original replaces message objects in place).
//! - A rejected model call is the `ModelProtocolError` rethrown as a `RuntimeError::Thrown`
//!   with its name, message, code and context (no `From` impl in lane t5's types.rs).
//! - The streaming event queue holds the runtime strongly: it is upgraded from `weak()`, and
//!   an upgrade that fails (the runtime is being dropped) is an error.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{ModelStreamingKind, ModelStreamingPayload};
use zc_contracts::interfaces::shared::ToolCallId;
use zc_contracts::model::index::{
    ModelEvent, ModelReasoningContentBlock, ModelToolCall, ModelUsage,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::ModelRequest;
use zc_contracts::telemetry::index::{
    ModelApiCallCause, ModelApiCallObservation, ModelApiCustomAttributes, ModelApiOperation,
};
use zc_contracts::tracing::local_turn_preparation::{
    LocalTurnPreparationTrace, PreparationStage, begin_local_turn_preparation,
};
use zc_rt::CancelToken;

use crate::agent::message_history::ModelInputMessage;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{trace_context_to_log_context, trace_log_context};
use crate::runtime::helpers::media_attachment_path::project_messages_with_media_attachment_paths;
use crate::runtime::helpers::media_budget::{
    LogMediaBudgetProjectionOptions, MediaBudgetProjectionOptions, log_media_budget_projection,
    project_messages_for_media_budget,
};
use crate::runtime::helpers::media_capability::{
    LogMediaCapabilityProjectionOptions, log_media_capability_projection,
    project_messages_for_input_format,
};
use crate::runtime::helpers::media_observability::{
    LogModelRequestMediaSummaryInput, log_model_request_media_summary,
};
use crate::runtime::helpers::model_errors::{
    FinalizeSuspiciousEmptyModelResultInput, ModelErrorModel, SuspiciousEmptyDiagnosticsInput,
    build_suspicious_empty_diagnostics, finalize_suspicious_empty_model_result,
    is_context_exceeded_finish_reason, is_suspicious_empty_model_result, normalize_stream_error,
    read_raw_finish_reason,
};
use crate::runtime::helpers::model_tool_call_validation::{
    ModelToolCallValidationContext, ModelToolCallValidationModel,
    normalize_model_tool_calls_for_runtime,
};
use crate::runtime::internal_turn_methods::CreateModelStatusSinkOptions;
use crate::runtime::methods::context::should_stream_model_text;
use crate::runtime::methods::context_usage::contract_message;
use crate::runtime::methods::context_usage::{
    build_context_usage_breakdown_from_snapshot, build_context_usage_snapshot,
    log_context_usage_snapshot,
};
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::model_status::create_model_status_sink;
use crate::runtime::methods::model_streaming_event_queue::{
    CreateModelStreamingEventQueueParams, ModelStreamingEventQueue, SerialModelStreamingEventQueue,
    create_model_streaming_event_queue,
};
use crate::runtime::methods::model_token_limits::{
    ModelRequestTokenLimitLogContextInput, model_request_token_limit_log_context,
};
use crate::runtime::methods::reasoning_stream::{
    GetOrCreateReasoningBlockInput, get_or_create_reasoning_block,
};
use crate::runtime::methods::turn_output_token_continuation::is_output_token_limit_finish_reason;
use crate::runtime::types::{
    RunModelTextRequestOptions, RuntimeError, RuntimeModelStreamSnapshot, RuntimeModelTextResult,
};

const TOOL_INPUT_STREAM_DELTA_FALLBACK_FLUSH_CHARS: usize = 4096;

fn has_tool_input_line_break(value: &str) -> bool {
    value.contains('\n') || value.contains('\r') || value.contains("\\n") || value.contains("\\r")
}

/// The media projection's messages as the agent's: the original replaces message objects
/// in place, so a message keeps its `modelCallWrapper` (no contracts field carries it);
/// the projection is index for index, and the wrappers are copied back by index.
fn agent_messages_from_projection(
    projected: &[zc_contracts::model::index::ModelInputMessage],
    original: &[ModelInputMessage],
) -> Vec<ModelInputMessage> {
    projected
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let mut agent = ModelInputMessage::from(message);
            if let Some(source) = original.get(index) {
                agent.model_call_wrapper = source.model_call_wrapper;
                if let (Some(calls), Some(source_calls)) =
                    (agent.tool_calls.as_mut(), source.tool_calls.as_ref())
                {
                    for (call, source_call) in calls.iter_mut().zip(source_calls) {
                        call.model_call_wrapper = source_call.model_call_wrapper;
                    }
                }
            }
            agent
        })
        .collect()
}

/// The streaming state of one request: the closures of the original over its locals.
struct StreamState<'a> {
    runtime: &'a AgentRuntime,
    options: &'a RunModelTextRequestOptions,
    queue: SerialModelStreamingEventQueue,
    tool_input_delta_buffers: Vec<(ToolCallId, String)>,
}

impl StreamState<'_> {
    fn payload(
        &self,
        kind: ModelStreamingKind,
        delta: String,
        done: bool,
    ) -> ModelStreamingPayload {
        ModelStreamingPayload {
            delta,
            done,
            kind: Some(kind),
            assistant_message_id: Some(self.options.assistant_message_id.clone()),
            part_id: None,
            tool_call_id: None,
            tool_name: None,
            input: None,
            provider_executed: None,
        }
    }

    /// `enqueueStreamingEvent(payload)`.
    fn enqueue_streaming_event(&self, payload: ModelStreamingPayload) -> Result<(), RuntimeError> {
        self.queue.enqueue(payload)?;
        self.queue.maybe_apply_backpressure()
    }

    /// `enqueueStreamingEventAndDrain(payload)`.
    fn enqueue_streaming_event_and_drain(
        &self,
        payload: ModelStreamingPayload,
    ) -> Result<(), RuntimeError> {
        self.queue.enqueue(payload)?;
        self.queue.drain()
    }

    /// `flushToolInputDelta(toolCallId)`.
    fn flush_tool_input_delta(&mut self, tool_call_id: &ToolCallId) -> Result<(), RuntimeError> {
        let Some(index) = self
            .tool_input_delta_buffers
            .iter()
            .position(|(id, _)| id == tool_call_id)
        else {
            return Ok(());
        };
        if self.tool_input_delta_buffers[index].1.is_empty() {
            return Ok(());
        }
        let (_, delta) = self.tool_input_delta_buffers.remove(index);
        if let Some(logger) = self.runtime.lock().logger.clone() {
            logger.debug(
                "Model streaming tool input delta flushed",
                Some(&trace_log_context(
                    &self.options.trace_context,
                    json!({
                        "deltaLength": zc_json::utf16::len(&delta),
                        "event": "model.streaming.tool_input_delta.flush",
                        "module": "core.runtime",
                        "toolCallId": tool_call_id,
                    }),
                )),
            );
        }
        let mut payload = self.payload(ModelStreamingKind::ToolInputDelta, delta, false);
        payload.tool_call_id = Some(tool_call_id.clone());
        self.enqueue_streaming_event(payload)
    }

    /// `flushAllToolInputDeltas()`.
    fn flush_all_tool_input_deltas(&mut self) -> Result<(), RuntimeError> {
        let ids: Vec<ToolCallId> = self
            .tool_input_delta_buffers
            .iter()
            .map(|(id, _)| id.clone())
            .collect();
        for tool_call_id in ids {
            self.flush_tool_input_delta(&tool_call_id)?;
        }
        Ok(())
    }

    /// `appendToolInputDelta(toolCallId, delta)`.
    fn append_tool_input_delta(
        &mut self,
        tool_call_id: ToolCallId,
        delta: &str,
    ) -> Result<(), RuntimeError> {
        if delta.is_empty() {
            return Ok(());
        }
        let next = match self
            .tool_input_delta_buffers
            .iter_mut()
            .find(|(id, _)| *id == tool_call_id)
        {
            Some((_, buffer)) => {
                buffer.push_str(delta);
                buffer.clone()
            }
            None => {
                self.tool_input_delta_buffers
                    .push((tool_call_id.clone(), delta.to_string()));
                delta.to_string()
            }
        };
        if has_tool_input_line_break(&next)
            || zc_json::utf16::len(&next) >= TOOL_INPUT_STREAM_DELTA_FALLBACK_FLUSH_CHARS
        {
            // Why: the line count of Write/Edit depends on content line breaks reaching the
            // UI quickly. A real or JSON-escaped line break flushes at once, and a long
            // single line still flushes, so an argument without line breaks is not
            // buffered until tool_input_end.
            self.flush_tool_input_delta(&tool_call_id)?;
        }
        Ok(())
    }
}

/// `runModelTextRequest(options)`.
pub fn run_model_text_request(
    runtime: &AgentRuntime,
    options: RunModelTextRequestOptions,
) -> Result<RuntimeModelTextResult, RuntimeError> {
    let mut finish_assembly = begin_local_turn_preparation(
        &LocalTurnPreparationTrace {
            query_id: options.trace_context.query_id.clone(),
            session_id: options.trace_context.session_id.clone(),
            turn_id: options.trace_context.turn_id.clone(),
        },
        PreparationStage::RequestAssembly,
        Arc::new(zc_rt::SystemClock::new()),
    );
    let model = Arc::clone(&options.model);
    let provider_id = model.provider_id().to_string();
    let model_id = model.model_id().to_string();
    // The off-peak turn overrides only the parent runtime's default model; a foreground
    // child that rebuilds the request still reads the session configuration, so provider
    // options and capabilities fork from this turn's model. A turn snapshot, when present,
    // is taken whole, never with `??` falling back to the user's model fields.
    let (logger, artifact_store, budget_strategy) = {
        let internal = runtime.lock();
        (
            internal.logger.clone(),
            internal.artifact_store.clone(),
            internal.config.model_context_budget_strategy,
        )
    };
    let incoming_messages: Vec<zc_contracts::model::index::ModelInputMessage> =
        options.messages.iter().map(contract_message).collect();
    let media_path_messages = project_messages_with_media_attachment_paths(
        incoming_messages.clone(),
        artifact_store.as_deref(),
    )?;
    let capability_projection =
        project_messages_for_input_format(media_path_messages, &model.properties().input_format);
    let model_label = format!("{provider_id}/{model_id}");
    log_media_capability_projection(
        logger.as_deref(),
        &options.trace_context,
        &capability_projection,
        LogMediaCapabilityProjectionOptions {
            event: "model.request.media_capability_projection",
            message: "Model request media capability projection",
            model: &model_label,
        },
    );
    let media_projection = project_messages_for_media_budget(
        capability_projection.messages,
        &MediaBudgetProjectionOptions {
            latest_real_user_message_index: options
                .latest_real_user_message_index
                .map(|index| index as i64),
            max_media_bytes: None,
            preserve_latest_user_media: None,
        },
    )
    .map_err(|error| RuntimeError::from(*error))?;
    log_media_budget_projection(
        logger.as_deref(),
        &options.trace_context,
        &media_projection,
        LogMediaBudgetProjectionOptions {
            event: "model.request.media_projection",
            message: "Model request media budget projection",
        },
    );
    let projected_options = if media_projection.messages == incoming_messages {
        options
    } else {
        RunModelTextRequestOptions {
            messages: agent_messages_from_projection(&media_projection.messages, &options.messages),
            ..options
        }
    };
    // The provider sees the projected list; equal lists make it the incoming one.
    let provider_messages = media_projection.messages.clone();
    log_model_request_media_summary(
        logger.as_deref(),
        &projected_options.trace_context,
        LogModelRequestMediaSummaryInput {
            incoming_messages: &incoming_messages,
            media_projection: &media_projection,
            provider_messages: &provider_messages,
        },
    );
    // A normal request passes the model's effective budget, Compact passes the summary
    // task's min(effective, 20K); the adapter maps provider compatibility only and adds
    // no global cap of its own.
    let model_invocation_context = ModelInvocationContext {
        metadata: serde_json::to_value(trace_context_to_log_context(
            &projected_options.trace_context,
        ))
        .ok()
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        }),
        // The session type, retry budget and admission port are bound on the handle by
        // createRuntimeModel: the turn step and the tools' model calls share one source.
        model_call: Some(ModelApiCallObservation {
            // A normal agent step used to be inferred in the adapter from
            // metadata.querySource; a renamed or missing field recorded it as
            // tool_internal_model_call. The runtime owns the execution meaning and declares
            // it at the request boundary; the old mapping is only a fallback.
            operation: Some(ModelApiOperation::AgentStep),
            actor_kind: None,
            operation_id: projected_options.trace_context.span_id.clone(),
            logical_call_id: None,
            call_cause: projected_options
                .stream_recovery
                .as_ref()
                .map(|_| ModelApiCallCause::Recovery),
            attributes: projected_options.stream_recovery.as_ref().map(|recovery| {
                ModelApiCustomAttributes {
                    stream_recovery_number: Some(recovery.retry_number),
                    ..ModelApiCustomAttributes::default()
                }
            }),
            ..ModelApiCallObservation::default()
        }),
        status_sink: Some(create_model_status_sink(
            runtime,
            &projected_options.trace_context,
            &projected_options.events,
            Some(CreateModelStatusSinkOptions {
                persist: None,
                on_status: projected_options.on_model_network_status.clone(),
                stream_recovery: projected_options.stream_recovery.clone(),
            }),
        )),
        trace_context: Some(projected_options.trace_context.clone()),
        refresh_runtime_headers_before_attempt: create_refresh_runtime_headers_before_model_attempt(
            runtime,
            CreateRefreshRuntimeHeadersInput {
                abort_signal: projected_options.abort_signal.clone(),
                model: model.as_ref(),
                trace_context: projected_options.trace_context.clone(),
            },
        ),
        // After SSE output, core recovery sends a new request that the adapter sees as
        // attempt=1; the recovery number travels along so the idle timeout grows from
        // the first request's window.
        stream_idle_timeout_retry_number: projected_options
            .stream_recovery
            .as_ref()
            .map(|recovery| recovery.retry_number),
        stream_recovery: projected_options.stream_recovery.clone(),
        ..ModelInvocationContext::default()
    };
    let model_request = ModelRequest {
        tool_search_enabled: projected_options.tool_search_enabled,
        messages: provider_messages,
        tools: Some(projected_options.tools.clone()),
        response_json_schema: None,
        options: projected_options
            .max_output_tokens
            .map(
                |max_output_tokens| zc_contracts::model::model::ModelOptions {
                    max_output_tokens: Some(max_output_tokens as i64),
                    ..zc_contracts::model::model::ModelOptions::default()
                },
            ),
        cancel: projected_options.abort_signal.clone(),
    };

    if let Some(logger) = &logger {
        logger.debug(
            "Model request token limits",
            Some(&model_request_token_limit_log_context(
                &ModelRequestTokenLimitLogContextInput {
                    context_window: Some(model.properties().context_window as f64),
                    max_output_tokens: projected_options
                        .max_output_tokens
                        .map(|value| value as f64),
                    model_context_budget_strategy: budget_strategy,
                    trace_context: projected_options.trace_context.clone(),
                },
            )),
        );
    }
    let context_usage_snapshot = build_context_usage_snapshot(runtime, &projected_options);
    let context_usage_breakdown =
        build_context_usage_breakdown_from_snapshot(runtime, &context_usage_snapshot);
    log_context_usage_snapshot(runtime, &projected_options, Some(&context_usage_snapshot));

    let validation_model = ModelToolCallValidationModel {
        provider_id: &provider_id,
        model_id: &model_id,
    };
    if !should_stream_model_text(runtime) {
        let result = model
            .generate_text(&model_request, &model_invocation_context)
            .map_err(RuntimeError::from)?;
        let normalized_tool_calls = normalize_model_tool_calls_for_runtime(
            result.tool_calls.as_deref(),
            &ModelToolCallValidationContext {
                logger: logger.as_deref(),
                model: validation_model,
                source: "generateText",
                trace_context: &projected_options.trace_context,
            },
        )
        .map_err(|error| RuntimeError::from(*error))?;
        return Ok(RuntimeModelTextResult {
            context_usage_breakdown: (!context_usage_breakdown.is_empty())
                .then_some(context_usage_breakdown),
            finish_reason: result.finish_reason,
            provider_metadata: result.provider_metadata,
            reasoning: result.reasoning,
            text: result.text,
            tool_calls: normalized_tool_calls,
            usage: result.usage,
        });
    }

    let options = projected_options;
    let mut text = String::new();
    let mut finish_reason = "unknown".to_string();
    let mut usage = ModelUsage::default();
    let mut provider_metadata: Option<Map<String, Value>> = None;
    let mut reasoning: Vec<ModelReasoningContentBlock> = Vec::new();
    let mut reasoning_by_id: Vec<(String, usize)> = Vec::new();
    let mut tool_calls: Vec<ModelToolCall> = Vec::new();
    let mut tool_call_ids: Vec<String> = Vec::new();
    let publish_stream_snapshot = |reasoning: &[ModelReasoningContentBlock], text: &str| {
        if let Some(on_stream_snapshot) = &options.on_stream_snapshot {
            on_stream_snapshot(&RuntimeModelStreamSnapshot {
                reasoning: reasoning.to_vec(),
                text: text.to_string(),
            });
        }
    };
    let queue = create_model_streaming_event_queue(CreateModelStreamingEventQueueParams {
        events: Arc::clone(&options.events),
        high_water_mark: None,
        runtime: runtime
            .weak()
            .upgrade()
            .ok_or_else(|| RuntimeError::new("runModelTextRequest: the runtime is gone"))?,
        trace_context: options.trace_context.clone(),
    });
    let mut state = StreamState {
        runtime,
        options: &options,
        queue,
        tool_input_delta_buffers: Vec::new(),
    };

    let mut model_stream = model
        .stream_text(&model_request, &model_invocation_context)
        .map_err(RuntimeError::from)?;
    finish_assembly.end(None);
    let never = CancelToken::new();
    let cancel = options.abort_signal.as_ref().unwrap_or(&never);
    let streamed: Result<(), RuntimeError> = (|| {
        while let Some(event) = model_stream.next(cancel).map_err(RuntimeError::from)? {
            match event {
                ModelEvent::Start => {
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::Start,
                        String::new(),
                        false,
                    ))?;
                }
                ModelEvent::TextStart { .. } => {
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::TextStart,
                        String::new(),
                        false,
                    ))?;
                }
                ModelEvent::TextDelta { text: delta, .. } => {
                    text.push_str(&delta);
                    if let Some(on_stream_text_delta) = &options.on_stream_text_delta {
                        on_stream_text_delta(&delta);
                    }
                    publish_stream_snapshot(&reasoning, &text);
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::TextDelta,
                        delta,
                        false,
                    ))?;
                }
                ModelEvent::TextEnd { .. } => {
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::TextEnd,
                        String::new(),
                        false,
                    ))?;
                }
                ModelEvent::ReasoningStart {
                    id,
                    provider_metadata: event_provider_metadata,
                } => {
                    let block = get_or_create_reasoning_block(GetOrCreateReasoningBlockInput {
                        id: Some(&id),
                        provider_metadata: event_provider_metadata.clone(),
                        reasoning: &mut reasoning,
                        reasoning_by_id: &mut reasoning_by_id,
                    });
                    if let Some(event_provider_metadata) = event_provider_metadata {
                        block.provider_options = Some(event_provider_metadata);
                    }
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::ReasoningStart,
                        String::new(),
                        false,
                    ))?;
                }
                ModelEvent::ReasoningDelta {
                    id,
                    text: delta,
                    provider_metadata: event_provider_metadata,
                } => {
                    let block = get_or_create_reasoning_block(GetOrCreateReasoningBlockInput {
                        id: id.as_deref(),
                        provider_metadata: event_provider_metadata.clone(),
                        reasoning: &mut reasoning,
                        reasoning_by_id: &mut reasoning_by_id,
                    });
                    block.text.push_str(&delta);
                    if let Some(event_provider_metadata) = event_provider_metadata {
                        block.provider_options = Some(event_provider_metadata);
                    }
                    if let Some(on_stream_reasoning_delta) = &options.on_stream_reasoning_delta {
                        on_stream_reasoning_delta(&delta);
                    }
                    publish_stream_snapshot(&reasoning, &text);
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::ReasoningDelta,
                        delta,
                        false,
                    ))?;
                }
                ModelEvent::ReasoningEnd {
                    id,
                    provider_metadata: event_provider_metadata,
                } => {
                    if let Some(position) = reasoning_by_id.iter().position(|(key, _)| *key == id) {
                        if let Some(event_provider_metadata) = event_provider_metadata {
                            let index = reasoning_by_id[position].1;
                            reasoning[index].provider_options = Some(event_provider_metadata);
                        }
                        reasoning_by_id.remove(position);
                    }
                    state.enqueue_streaming_event(state.payload(
                        ModelStreamingKind::ReasoningEnd,
                        String::new(),
                        false,
                    ))?;
                }
                // The raw argument stream keeps its wrapper; the target identity comes from
                // the common admission and reaches the display through the tool events. The
                // execution target is never guessed from argument deltas, and the model
                // stream and tool scheduling are not reordered for display identity.
                ModelEvent::ToolInputStart {
                    id,
                    tool_name,
                    provider_executed,
                } => {
                    let tool_call_id = ToolCallId::from(id);
                    state
                        .tool_input_delta_buffers
                        .retain(|(key, _)| *key != tool_call_id);
                    if let Some(logger) = &logger {
                        logger.debug(
                            "Model streaming tool input started",
                            Some(&trace_log_context(
                                &options.trace_context,
                                json!({
                                    "event": "model.streaming.tool_input_start",
                                    "module": "core.runtime",
                                    "providerExecuted": provider_executed,
                                    "toolCallId": tool_call_id,
                                    "toolName": tool_name,
                                }),
                            )),
                        );
                    }
                    let mut payload =
                        state.payload(ModelStreamingKind::ToolInputStart, String::new(), false);
                    payload.provider_executed = provider_executed;
                    payload.tool_call_id = Some(tool_call_id);
                    payload.tool_name = Some(tool_name);
                    state.enqueue_streaming_event(payload)?;
                }
                ModelEvent::ToolInputDelta { id, delta } => {
                    state.append_tool_input_delta(ToolCallId::from(id), &delta)?;
                }
                ModelEvent::ToolInputEnd { id } => {
                    let tool_call_id = ToolCallId::from(id);
                    state.flush_tool_input_delta(&tool_call_id)?;
                    if let Some(logger) = &logger {
                        logger.debug(
                            "Model streaming tool input ended",
                            Some(&trace_log_context(
                                &options.trace_context,
                                json!({
                                    "event": "model.streaming.tool_input_end",
                                    "module": "core.runtime",
                                    "toolCallId": tool_call_id,
                                }),
                            )),
                        );
                    }
                    let mut payload =
                        state.payload(ModelStreamingKind::ToolInputEnd, String::new(), false);
                    payload.tool_call_id = Some(tool_call_id);
                    state.enqueue_streaming_event(payload)?;
                }
                ModelEvent::ToolCall { tool_call } => {
                    let normalized = normalize_model_tool_calls_for_runtime(
                        Some(std::slice::from_ref(&tool_call)),
                        &ModelToolCallValidationContext {
                            logger: logger.as_deref(),
                            model: ModelToolCallValidationModel {
                                provider_id: &provider_id,
                                model_id: &model_id,
                            },
                            source: "streamText",
                            trace_context: &options.trace_context,
                        },
                    )
                    .map_err(|error| RuntimeError::from(*error))?;
                    let Some(tool_call) = normalized.and_then(|calls| calls.into_iter().next())
                    else {
                        continue;
                    };
                    let tool_call_id = ToolCallId::from(tool_call.id.clone());
                    state.flush_tool_input_delta(&tool_call_id)?;
                    if tool_call_ids.contains(&tool_call.id) {
                        // Defence: protocol compatibility or a custom adapter path may
                        // deliver the final tool_call of one id twice; the runtime dedupes
                        // by id so one response never executes it twice.
                        continue;
                    }
                    tool_call_ids.push(tool_call.id.clone());
                    tool_calls.push(tool_call.clone());
                    if let Some(logger) = &logger {
                        let input_keys: Vec<String> = match &tool_call.input {
                            Value::Object(map) => zc_json::stringify::js_entries(map)
                                .into_iter()
                                .map(|(key, _)| key.to_string())
                                .collect(),
                            _ => Vec::new(),
                        };
                        logger.debug(
                            "Model streaming tool call completed",
                            Some(&trace_log_context(
                                &options.trace_context,
                                json!({
                                    "event": "model.streaming.tool_call",
                                    "inputKeys": input_keys,
                                    "module": "core.runtime",
                                    "toolCallId": tool_call.id,
                                    "toolName": tool_call.name,
                                }),
                            )),
                        );
                    }
                    let mut payload =
                        state.payload(ModelStreamingKind::ToolCall, String::new(), false);
                    payload.input = Some(tool_call.input.clone());
                    payload.tool_call_id = Some(tool_call_id);
                    payload.tool_name = Some(tool_call.name.clone());
                    state.enqueue_streaming_event_and_drain(payload)?;
                    if let Some(on_stream_tool_call) = &options.on_stream_tool_call {
                        on_stream_tool_call(&tool_call);
                    }
                }
                ModelEvent::Finish {
                    finish_reason: event_finish_reason,
                    provider_metadata: event_provider_metadata,
                    usage: event_usage,
                } => {
                    finish_reason = event_finish_reason;
                    usage = event_usage;
                    provider_metadata = event_provider_metadata;
                    state.flush_all_tool_input_deltas()?;
                    state.enqueue_streaming_event_and_drain(state.payload(
                        ModelStreamingKind::Finish,
                        String::new(),
                        true,
                    ))?;
                }
                ModelEvent::Error { error } => {
                    state.flush_all_tool_input_deltas()?;
                    state.enqueue_streaming_event_and_drain(state.payload(
                        ModelStreamingKind::Error,
                        String::new(),
                        true,
                    ))?;
                    // The AI SDK's error chunk is often the plain object of a
                    // ProviderBusinessError (such as 3007); JSON.stringify alone would lose
                    // providerCode and the UI would see only the generic stream failure.
                    return Err(normalize_stream_error(&error));
                }
                ModelEvent::CompactStreamBoundary(_) => {}
            }
        }
        Ok(())
    })();
    if let Err(error) = streamed {
        state.queue.drain()?;
        return Err(error);
    }
    state.queue.drain()?;
    drop(state);

    let raw_finish_reason = read_raw_finish_reason(provider_metadata.as_ref());
    let output_token_limit =
        is_output_token_limit_finish_reason(Some(&finish_reason), raw_finish_reason.as_deref());
    let context_exceeded = tool_calls.is_empty()
        && !output_token_limit
        && is_context_exceeded_finish_reason(Some(&finish_reason), raw_finish_reason.as_deref());
    if context_exceeded && let Some(logger) = &logger {
        // Throwing HTTP 200 + finish metadata as a stream error here would let the generic
        // stream recovery take it first and bypass the turn's Reactive Compact. The raw
        // result is kept and the turn handles the overflow.
        logger.warn(
            "Model stream ended with provider context overflow",
            Some(&trace_log_context(
                &options.trace_context,
                json!({
                    "event": "model.runtime.stream.context_exceeded",
                    "finishReason": finish_reason,
                    "module": "core.runtime",
                    "modelProviderId": provider_id,
                    "modelId": model_id,
                    "rawFinishReason": raw_finish_reason,
                    "textLength": zc_json::utf16::len(&text),
                    "toolCallCount": tool_calls.len(),
                }),
            )),
        );
    }

    // A stream that ends with finishReason=unknown after only start/prelude would be
    // recorded as a suspicious empty in turn-model-step; providerMetadata and the empty
    // completion are scanned once more before the result returns.
    if !context_exceeded
        && !output_token_limit
        && is_suspicious_empty_model_result(
            Some(&finish_reason),
            zc_json::utf16::len(&text) as i64,
            tool_calls.len() as i64,
            Some(&usage),
        )
    {
        // zcode-plan often answers HTTP 200 with an empty SSE: the finish and
        // providerMetadata summary is logged before the throw, so more than the UI's
        // generic text is visible.
        if let Some(logger) = &logger {
            let mut fields = Map::new();
            fields.insert(
                "event".to_string(),
                json!("model.runtime.stream.suspicious_empty"),
            );
            fields.insert("module".to_string(), json!("core.runtime"));
            fields.insert("modelProviderId".to_string(), json!(provider_id));
            fields.insert("modelId".to_string(), json!(model_id));
            fields.insert("textLength".to_string(), json!(zc_json::utf16::len(&text)));
            fields.insert("toolCallCount".to_string(), json!(tool_calls.len()));
            fields.extend(build_suspicious_empty_diagnostics(
                SuspiciousEmptyDiagnosticsInput {
                    finish_reason: Some(&finish_reason),
                    provider_metadata: provider_metadata.as_ref(),
                    raw_finish_reason: raw_finish_reason.as_deref(),
                    outbound_header_keys: None,
                    rest: None,
                },
            ));
            logger.warn(
                "Model stream ended with suspicious empty completion",
                Some(&trace_log_context(
                    &options.trace_context,
                    Value::Object(fields),
                )),
            );
        }
        return Err(RuntimeError::from(finalize_suspicious_empty_model_result(
            FinalizeSuspiciousEmptyModelResultInput {
                finish_reason: Some(&finish_reason),
                model: ModelErrorModel {
                    model_id: &model_id,
                    provider_id: &provider_id,
                },
                provider_metadata: provider_metadata.as_ref(),
                raw_finish_reason: raw_finish_reason.as_deref(),
            },
        )));
    }

    Ok(RuntimeModelTextResult {
        context_usage_breakdown: (!context_usage_breakdown.is_empty())
            .then_some(context_usage_breakdown),
        finish_reason,
        provider_metadata,
        reasoning: (!reasoning.is_empty()).then_some(reasoning),
        text,
        tool_calls: (!tool_calls.is_empty()).then_some(tool_calls),
        usage,
    })
}
