//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-model-step.ts` (884 lines):
//! `runModelBackedTurnStep`, one model step of a regular turn: the assistant message, the
//! model request with its streaming tool coordinator, the failure ladder (selection fallback,
//! stream recovery, off-peak takeover, Start Plan admission retry, cancellation, reactive
//! compact) and, on success, the parts, the ModelComplete event, the output-token continuation
//! and the tool calls of the step. Compiles (run 8), except the items gated in place below.
//!
//! Differences, each forced by the port:
//! - `this.agentTelemetry.step(...)` is not ported (PORTING.md section 7, telemetry):
//!   `run_model_backed_turn_step` keeps the original's try/catch shape and the classification of
//!   the result (`step_finish_reason_of`), without a telemetry sink.
//! - No trait method declares `runModelBackedTurnStep`; the free function takes the runtime,
//!   the loop state and `RunModelBackedTurnStepOptions` (the original's options object).
//! - `state.events` is lent to the model request as the streaming tool coordinator's shared list
//!   (`lend_events`, request R-T10-5) and taken back after it (`reclaim_events`), success or
//!   failure; events of stream threads that arrive later are taken back by the coordinator.
//! - The stream callbacks write into shared cells (`Arc<Mutex<_>>`) that the step reads after the
//!   request returns, as the original's closures write into its `let` bindings.
//! - The Han script test of `buildAutomationCreateLimitFallback` is the original's
//!   `/\p{Script=Han}/u` through `zc_regex` (`has_han_script`; run 5 replaced a hand-written
//!   range table), pinned by lanes/t10/streaming_recovery_regex_probe.ts.
//!
//! - `extractToolCallsFromResult(result)` reads the flat `toolCalls` of the result; the port
//!   hands it `{ toolCalls }` (`result_value_of`), the only key of `RuntimeModelTextResult` the
//!   extractor reads.
//! - The selection fallback's `settleForModelFallback` closure takes the loop state as its first
//!   argument (the fallback holds it and passes it at the original's point; R-T10-11 done).

pub use step::{build_automation_create_limit_fallback, run_model_backed_turn_step};
pub use types::*;

/// Group 1: the step result, the options object and the result classification.
mod types {
    use zc_contracts::model::index::ModelToolContract;
    use zc_contracts::tools::tool_search::ToolSearchExecutionContext;

    use crate::agent::message_history::{ModelInputMessage as ModelMessage, RuntimeMessageEntry};
    use crate::runtime::types::DrainedPendingInputDiagnostics;

    /// `type ModelStepResult = "continue" | "output_continuation" | "break"`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ModelStepResult {
        /// `"continue"`.
        Continue,
        /// `"output_continuation"`.
        OutputContinuation,
        /// `"break"`.
        Break,
    }

    /// The options object of `runModelBackedTurnStep`.
    pub struct RunModelBackedTurnStepOptions {
        /// `drainedSteerForNextRequest?`.
        pub drained_steer_for_next_request: Option<DrainedPendingInputDiagnostics>,
        /// `latestRealUserMessageIndex?`.
        pub latest_real_user_message_index: Option<usize>,
        /// `messages`.
        pub messages: Vec<ModelMessage>,
        /// `sourceEntries`.
        pub source_entries: Vec<Option<RuntimeMessageEntry>>,
        /// `recordedMessages`.
        pub recorded_messages: Vec<ModelMessage>,
        /// `requestEntries`.
        pub request_entries: Vec<RuntimeMessageEntry>,
        /// `tools`.
        pub tools: Vec<ModelToolContract>,
        /// `toolSearch?`.
        pub tool_search: Option<ToolSearchExecutionContext>,
    }

    /// The step-telemetry finish reason the original derives from a step result
    /// (`stepTelemetry.finishCompleted(...)`); kept for the classification, the sink is not
    /// ported.
    pub fn step_finish_reason_of(result: ModelStepResult) -> &'static str {
        match result {
            ModelStepResult::OutputContinuation => "model_completed",
            ModelStepResult::Continue => "tool_requested",
            ModelStepResult::Break => "turn_completed",
        }
    }
}

mod step {
    use super::types::*;
    use std::sync::{Arc, Mutex};

    use serde_json::{Map, Value, json};
    use zc_contracts::errors::index::{
        CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
    };
    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::shared::{MessageId, create_message_id, create_part_id};
    use zc_contracts::logging::logger::LogContext;
    use zc_contracts::model::index::{ModelNetworkStatusEvent, ModelToolCall};
    use zc_contracts::model::model::Model;
    use zc_contracts::tools::tool_search::ResolvedToolSearchMode;
    use zc_contracts::tracing::local_turn_preparation::{
        LocalTurnPreparationTrace, PreparationStage, begin_local_turn_preparation,
    };
    use zc_contracts::tracing::tracer::{
        CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
    };
    use zc_rt::{Clock, SystemClock};

    use crate::agent::message_history::{
        MessageModelIdentity, RuntimeMessageEntry, ToolCallInput, create_runtime_assistant_entry,
    };
    use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::{get_model_usage_total_tokens, trace_log_context};
    use crate::runtime::helpers::index::{
        ModelContextExceededFinishErrorInput, build_turn_file_change_summary,
        create_model_context_exceeded_finish_error, is_context_exceeded_finish_reason,
        is_suspicious_empty_model_result, is_turn_cancellation_error, object_keys,
        project_execution_error_payload, read_raw_finish_reason, throw_if_turn_aborted,
    };
    use crate::runtime::helpers::model_errors::{
        FinalizeSuspiciousEmptyModelResultInput, ModelErrorModel,
        finalize_suspicious_empty_model_result,
    };
    use crate::runtime::helpers::turn_errors::error_record;
    use crate::runtime::internal_methods::ModelRequestSteeringContextOptions;
    use crate::runtime::internal_turn_methods::{
        AssistantMessageUpdate, AssistantMessageUpdateError,
    };
    use crate::runtime::methods::cancelled_stream_persistence::{
        PersistCancelledStreamSnapshotOptions, persist_cancelled_stream_snapshot,
    };
    use crate::runtime::methods::compact::estimate_current_model_input_tokens;
    use crate::runtime::methods::context::extract_tool_calls_from_result;
    use crate::runtime::methods::context_usage::{
        contract_message, log_model_request_steering_context,
    };
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::methods::message_persistence::{persist_assistant_message, persist_part};
    use crate::runtime::methods::model::run_model_text_request;
    use crate::runtime::methods::model_token_limits::{
        ResolveModelStepMaxOutputTokensInput, ResolveNormalRequestMaxOutputTokensInput,
        resolve_model_step_max_output_tokens, resolve_normal_request_max_output_tokens,
    };
    use crate::runtime::methods::streaming_recovery::{
        EmitStreamRecoveryOptions, StartPlanBusyAdmissionRetryDelayInput,
        StreamRecoveryRetryDetails, begin_start_plan_busy_admission_retry_attempt,
        create_start_plan_busy_auto_retry_exhausted_error, emit_stream_recovery_retry_events,
        emit_stream_recovery_started, get_start_plan_busy_admission_retry_delay_ms,
        is_start_plan_busy_stream_recovery_failure,
    };
    use crate::runtime::methods::streaming_tool_coordinator::{
        AbandonReason, CreateStreamingToolCoordinatorOptions, RecoverFromModelFailureOptions,
        StreamingToolCoordinator, create_streaming_tool_coordinator,
    };
    use crate::runtime::methods::turn_execution_fallback::{
        ApplyExecutionSelectionFallbackInput, MatchExecutionSelectionFallbackInput,
        apply_execution_selection_fallback, match_execution_selection_fallback,
    };
    use crate::runtime::methods::turn_loop_state::{
        RegularTurnLoopState, record_model_history_round,
    };
    use crate::runtime::methods::turn_model_step_usage::{
        ModelUsageStatus, RecordMainTurnModelUsageOptions, query_source_for_task,
        record_main_turn_cache_hit_usage, record_main_turn_model_usage,
    };
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::{
        append_output_token_continuation, commit_assistant_to_turn_request,
        commit_turn_request_entries, complete_output_token_recovery,
        has_assistant_reasoning_content,
    };
    use crate::runtime::methods::turn_output_token_continuation::{
        OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE, OutputTokenContinuationDecision,
        classify_output_token_continuation,
    };
    use crate::runtime::methods::turn_stop::{
        FinishModelStepWithoutToolCallsOptions, ModelStepStopOutcome,
        PersistCompletedAssistantStepOptions, PersistOutputTokenLimitErrorCarrierOptions,
        capture_assistant_persistence_anchor, finish_model_step_without_tool_calls,
        persist_completed_assistant_step, persist_output_token_limit_error_carrier,
    };
    use crate::runtime::methods::turn_tools::{
        ExecuteToolCallsForModelStepOptions, execute_tool_calls_for_model_step,
    };
    use crate::runtime::types::{
        RunModelTextRequestOptions, RuntimeError, RuntimeModelStreamSnapshot,
        RuntimeModelTextResult,
    };

    /// `runModelBackedTurnStep(state, options)`.
    pub fn run_model_backed_turn_step(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: RunModelBackedTurnStepOptions,
    ) -> Result<ModelStepResult, RuntimeError> {
        let assistant_message_id = create_message_id(None);
        match run_model_backed_turn_step_impl(runtime, state, options, assistant_message_id) {
            Ok(result) => {
                let _finish_reason = step_finish_reason_of(result);
                Ok(result)
            }
            Err(error) => {
                // finishCancelled("abort_signal") / finishFailed("unhandled", ...): no sink.
                let _cancelled = is_turn_cancellation_error(&error, Some(&state.turn_abort_signal));
                Err(error)
            }
        }
    }

    /// `iteration: toolCallCount === 0 ? 0 : Math.ceil(toolCallCount / 10)`.
    fn iteration_of(tool_call_count: i64) -> i64 {
        if tool_call_count == 0 {
            0
        } else {
            (tool_call_count + 9).div_euclid(10)
        }
    }

    fn now_ms() -> i64 {
        SystemClock::new().wall_ms()
    }

    /// A thrown `CoreError` (turn machine transition, abort check). Takes the box the callees
    /// return, so it is the `map_err` argument itself.
    #[allow(clippy::boxed_local)]
    fn core_error(error: Box<CoreError>) -> RuntimeError {
        RuntimeError::from(*error)
    }

    /// A log context of plain fields (no trace ids).
    fn plain_context(fields: Value) -> LogContext {
        serde_json::from_value(fields).unwrap_or_default()
    }

    /// A part object of this file that does not deserialize into `MessagePart`.
    fn part_error(error: serde_json::Error) -> RuntimeError {
        RuntimeError::new(error.to_string())
    }

    /// `state.turnMachine = new TurnMachineImpl(state.turnMachine.receiveModelResponse(text))`.
    fn receive_model_response(
        state: &mut RegularTurnLoopState,
        text: &str,
    ) -> Result<(), RuntimeError> {
        let received = state
            .turn_machine
            .receive_model_response(text)
            .map_err(core_error)?;
        state.turn_machine = TurnMachineImpl::new(received);
        Ok(())
    }

    /// `state.turnMachine = new TurnMachineImpl(state.turnMachine.aggregateResults())`.
    fn aggregate_results(state: &mut RegularTurnLoopState) -> Result<(), RuntimeError> {
        let aggregated = state.turn_machine.aggregate_results().map_err(core_error)?;
        state.turn_machine = TurnMachineImpl::new(aggregated);
        Ok(())
    }

    /// The original passes the provider result object to `extractToolCallsFromResult`; of
    /// `RuntimeModelTextResult` the extractor reads only the flat `toolCalls` (the result has
    /// no `responses` and no `finishReasons`).
    fn result_value_of(result: &RuntimeModelTextResult) -> Value {
        json!({ "toolCalls": result.tool_calls })
    }

    /// A model call as the history's `ToolCallInput` (no wrapper on a model call).
    fn tool_call_input_of(call: &ModelToolCall) -> ToolCallInput {
        ToolCallInput {
            model_call_wrapper: None,
            id: call.id.clone(),
            name: call.name.clone(),
            input: call.input.clone(),
        }
    }

    /// The shared cells the stream callbacks write (`latestStreamSnapshot`,
    /// `latestModelRequestId`, `latestFailedModelRequestId`).
    struct StreamCells {
        latest_stream_snapshot: RuntimeModelStreamSnapshot,
        latest_model_request_id: Option<String>,
        latest_failed_model_request_id: Option<String>,
    }

    impl StreamCells {
        /// `let latestStreamSnapshot = { text: "", reasoning: [] }` and two unset ids.
        fn new() -> StreamCells {
            StreamCells {
                latest_stream_snapshot: RuntimeModelStreamSnapshot {
                    reasoning: Vec::new(),
                    text: String::new(),
                },
                latest_model_request_id: None,
                latest_failed_model_request_id: None,
            }
        }
    }

    fn run_model_backed_turn_step_impl(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: RunModelBackedTurnStepOptions,
        assistant_message_id: MessageId,
    ) -> Result<ModelStepResult, RuntimeError> {
        let model: Arc<dyn Model> = Arc::clone(&state.model);
        let model_step_index = state.model_step_count;
        let model_started_at = now_ms();
        let assistant_created_at = model_started_at;
        let assistant_persistence_anchor = capture_assistant_persistence_anchor(runtime);
        let (query_source, model_context_budget_strategy, session_id) = {
            let internal = runtime.lock();
            (
                query_source_for_task(
                    internal
                        .config
                        .task_type
                        .map(|task_type| task_type.as_str()),
                ),
                internal.config.model_context_budget_strategy,
                internal.session_id.clone(),
            )
        };
        let execution_provider_id = model.provider_id().to_string();
        let execution_model_id = model.model_id().to_string();
        // The request budget is decided explicitly by the agent execution chain. A normal turn
        // fills the model's declared limit; the ModelFactory no longer disguises this request
        // parameter as long-lived ModelSelection / active model state.
        let execution_max_output_tokens = model.option_specs().max_output_tokens.max;
        let execution_context_window = model.properties().context_window;
        let mut attributes = Map::new();
        attributes.insert("providerId".into(), json!(execution_provider_id));
        attributes.insert("modelId".into(), json!(execution_model_id));
        attributes.insert(
            "iteration".into(),
            json!(iteration_of(state.tool_call_count)),
        );
        attributes.insert("querySource".into(), json!(query_source));
        let model_trace_context = create_child_trace_context(
            &state.turn_trace_context,
            CreateChildTraceContextOptions {
                attributes: Some(attributes),
                ..Default::default()
            },
        );

        log_model_request_steering_context(
            runtime,
            ModelRequestSteeringContextOptions {
                active_turn: state.active_turn.as_ref(),
                drained: options.drained_steer_for_next_request.as_ref(),
                messages: &options.messages,
                model_step_count: usize::try_from(state.model_step_count).unwrap_or(0),
                trace_context: &model_trace_context,
            },
        );
        let mut finish_persistence = begin_local_turn_preparation(
            &LocalTurnPreparationTrace {
                query_id: model_trace_context.query_id.clone(),
                session_id: model_trace_context.session_id.clone(),
                turn_id: model_trace_context.turn_id.clone(),
            },
            PreparationStage::Persistence,
            Arc::new(SystemClock::new()),
        );
        persist_assistant_message(
            runtime,
            &assistant_message_id,
            &state.current_user_message_id,
            assistant_created_at,
            None,
            &model_trace_context,
            Some(&model),
        )?;
        persist_part(
            runtime,
            &serde_json::from_value(json!({
                "id": create_part_id(None),
                "sessionID": session_id,
                "messageID": assistant_message_id,
                "type": "step-start",
            }))
            .map_err(part_error)?,
            &model_trace_context,
            None,
        )?;

        let model_request_event = create_event(
            runtime,
            SessionEventType::ModelRequest,
            json!({
                // The automatic continuation prompt belongs to this request only and is not
                // written into the persisted ModelRequest trace.
                "messages": options.recorded_messages,
                "providerId": execution_provider_id,
                "modelId": execution_model_id,
                "querySource": query_source,
                "toolCount": options.tools.len(),
                "iteration": iteration_of(state.tool_call_count),
            }),
            &model_trace_context,
        );
        append_event(runtime, model_request_event.clone(), &model_trace_context)?;
        state.events.push(model_request_event);
        finish_persistence.end(None);
        let streaming_tool_coordinator = create_streaming_tool_coordinator(
            runtime,
            state,
            CreateStreamingToolCoordinatorOptions {
                assistant_message_id: assistant_message_id.clone(),
                model: Arc::clone(&model),
                tool_search: options.tool_search.clone(),
                trace_context: model_trace_context.clone(),
            },
        );
        let network_event_start_index = state.events.len();
        let cells = Arc::new(Mutex::new(StreamCells::new()));
        let stream_recovery_request = state.pending_stream_recovery_request.take();

        let request_result: Result<RuntimeModelTextResult, RuntimeError> = (|| {
            let baseline_max_output_tokens = resolve_normal_request_max_output_tokens(
                ResolveNormalRequestMaxOutputTokensInput {
                    model_max_output_tokens: Some(execution_max_output_tokens as f64),
                },
            );
            let max_output_tokens =
                resolve_model_step_max_output_tokens(ResolveModelStepMaxOutputTokensInput {
                    baseline_max_output_tokens,
                    context_window: Some(execution_context_window as f64),
                    estimated_current_usage: estimate_current_model_input_tokens(
                        &options
                            .messages
                            .iter()
                            .map(contract_message)
                            .collect::<Vec<_>>(),
                        &options.source_entries,
                    ) as f64,
                    model_context_budget_strategy,
                });
            let shared_events = streaming_tool_coordinator.lend_events(&mut state.events);
            let snapshot_cells = Arc::clone(&cells);
            let status_cells = Arc::clone(&cells);
            let reasoning_coordinator = streaming_tool_coordinator.clone();
            let text_coordinator = streaming_tool_coordinator.clone();
            let accept_coordinator = streaming_tool_coordinator.clone();
            let outcome = run_model_text_request(
                runtime,
                RunModelTextRequestOptions {
                    abort_signal: Some(state.turn_abort_signal.clone()),
                    assistant_message_id: assistant_message_id.clone(),
                    events: Arc::clone(&shared_events),
                    max_output_tokens: u64::try_from(max_output_tokens).ok(),
                    latest_real_user_message_index: options.latest_real_user_message_index,
                    messages: options.messages.clone(),
                    source_entries: Some(options.source_entries.clone()),
                    model: Arc::clone(&model),
                    on_stream_snapshot: Some(Arc::new(
                        move |snapshot: &RuntimeModelStreamSnapshot| {
                            snapshot_cells
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .latest_stream_snapshot = snapshot.clone();
                        },
                    )),
                    on_model_network_status: Some(Arc::new(
                        move |event: &ModelNetworkStatusEvent| {
                            let mut cells = status_cells
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            match event {
                                ModelNetworkStatusEvent::ModelRequestStarted(started) => {
                                    cells.latest_model_request_id =
                                        Some(started.base.request_id.clone());
                                }
                                ModelNetworkStatusEvent::ModelStreamStalled(stalled) => {
                                    cells.latest_failed_model_request_id =
                                        Some(stalled.base.request_id.clone());
                                }
                                ModelNetworkStatusEvent::ModelRequestFailed(failed) => {
                                    cells.latest_failed_model_request_id =
                                        Some(failed.base.request_id.clone());
                                }
                                _ => {}
                            }
                        },
                    )),
                    on_stream_reasoning_delta: Some(Arc::new(move |text: &str| {
                        reasoning_coordinator.record_reasoning_delta(text);
                    })),
                    on_stream_text_delta: Some(Arc::new(move |text: &str| {
                        text_coordinator.record_text_delta(text);
                    })),
                    on_stream_tool_call: Some(Arc::new(move |tool_call: &ModelToolCall| {
                        accept_coordinator.accept(tool_call.clone());
                    })),
                    stream_recovery: stream_recovery_request,
                    tools: options.tools.clone(),
                    tool_search_enabled: Some(options.tool_search.as_ref().is_some_and(
                        |tool_search| tool_search.mode == ResolvedToolSearchMode::Native,
                    )),
                    trace_context: model_trace_context.clone(),
                },
            );
            streaming_tool_coordinator.reclaim_events(&mut state.events);
            let result = outcome?;
            throw_if_turn_aborted(Some(&state.turn_abort_signal)).map_err(core_error)?;
            Ok(result)
        })();

        let mut result = match request_result {
            Ok(result) => result,
            Err(error) => {
                return handle_model_request_failure(
                    runtime,
                    state,
                    &options,
                    FailureContext {
                        assistant_message_id: &assistant_message_id,
                        assistant_created_at,
                        model: &model,
                        model_trace_context: &model_trace_context,
                        model_started_at,
                        model_step_index,
                        network_event_start_index,
                        execution_provider_id: &execution_provider_id,
                        cells: &cells,
                        coordinator: &streaming_tool_coordinator,
                    },
                    error,
                );
            }
        };

        state.model_response = result.text.clone();
        state.model_step_count += 1;
        state.token_count += get_model_usage_total_tokens(Some(&result.usage));

        if let Some(cache_read_tokens) = result.usage.cache_read_tokens
            && cache_read_tokens > 0
        {
            runtime
                .lock()
                .message_history
                .set_cache_hit(Some(cache_read_tokens));
        }

        let mut tool_calls = extract_tool_calls_from_result(runtime, &result_value_of(&result));
        let provider_tool_call_count = tool_calls.len();
        let local_terminal_response = state.automation_create_limit_reached == Some(true);
        let logger = runtime.lock().logger.clone();
        if state.automation_create_limit_reached == Some(true) && !tool_calls.is_empty() {
            // Even when the provider hallucinates tool calls after tools=[], they cannot enter
            // the executor again; the current user turn after the limit hit is already a
            // plain-text terminal boundary.
            if let Some(logger) = logger.as_ref() {
                logger.warn(
                    "Ignored tool calls after automation create limit was reached",
                    Some(&plain_context(json!({
                        "event": "automation.create_limit.tool_calls_ignored",
                        "module": "core.runtime",
                        "status": "completed",
                        "toolCallCount": tool_calls.len(),
                    }))),
                );
            }
            tool_calls = Vec::new();
            state.model_response = build_automation_create_limit_fallback(&state.input);
        } else if state.automation_create_limit_reached == Some(true)
            && state
                .model_response
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
        {
            state.model_response = build_automation_create_limit_fallback(&state.input);
        }
        let usage = result.usage;
        // `modelResponse.length`: UTF-16 code units.
        let response_length = state.model_response.encode_utf16().count() as i64;
        let raw_finish_reason = read_raw_finish_reason(result.provider_metadata.as_ref());
        // The automation create limit has already taken over the terminal meaning of this
        // response; re-reading the length/context reason after the provider tool calls were
        // cleared would continue a plain-text terminal state 3 more times.
        let output_token_continuation = if local_terminal_response {
            OutputTokenContinuationDecision::None
        } else {
            classify_output_token_continuation(
                Some(&result.finish_reason),
                raw_finish_reason.as_deref(),
                provider_tool_call_count,
                u32::try_from(state.turn_request_state.output_token_continuation_count)
                    .unwrap_or(u32::MAX),
            )
        };
        if let Some(logger) = logger.as_ref() {
            let provider_metadata_keys = result
                .provider_metadata
                .as_ref()
                .and_then(|metadata| object_keys(&Value::Object(metadata.clone())));
            logger.info(
                "Model response diagnostics",
                Some(&trace_log_context(
                    &model_trace_context,
                    json!({
                        "event": "model.response.diagnostics",
                        "finishReason": result.finish_reason,
                        "module": "core.runtime",
                        "providerMetadataKeys": provider_metadata_keys,
                    "rawFinishReason": raw_finish_reason,
                    "responseEmpty": response_length == 0,
                    "responseLength": response_length,
                    "status": "completed",
                    "toolCallCount": tool_calls.len(),
                    "usageCacheReadTokens": usage.cache_read_tokens,
                    "usageCacheWriteTokens": usage.cache_write_tokens,
                    "usageInputTokens": usage.input_tokens,
                    "usageOutputTokens": usage.output_tokens,
                    "usageReasoningTokens": usage.reasoning_tokens,
                        "usageTotalTokens": usage.total_tokens,
                    }),
                )),
            );
        }
        let tool_call_count = i64::try_from(tool_calls.len()).unwrap_or(i64::MAX);
        if !local_terminal_response
            && output_token_continuation == OutputTokenContinuationDecision::None
            && tool_calls.is_empty()
            && is_context_exceeded_finish_reason(
                Some(&result.finish_reason),
                raw_finish_reason.as_deref(),
            )
        {
            // An overflowing provider may return empty content and zero usage; overflow must be
            // recognised first, or suspicious-empty wraps it as an ordinary ModelError and the
            // later reactive compact cannot trigger.
            let context_error = RuntimeError::from(create_model_context_exceeded_finish_error(
                ModelContextExceededFinishErrorInput {
                    finish_reason: Some(&result.finish_reason),
                    raw_finish_reason: raw_finish_reason.as_deref(),
                },
            ));
            if recover_model_step_after_context_exceeded(
                runtime,
                state,
                &context_error,
                model_step_index,
                &options.request_entries,
            )? {
                return Ok(ModelStepResult::Continue);
            }
            return Err(context_error);
        }
        if !local_terminal_response
            && output_token_continuation == OutputTokenContinuationDecision::None
            && is_suspicious_empty_model_result(
                Some(&result.finish_reason),
                response_length,
                tool_call_count,
                Some(&usage),
            )
        {
            if let Some(logger) = logger.as_ref() {
                logger.warn(
                    "Model returned an empty non-stop result",
                    Some(&trace_log_context(
                        &model_trace_context,
                        json!({
                            "event": "model.response.suspicious_empty",
                            "finishReason": result.finish_reason,
                            "module": "core.runtime",
                            "rawFinishReason": raw_finish_reason,
                            "responseLength": response_length,
                            "status": "completed",
                            "toolCallCount": tool_calls.len(),
                            "usageTotalTokens": usage.total_tokens,
                        }),
                    )),
                );
            }
            return Err(RuntimeError::from(finalize_suspicious_empty_model_result(
                FinalizeSuspiciousEmptyModelResultInput {
                    finish_reason: Some(&result.finish_reason),
                    model: ModelErrorModel {
                        model_id: &execution_model_id,
                        provider_id: &execution_provider_id,
                    },
                    provider_metadata: result.provider_metadata.as_ref(),
                    raw_finish_reason: raw_finish_reason.as_deref(),
                },
            )));
        }
        // The AI SDK may normalise a non-standard output limit to "other"; once the runtime has
        // confirmed the recovery meaning, the live event and the persistence both use "length",
        // while the diagnostics above keep the provider's raw fact.
        if output_token_continuation != OutputTokenContinuationDecision::None {
            result.finish_reason = "length".to_owned();
        }
        for reasoning in result.reasoning.iter().flatten() {
            if !has_assistant_reasoning_content(reasoning) {
                continue;
            }
            let mut part = json!({
                "id": create_part_id(None),
                "sessionID": session_id,
                "messageID": assistant_message_id,
                "type": "reasoning",
                "text": reasoning.text,
                "time": { "start": model_started_at, "end": now_ms() },
            });
            if let Some(metadata) = reasoning.provider_options.as_ref() {
                part["metadata"] = json!(metadata);
            }
            persist_part(
                runtime,
                &serde_json::from_value(part).map_err(part_error)?,
                &model_trace_context,
                None,
            )?;
        }
        if !state.model_response.is_empty() {
            persist_part(
                runtime,
                &serde_json::from_value(json!({
                    "id": create_part_id(None),
                    "sessionID": session_id,
                    "messageID": assistant_message_id,
                    "type": "text",
                    "text": state.model_response,
                    "time": { "start": model_started_at, "end": now_ms() },
                }))
                .map_err(part_error)?,
                &model_trace_context,
                None,
            )?;
        }

        let cache_hit = if query_source == "main_turn" {
            record_main_turn_cache_hit_usage(runtime, &result.usage)
        } else {
            None
        };
        // A subagent's file checkpoint is already persisted, but the old gate let only main_turn
        // write the summary into ModelComplete, so the child detail could not restore the
        // summary and the undo entry from the authoritative event.
        let supports_turn_file_changes = query_source == "main_turn" || query_source == "subagent";
        let file_changes = if supports_turn_file_changes && tool_calls.is_empty() {
            build_turn_file_change_summary(&runtime.lock().current_turn_file_changes)
        } else {
            None
        };
        let mut payload = Map::new();
        payload.insert("content".into(), json!(state.model_response));
        // The desktop continuous live event carries only the current model_complete payload. If
        // the main turn sent usage without contextWindow, the old task stream could not build a
        // usage_update and the input bar of a long task would hide the context meter.
        if query_source == "main_turn" {
            payload.insert("contextWindow".into(), json!(execution_context_window));
        }
        payload.insert("querySource".into(), json!(query_source));
        payload.insert("stopReason".into(), json!(result.finish_reason));
        payload.insert("usage".into(), json!(result.usage));
        if let Some(cache_hit) = cache_hit.as_ref() {
            payload.insert("cacheHit".into(), json!(cache_hit));
        }
        if let Some(file_changes) = file_changes.as_ref() {
            payload.insert("fileChanges".into(), json!(file_changes));
        }
        if query_source == "main_turn"
            && let Some(breakdown) = result.context_usage_breakdown.as_ref()
        {
            payload.insert("contextUsageBreakdown".into(), json!(breakdown));
        }
        payload.insert("toolCallCount".into(), json!(tool_calls.len()));
        let model_complete_event = create_event(
            runtime,
            SessionEventType::ModelComplete,
            Value::Object(payload),
            &model_trace_context,
        );
        append_event(runtime, model_complete_event.clone(), &model_trace_context)?;
        state.events.push(model_complete_event);
        runtime.lock().last_assistant_completed_at_ms = Some(now_ms());
        record_main_turn_model_usage(
            runtime,
            state,
            RecordMainTurnModelUsageOptions {
                assistant_message_id: assistant_message_id.clone(),
                error: None,
                model: Arc::clone(&model),
                model_trace_context: model_trace_context.clone(),
                network_event_start_index,
                result: Some(&result),
                started_at: model_started_at,
                status: ModelUsageStatus::Completed,
                tool_call_count: Some(tool_calls.len()),
            },
        )?;
        let model_response = state.model_response.clone();
        receive_model_response(state, &model_response)?;
        throw_if_turn_aborted(Some(&state.turn_abort_signal)).map_err(core_error)?;

        if let Some(logger) = logger.as_ref() {
            logger.info(
                "Model request completed",
                Some(&trace_log_context(
                    &model_trace_context,
                    json!({
                        "durationMs": now_ms() - model_started_at,
                        "event": "model.request.completed",
                        "module": "core.runtime",
                        "status": "completed",
                        "totalTokens": state.token_count,
                        "toolCallCount": tool_calls.len(),
                    }),
                )),
            );
        }

        let executable_tool_calls: Vec<_> = tool_calls
            .into_iter()
            .filter(|tool_call| tool_call.provider_executed != Some(true))
            .map(|tool_call| streaming_tool_coordinator.admit(tool_call))
            .collect();
        let streamed_tool_results =
            streaming_tool_coordinator.drain(runtime, state, &executable_tool_calls)?;
        if output_token_continuation != OutputTokenContinuationDecision::None {
            // The first output-limit hit may carry a one-off project-memory attachment in the
            // current request; the query-local state must advance from the request array that
            // was actually sent, never fall back to the array before the request.
            state.turn_request_state.entries = options.request_entries.clone();
            let assistant_committed = persist_completed_assistant_step(
                runtime,
                state,
                PersistCompletedAssistantStepOptions {
                    assistant_persistence_anchor: &assistant_persistence_anchor,
                    assistant_created_at,
                    assistant_message_id: &assistant_message_id,
                    include_empty_assistant: false,
                    model_trace_context: &model_trace_context,
                    result: &result,
                },
            )?;
            if assistant_committed {
                record_model_history_round(state);
            }
            if output_token_continuation == OutputTokenContinuationDecision::Continue {
                append_output_token_continuation(&mut state.turn_request_state);
                state.reactive_compact_attempted_in_current_model_step = false;
                aggregate_results(state)?;
                return Ok(ModelStepResult::OutputContinuation);
            }

            let exhausted_error = create_core_error(
                CoreErrorType::ModelError,
                OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE,
                Some(CreateCoreErrorOptions {
                    context: json!({
                        "providerCode": "model_output_limit_exceeded",
                        "reason": "model_output_limit_exceeded",
                        "source": "provider",
                    })
                    .as_object()
                    .cloned(),
                    recoverable: Some(true),
                    ..Default::default()
                }),
            );
            let exhausted_error_projection = project_execution_error_payload(
                &error_record(&RuntimeError::from(exhausted_error.clone())),
                Some(OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE),
            );
            complete_output_token_recovery(&mut state.turn_request_state);
            let mut data = Map::new();
            if let Some(code) = exhausted_error_projection.code.as_ref() {
                data.insert("code".into(), json!(code));
            }
            data.insert("message".into(), json!(exhausted_error_projection.message));
            // The existing cold hydration restores the UI's recoverable from retryable; the
            // field is reused here instead of widening the transcript/hydration schema for one
            // error.
            data.insert("retryable".into(), json!(exhausted_error.recoverable));
            if let Some(attribution) = exhausted_error_projection.attribution.as_ref() {
                data.insert("attribution".into(), json!(attribution));
            }
            persist_output_token_limit_error_carrier(
                runtime,
                state,
                PersistOutputTokenLimitErrorCarrierOptions {
                    error_data: data,
                    error_name: exhausted_error_projection
                        .code
                        .clone()
                        .unwrap_or_else(|| exhausted_error.type_.as_str().to_owned()),
                    finish_reason: result.finish_reason.clone(),
                    model: &model,
                    model_trace_context: &model_trace_context,
                },
            )?;
            if let Some(active_turn) = state.active_turn.as_mut() {
                active_turn.steerable = false;
            }
            // The upstream query loop hands the max_output_tokens API-error assistant to the
            // outer layer; the existing ModelError -> TurnError closing expresses the same live
            // error here while ending only the current Turn command.
            return Err(RuntimeError::from(exhausted_error));
        }
        complete_output_token_recovery(&mut state.turn_request_state);
        if executable_tool_calls.is_empty() {
            let outcome = finish_model_step_without_tool_calls(
                runtime,
                state,
                FinishModelStepWithoutToolCallsOptions {
                    assistant_persistence_anchor: &assistant_persistence_anchor,
                    assistant_created_at,
                    assistant_message_id: &assistant_message_id,
                    model_trace_context: &model_trace_context,
                    result: &result,
                },
            )?;
            return Ok(match outcome {
                ModelStepStopOutcome::Continue => ModelStepResult::Continue,
                ModelStepStopOutcome::Break => ModelStepResult::Break,
            });
        }

        state.tool_call_count += i64::try_from(executable_tool_calls.len()).unwrap_or(i64::MAX);
        let executable_tool_calls: Vec<ToolCallInput> = executable_tool_calls
            .iter()
            .map(tool_call_input_of)
            .collect();
        // Merge fix: the tool-call assistant must enter both the canonical history and this
        // turn's request history. Writing only the canonical history leaves the tool results
        // that follow without their assistant tool call.
        if commit_assistant_to_turn_request(runtime, state, &result, Some(&executable_tool_calls)) {
            record_model_history_round(state);
        }
        execute_tool_calls_for_model_step(
            runtime,
            state,
            ExecuteToolCallsForModelStepOptions {
                tool_search: options.tool_search.clone(),
                assistant_created_at,
                assistant_message_id,
                model_trace_context,
                result: &result,
                tool_calls: executable_tool_calls,
                streamed_tool_results,
            },
        )
    }

    /// The bindings of the original's `catch` block that the failure ladder reads.
    struct FailureContext<'a> {
        assistant_message_id: &'a MessageId,
        assistant_created_at: i64,
        model: &'a Arc<dyn Model>,
        model_trace_context: &'a TraceContext,
        model_started_at: i64,
        model_step_index: i64,
        network_event_start_index: usize,
        execution_provider_id: &'a str,
        cells: &'a Arc<Mutex<StreamCells>>,
        coordinator: &'a StreamingToolCoordinator,
    }

    /// The original's `catch (error) { ... }` of the model request, in its order.
    // `options` and `model_step_index` are read only by the recovery call gated in place below
    // (WAITS ON: crate::runtime::methods::compact::reactive_compact_after_context_exceeded).
    #[allow(unused_variables)]
    fn handle_model_request_failure(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: &RunModelBackedTurnStepOptions,
        context: FailureContext<'_>,
        error: RuntimeError,
    ) -> Result<ModelStepResult, RuntimeError> {
        let FailureContext {
            assistant_message_id,
            assistant_created_at,
            model,
            model_trace_context,
            model_started_at,
            model_step_index,
            network_event_start_index,
            execution_provider_id,
            cells,
            coordinator: streaming_tool_coordinator,
        } = context;
        let mut final_error = error.clone();
        record_main_turn_model_usage(
            runtime,
            state,
            RecordMainTurnModelUsageOptions {
                assistant_message_id: assistant_message_id.clone(),
                error: Some(&final_error),
                model: Arc::clone(model),
                model_trace_context: model_trace_context.clone(),
                network_event_start_index,
                result: None,
                started_at: model_started_at,
                status: if state.turn_abort_signal.is_cancelled() {
                    ModelUsageStatus::Cancelled
                } else {
                    ModelUsageStatus::Error
                },
                tool_call_count: None,
            },
        )?;
        let (failed_request_id, latest_stream_snapshot) = {
            let cells = cells
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (
                cells
                    .latest_failed_model_request_id
                    .clone()
                    .or_else(|| cells.latest_model_request_id.clone()),
                cells.latest_stream_snapshot.clone(),
            )
        };
        // The declarative fallback of the execution selection must come before same-model
        // stream recovery: a request failure clearly attributed to the accelerated
        // provider/network boundary falls back to the session model (spec section 2.2). With
        // recovery first, a broken stream would retry on the accelerated model until the budget
        // ran out and the downgrade would be void.
        let error_value = error_record(&final_error);
        let selection_fallback_match =
            match_execution_selection_fallback(MatchExecutionSelectionFallbackInput {
                error: &error_value,
                execution_provider_id,
                selection_fallback: state.selection_fallback.as_ref(),
                turn_aborted: state.turn_abort_signal.is_cancelled(),
            });
        let tool_call_count_before_selection_fallback = state.tool_call_count;
        let selection_fallback_result = match selection_fallback_match.as_ref() {
            Some(matched) => {
                // `settleForModelFallback: (createdAt) =>
                // streamingToolCoordinator.settleForModelFallback(state, createdAt)`; the
                // fallback passes the state it holds (request R-T10-11).
                let mut settle_for_model_fallback = |state: &mut RegularTurnLoopState,
                                                     created_at: i64|
                 -> Result<bool, RuntimeError> {
                    streaming_tool_coordinator.settle_for_model_fallback(runtime, state, created_at)
                };
                Some(apply_execution_selection_fallback(
                    runtime,
                    state,
                    ApplyExecutionSelectionFallbackInput {
                        assistant_created_at,
                        assistant_message_id,
                        error: &error_value,
                        execution_model: model,
                        match_: matched,
                        model_trace_context,
                        settle_for_model_fallback: &mut settle_for_model_fallback,
                    },
                )?)
            }
            None => None,
        };
        if selection_fallback_result
            .as_ref()
            .is_some_and(|result| result.applied)
        {
            // Root cause: the fallback settlement already committed the tool results and set a
            // new anchor, yet inherited the earlier length chain's count, so the fallen-back
            // model could run out at its first truncation. Reset only by the tool-count delta;
            // a plain-text tail discard does not bypass the limit.
            if state.tool_call_count > tool_call_count_before_selection_fallback {
                complete_output_token_recovery(&mut state.turn_request_state);
            }
            return Ok(ModelStepResult::Continue);
        }
        let tool_call_count_before_stream_recovery = state.tool_call_count;
        // Root cause: after the fallback target failed to resolve, entering the generic
        // recovery would request the same failed execution provider again. A declaration hit
        // already consumed this round's recovery decision; with nowhere to fall back the
        // original error must be kept and fail directly.
        if selection_fallback_match.is_none()
            && streaming_tool_coordinator.recover_from_model_failure(
                runtime,
                state,
                &error,
                assistant_created_at,
                failed_request_id
                    .clone()
                    .map(|failed_request_id| RecoverFromModelFailureOptions {
                        failed_request_id: Some(failed_request_id),
                    }),
            )?
        {
            if state.tool_call_count > tool_call_count_before_stream_recovery {
                complete_output_token_recovery(&mut state.turn_request_state);
            }
            return Ok(ModelStepResult::Continue);
        }
        // The off-peak takeover branch of the original is not ported (ruling R-T5-21).
        let turn_number = runtime.lock().turn_number;
        let admission_retry_delay_ms =
            get_start_plan_busy_admission_retry_delay_ms(StartPlanBusyAdmissionRetryDelayInput {
                error: &final_error,
                provider_id: execution_provider_id,
                state,
                turn_number,
            });
        if selection_fallback_match.is_none()
            && !state.turn_abort_signal.is_cancelled()
            && let Some(admission_retry_delay_ms) = admission_retry_delay_ms
        {
            // From the second round on, Start Plan may be refused by the admission concurrency
            // limit before the first token; there is no text or tool anchor then, the old stream
            // recovery does not start, so the empty assistant is closed and retried shortly.
            let recovery_attempt = begin_start_plan_busy_admission_retry_attempt(state);
            let logger = runtime.lock().logger.clone();
            if let Some(logger) = logger {
                logger.warn(
                    "Main turn retrying after Start Plan admission busy",
                    Some(&trace_log_context(
                        model_trace_context,
                        json!({
                            "event": "model.main_turn.retry_start_plan_admission_busy",
                            "module": "core.runtime",
                            "retryDelayMs": admission_retry_delay_ms,
                            "retryNumber": recovery_attempt.retry_number,
                            "maxRetries": recovery_attempt.max_retries,
                            "status": "waiting",
                        }),
                    )),
                );
            }
            let recovery_options = EmitStreamRecoveryOptions {
                assistant_message_id: assistant_message_id.clone(),
                failed_request_id: failed_request_id.clone(),
                trace_context: model_trace_context.clone(),
            };
            emit_stream_recovery_started(
                runtime,
                state,
                &recovery_options,
                &final_error,
                &recovery_attempt,
            )?;
            persist_assistant_message(
                runtime,
                assistant_message_id,
                &state.user_message_id,
                assistant_created_at,
                Some(AssistantMessageUpdate {
                    completed: Some(now_ms()),
                    finish: Some("start_plan_admission_retry_discarded".to_owned()),
                    ..Default::default()
                }),
                model_trace_context,
                Some(model),
            )?;
            state.model_response = String::new();
            state.model_step_count += 1;
            record_model_history_round(state);
            receive_model_response(state, "")?;
            aggregate_results(state)?;
            emit_stream_recovery_retry_events(
                runtime,
                state,
                &recovery_options,
                StreamRecoveryRetryDetails {
                    attempt: recovery_attempt,
                    discarded_reasoning_bytes: 0,
                    discarded_text_bytes: 0,
                    reason: "no_tool_committed".to_owned(),
                    tool_call_ids: Vec::new(),
                },
            )?;
            streaming_tool_coordinator.abandon(runtime, state, AbandonReason::ModelFailed)?;
            // `await new Promise((resolve) => setTimeout(resolve, delay))`: a plain timer that
            // the abort does not cut short, as in the original; the abort is checked after it.
            std::thread::sleep(std::time::Duration::from_millis(
                u64::try_from(admission_retry_delay_ms).unwrap_or(0),
            ));
            throw_if_turn_aborted(Some(&state.turn_abort_signal)).map_err(core_error)?;
            return Ok(ModelStepResult::Continue);
        }
        if selection_fallback_match.is_none()
            && state.stream_recovery_retry_count > 0
            && !state.turn_abort_signal.is_cancelled()
            && is_start_plan_busy_stream_recovery_failure(&final_error)
        {
            // A broken Start Plan stream goes through core stream recovery first; once the
            // recoveries are used up, throwing the provider's original text again could not be
            // told apart from a first-round busy failure, and the UI could not show "automatic
            // retry reached the maximum".
            final_error = create_start_plan_busy_auto_retry_exhausted_error(&final_error);
        }
        // Without a fallback target the tools were settled above; abandoning again would
        // publish ledger events that contradict the terminal state.
        if !selection_fallback_result
            .as_ref()
            .is_some_and(|result| result.settled_accepted_tools)
        {
            streaming_tool_coordinator.abandon(
                runtime,
                state,
                if state.turn_abort_signal.is_cancelled() {
                    AbandonReason::Cancelled
                } else {
                    AbandonReason::ModelFailed
                },
            )?;
        }
        if state.turn_abort_signal.is_cancelled()
            && is_turn_cancellation_error(&final_error, Some(&state.turn_abort_signal))
        {
            persist_cancelled_stream_snapshot(
                runtime,
                PersistCancelledStreamSnapshotOptions {
                    assistant_created_at,
                    assistant_message_id: assistant_message_id.clone(),
                    snapshot: &latest_stream_snapshot,
                    trace_context: model_trace_context.clone(),
                },
            )?;
            let reasoning: Vec<_> = latest_stream_snapshot
                .reasoning
                .iter()
                .filter(|block| has_assistant_reasoning_content(block))
                .cloned()
                .collect();
            if !latest_stream_snapshot.text.is_empty() || !reasoning.is_empty() {
                // On cancel the durable snapshot is already persisted, but the success path's
                // live history commit and historyRoundCount do not run, so the current process
                // and a cold resume would disagree on the provider history.
                let model_identity = MessageModelIdentity {
                    provider_id: state.model.provider_id().clone(),
                    model_id: state.model.model_id().clone(),
                };
                commit_turn_request_entries(
                    runtime,
                    &mut state.turn_request_state,
                    &[RuntimeMessageEntry::Message(
                        create_runtime_assistant_entry(
                            &latest_stream_snapshot.text,
                            None,
                            Some(&reasoning),
                            Some(&model_identity),
                            None,
                        ),
                    )],
                );
                record_model_history_round(state);
            }
        }
        let persisted_error_code = final_error.code();
        let final_error_value = error_record(&final_error);
        let persisted_error_projection = project_execution_error_payload(&final_error_value, None);
        let persisted_turn_result =
            is_turn_cancellation_error(&final_error, Some(&state.turn_abort_signal))
                .then_some("cancelled");
        let mut data = Map::new();
        data.insert("message".into(), json!(final_error.message()));
        if let Some(code) = persisted_error_code.as_ref() {
            data.insert("code".into(), json!(code));
        }
        // The live TurnError has a structured attribution, but the transcript did not persist
        // it, so a cold resume lost it to "runtime".
        if let Some(attribution) = persisted_error_projection.attribution.as_ref() {
            data.insert("attribution".into(), json!(attribution));
        }
        // A user Stop's model abort used to persist only the generic error name/message; cold
        // hydration could not tell a normal cancel from a real provider failure and wrongly
        // built a TurnError.
        if let Some(turn_result) = persisted_turn_result {
            data.insert("turnResult".into(), json!(turn_result));
        }
        persist_assistant_message(
            runtime,
            assistant_message_id,
            &state.user_message_id,
            assistant_created_at,
            Some(AssistantMessageUpdate {
                completed: Some(now_ms()),
                error: Some(AssistantMessageUpdateError {
                    name: final_error.name().to_owned(),
                    data: Some(data),
                }),
                ..Default::default()
            }),
            model_trace_context,
            Some(model),
        )?;
        if crate::runtime::helpers::index::is_model_context_exceeded_error(&final_error_value)
            && recover_model_step_after_context_exceeded(
                runtime,
                state,
                &final_error,
                model_step_index,
                &options.request_entries,
            )?
        {
            return Ok(ModelStepResult::Continue);
        }
        Err(final_error)
    }

    /// `/\p{Script=Han}/u`, compiled once through `zc_regex` (`\p{..}` with `u` is supported).
    fn has_han_script(input: &str) -> bool {
        static HAN: std::sync::OnceLock<zc_regex::JsRegex> = std::sync::OnceLock::new();
        HAN.get_or_init(|| {
            zc_regex::JsRegex::new(r"\p{Script=Han}", "u")
                .expect("the pattern is a supported JS expression")
        })
        .is_match(input)
    }

    /// `buildAutomationCreateLimitFallback(input)`.
    pub fn build_automation_create_limit_fallback(input: &str) -> String {
        if has_han_script(input) {
            return "\u{5b9a}\u{65f6}\u{4efb}\u{52a1}\u{5df2}\u{8fbe}\u{5230} 20 \u{4e2a}\u{4e0a}\u{9650}\u{ff0c}\u{672c}\u{6b21}\u{672a}\u{521b}\u{5efa}\u{3002}\u{8bf7}\u{524d}\u{5f80}\u{201c}\u{81ea}\u{52a8}\u{5316}\u{201d}\u{624b}\u{52a8}\u{5220}\u{9664}\u{4e00}\u{4e2a}\u{5df2}\u{6709}\u{4efb}\u{52a1}\u{540e}\u{91cd}\u{8bd5}\u{3002}".to_owned();
        }
        "The limit of 20 scheduled tasks has been reached, so no task was created. Manually delete an existing task on the Automations page, then try again.".to_owned()
    }

    /// `recoverModelStepAfterContextExceeded(state, contextError, modelStepIndex,
    /// activeEntries)`.
    fn recover_model_step_after_context_exceeded(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        context_error: &RuntimeError,
        model_step_index: i64,
        active_entries: &[RuntimeMessageEntry],
    ) -> Result<bool, RuntimeError> {
        if state.reactive_compact_attempted_in_current_model_step {
            return Ok(false);
        }

        use crate::runtime::helpers::index::{
            CompactRapidRefillErrorInput, create_compact_rapid_refill_error,
        };
        use crate::runtime::methods::compact::reactive_compact_after_context_exceeded;
        use crate::runtime::methods::turn_loop_state::{
            CompactAttemptOutcome, MAX_CONSECUTIVE_RAPID_REFILLS, RAPID_REFILL_TOOL_TURN_THRESHOLD,
            ReactiveCompactLoopContext, evaluate_rapid_refill, record_compact_history_round,
            record_compact_success,
        };
        use crate::runtime::methods::turn_tool_visibility::get_turn_tools;
        use zc_contracts::compact::index::CompactTrigger;

        let rapid_refill = evaluate_rapid_refill(state.compact_tracking.as_ref());
        if rapid_refill.should_block {
            let logger = runtime.lock().logger.clone();
            if let Some(logger) = logger {
                logger.warn(
                    "Reactive compact rapid-refill breaker tripped",
                    Some(&trace_log_context(
                        &state.turn_trace_context,
                        json!({
                            "event": "compact.rapid_refill_breaker",
                            "consecutiveRapidRefills": rapid_refill.consecutive_rapid_refills,
                            "modelStepIndex": model_step_index,
                            "module": "core.runtime",
                            "status": "failed",
                            "toolTurnsSinceCompact": rapid_refill.tool_turns_since_compact,
                            "trigger": CompactTrigger::Reactive,
                        }),
                    )),
                );
            }
            return Err(RuntimeError::from(create_compact_rapid_refill_error(
                CompactRapidRefillErrorInput {
                    consecutive_rapid_refills: rapid_refill.consecutive_rapid_refills,
                    max_consecutive_rapid_refills: MAX_CONSECUTIVE_RAPID_REFILLS,
                    tool_turn_threshold: RAPID_REFILL_TOOL_TURN_THRESHOLD,
                    tool_turns_since_compact: rapid_refill.tool_turns_since_compact,
                },
            )));
        }

        state.reactive_compact_attempted_in_current_model_step = true;
        let continuation_tools = get_turn_tools(runtime, state)?;
        let agent_listing_tools = continuation_tools
            .iter()
            .map(
                |tool| crate::runtime::methods::turn_loop_state::AgentListingTool {
                    name: tool.name.clone(),
                },
            )
            .collect();
        let turn_trace_context = state.turn_trace_context.clone();
        let turn_abort_signal = state.turn_abort_signal.clone();
        let mut context = ReactiveCompactLoopContext {
            agent_listing_tools: Some(agent_listing_tools),
            active_entries: Some(active_entries.to_vec()),
            model_step_index,
            model: Arc::clone(&state.model),
            rapid_refill_count: rapid_refill.consecutive_rapid_refills,
            turn_request_state: state.turn_request_state.clone(),
            // `getContinuationTools: () => getTurnTools(this, state)`: the tool set of the
            // state at this point (the closure cannot borrow the state the call mutates).
            get_continuation_tools: Some(Arc::new(move || continuation_tools.clone())),
        };
        let compact_outcome = reactive_compact_after_context_exceeded(
            runtime,
            context_error,
            &turn_trace_context,
            &mut state.events,
            Some(&turn_abort_signal),
            &mut context,
        )?;
        state.turn_request_state = context.turn_request_state;
        if compact_outcome != CompactAttemptOutcome::Compacted {
            return Ok(false);
        }

        record_compact_success(state, &rapid_refill);
        record_compact_history_round(state);
        let (session_id, turn_number) = {
            let internal = runtime.lock();
            (internal.session_id.clone(), internal.turn_number)
        };
        let started = TurnMachineImpl::create(
            session_id,
            turn_number,
            state.input.clone(),
            Some(state.trace_id.clone()),
            Some(state.turn_id.clone()),
        )
        .start()
        .map_err(core_error)?;
        state.turn_machine = TurnMachineImpl::new(started);
        Ok(true)
    }

    /// Expected values pinned by `lanes/t10/turn_model_step_probe.ts` (bun over the original's
    /// verbatim code, 2026-12-08).
    #[cfg(test)]
    mod tests {
        use super::*;

        const HAN_FALLBACK: &str = "\u{5b9a}\u{65f6}\u{4efb}\u{52a1}\u{5df2}\u{8fbe}\u{5230} 20 \u{4e2a}\u{4e0a}\u{9650}\u{ff0c}\u{672c}\u{6b21}\u{672a}\u{521b}\u{5efa}\u{3002}\u{8bf7}\u{524d}\u{5f80}\u{201c}\u{81ea}\u{52a8}\u{5316}\u{201d}\u{624b}\u{52a8}\u{5220}\u{9664}\u{4e00}\u{4e2a}\u{5df2}\u{6709}\u{4efb}\u{52a1}\u{540e}\u{91cd}\u{8bd5}\u{3002}";
        const ENGLISH_FALLBACK: &str = "The limit of 20 scheduled tasks has been reached, so no task was created. Manually delete an existing task on the Automations page, then try again.";

        #[test]
        fn the_create_limit_fallback_follows_the_han_script_of_the_input() {
            let cases: [(&str, &str); 8] = [
                ("", ENGLISH_FALLBACK),
                ("hello", ENGLISH_FALLBACK),
                ("\u{6c49}", HAN_FALLBACK),
                ("abc \u{5b57} def", HAN_FALLBACK),
                ("\u{3005}", HAN_FALLBACK),
                ("\u{3042}\u{30a2}", ENGLISH_FALLBACK),
                ("\u{ac00}", ENGLISH_FALLBACK),
                ("\u{20000}", HAN_FALLBACK),
            ];
            for (input, expected) in cases {
                assert_eq!(
                    build_automation_create_limit_fallback(input),
                    expected,
                    "{input:?}"
                );
            }
        }

        #[test]
        fn the_iteration_is_the_tool_call_count_in_tens_rounded_up() {
            let cases: [(i64, i64); 10] = [
                (0, 0),
                (1, 1),
                (9, 1),
                (10, 1),
                (11, 2),
                (19, 2),
                (20, 2),
                (21, 3),
                (100, 10),
                (101, 11),
            ];
            for (tool_call_count, expected) in cases {
                assert_eq!(iteration_of(tool_call_count), expected, "{tool_call_count}");
            }
        }

        #[test]
        fn the_step_finish_reason_classifies_the_step_result() {
            assert_eq!(
                step_finish_reason_of(ModelStepResult::OutputContinuation),
                "model_completed"
            );
            assert_eq!(
                step_finish_reason_of(ModelStepResult::Continue),
                "tool_requested"
            );
            assert_eq!(
                step_finish_reason_of(ModelStepResult::Break),
                "turn_completed"
            );
        }
    }
}
