//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact.ts` (468 lines): the
//! manual `/compact` turn, the automatic compaction before a model step and the reactive
//! compaction after a provider context overflow.
//!
//! Mapping: `this` is `runtime: &AgentRuntime`; every parameter and return type as the trait
//! method of the same name in `internal_turn_methods.rs` declares it (ruling R-T5-15). The
//! promise rule: the internal state is read and written under one lock per stretch between
//! two calls that may block; no lock is held across a call of another runtime function.
//! `runWithContextAsync(turnTraceContext, ..)` has no Rust counterpart (the trace context is
//! passed explicitly to every callee); `.finally(finishActiveTurn)` runs after the body on
//! every path. `this.logger?.x(msg, {...traceContextToLogContext(t), ...})` is
//! `logger.x(msg, Some(&trace_log_context(t, fields)))`.
//!
//! Rust addition: `buildRuntimeProviderRequestMessages` yields the provider messages
//! (`ModelInputMessage`); the compact policy reads `CompactModelMessage` (the role as its wire
//! string, the content, the tool calls by name and input). `compact_model_messages` is that
//! projection, which the original does not need because both are the same object there.
//!
//! The three runtime functions (`execute_manual_compact`, `auto_compact_if_needed`,
//! `reactive_compact_after_context_exceeded`) compile since the fifteenth run (over
//! `compact_active::on_runtime::compact_active_conversation`).

use serde_json::Value;
use zc_contracts::model::index::ModelInputMessage;

use crate::agent::message_history::RuntimeMessageEntry;
use crate::compact::manual::{CompactModelMessage, CompactToolCall, estimate_message_tokens};
use crate::compact::policy::AutoCompactTokenOverride;
use crate::runtime::methods::turn_model_step_usage::find_latest_committed_assistant_usage;

/// The compact policy's view of the provider messages (Rust addition, see the module text).
pub(crate) fn compact_model_messages(messages: &[ModelInputMessage]) -> Vec<CompactModelMessage> {
    messages
        .iter()
        .map(|message| CompactModelMessage {
            role: match serde_json::to_value(message.role) {
                Ok(Value::String(role)) => role,
                _ => String::new(),
            },
            content: message.content.clone(),
            tool_calls: message.tool_calls.as_ref().map(|tool_calls| {
                tool_calls
                    .iter()
                    .map(|tool_call| CompactToolCall {
                        name: tool_call.name.clone(),
                        input: tool_call.input.clone(),
                    })
                    .collect()
            }),
        })
        .collect()
}

/// `buildProviderUsageTokenOverride(messages, sourceEntries)`.
fn build_provider_usage_token_override(
    messages: &[ModelInputMessage],
    source_entries: &[Option<RuntimeMessageEntry>],
) -> Option<AutoCompactTokenOverride> {
    let latest_usage = find_latest_committed_assistant_usage(source_entries)?;
    if latest_usage.message_index >= messages.len() {
        return None;
    }

    let baseline = &latest_usage.baseline;
    let message_index = latest_usage.message_index;
    let incremental_start_index = if baseline.context_usage_tokens.is_none() {
        message_index
    } else {
        message_index + 1
    };
    let incremental_token_count = estimate_message_tokens(&compact_model_messages(
        &messages[incremental_start_index.min(messages.len())..],
    ));
    // The usage belongs to the committed assistant; scanning backwards moves with a history
    // replacement and does not depend on an absolute message cursor that may be stale. When
    // history normalisation erased whether an output existed, the provider input covers only
    // the request before the assistant, and the assistant itself enters the local increment.
    let provider_base_token_count = baseline
        .context_usage_tokens
        .unwrap_or(baseline.input_tokens);
    Some(AutoCompactTokenOverride {
        base_token_count: Some(provider_base_token_count),
        cache_read_tokens: Some(baseline.cache_read_tokens),
        cache_write_tokens: Some(baseline.cache_write_tokens),
        context_usage_token_count: baseline.context_usage_tokens,
        incremental_token_count: Some(incremental_token_count),
        output_tokens: Some(baseline.output_tokens),
        token_count: provider_base_token_count + incremental_token_count,
    })
}

/// `estimateCurrentModelInputTokens(messages, sourceEntries = [])`.
pub fn estimate_current_model_input_tokens(
    messages: &[ModelInputMessage],
    source_entries: &[Option<RuntimeMessageEntry>],
) -> i64 {
    build_provider_usage_token_override(messages, source_entries)
        .map(|token_override| token_override.token_count)
        .unwrap_or_else(|| estimate_message_tokens(&compact_model_messages(messages)))
}

pub use waiting::*;

mod waiting {
    use serde_json::{Map, Value, json};
    use zc_contracts::TurnId;
    use zc_contracts::compact::index::{CompactPhase, CompactReason, CompactTrigger};
    use zc_contracts::errors::index::CoreErrorType;
    use zc_contracts::events::session_events::{
        SessionEvent, SessionEventType, create_model_usage_summary_from_events,
    };
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::{CancelToken, Clock, SystemClock};

    use super::{build_provider_usage_token_override, compact_model_messages};
    use crate::compact::manual::{estimate_message_tokens, has_enough_messages_to_compact};
    use crate::compact::policy::{
        AutoCompactPolicyConfig, AutoCompactTokenSource, DEFAULT_COMPACT_CONTEXT_WINDOW,
        should_auto_compact,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::trace_log_context;
    use crate::runtime::helpers::runtime_provider_request_messages::{
        MessageProjectionInput, RuntimeProviderRequestHost, build_runtime_provider_request_messages,
    };
    use crate::runtime::helpers::turn_errors::{
        AppendTurnOutcomeEventParams, append_turn_outcome_event, create_turn_failure_error,
        is_turn_cancellation_error, throw_if_turn_aborted,
    };
    use crate::runtime::internal_turn_methods::{
        CompactActiveConversationOptions, CompactContextTelemetry, CompactTokenSource,
        ManualCompactTail,
    };
    use crate::runtime::methods::compact_active::on_runtime::compact_active_conversation;
    use crate::runtime::methods::compact_log_context::auto_compact_decision_log_context;
    use crate::runtime::methods::events::{append_event, create_event, ensure_session_persisted};
    use crate::runtime::methods::message_persistence::rebuild_projection;
    use crate::runtime::methods::model_token_limits::{
        ResolveNormalRequestMaxOutputTokensInput, resolve_normal_request_max_output_tokens,
    };
    use crate::runtime::methods::steering::{begin_active_turn, finish_active_turn};
    use crate::runtime::methods::turn_loop_state::{
        AgentListingTool, AutoCompactLoopContext, AutoCompactOutcome, CompactAttemptOutcome,
        ReactiveCompactLoopContext,
    };
    use crate::runtime::methods::usage_observability::{
        RecordTurnUsageFactInput, TurnUsageFactStatus, record_turn_usage_fact,
    };
    use crate::runtime::types::{ActiveTurnKind, RuntimeError, TurnResult};

    fn now_ms() -> i64 {
        SystemClock::new().wall_ms()
    }

    fn fields(base: Value, extra: Map<String, Value>) -> Value {
        let mut map = match base {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        map.extend(extra);
        Value::Object(map)
    }

    fn compact_token_source(source: AutoCompactTokenSource) -> CompactTokenSource {
        match source {
            AutoCompactTokenSource::Estimate => CompactTokenSource::Estimate,
            AutoCompactTokenSource::ProviderUsage => CompactTokenSource::ProviderUsage,
        }
    }

    fn listing_names(tools: Option<Vec<AgentListingTool>>) -> Option<Vec<String>> {
        tools.map(|tools| tools.into_iter().map(|tool| tool.name).collect())
    }

    fn provider_request_host(runtime: &AgentRuntime) -> RuntimeProviderRequestHost {
        let internal = runtime.lock();
        RuntimeProviderRequestHost {
            mid_conversation_system: internal.config.mid_conversation_system.clone(),
            tool_search: internal.config.tool_search.clone(),
        }
    }

    /// `executeManualCompact(input, customInstructions, turnId, turnTraceContext,
    /// abortSignal?, inputId?, model?)`.
    pub fn execute_manual_compact(
        runtime: &AgentRuntime,
        input: &str,
        custom_instructions: Option<&str>,
        turn_id: &TurnId,
        turn_trace_context: &TraceContext,
        tail: ManualCompactTail<'_>,
    ) -> Result<TurnResult, RuntimeError> {
        let ManualCompactTail {
            abort_signal,
            input_id,
            model,
        } = tail;
        let mut events: Vec<SessionEvent> = Vec::new();
        let started_at = now_ms();
        let active_turn = begin_active_turn(
            runtime,
            turn_id,
            turn_trace_context,
            ActiveTurnKind::Compact,
            false,
            None,
        )?;
        let result = (|| -> Result<TurnResult, RuntimeError> {
            let logger = runtime.lock().logger.clone();
            if let Some(logger) = &logger {
                logger.info(
                    "Compact started",
                    Some(&trace_log_context(
                        turn_trace_context,
                        json!({
                            "event": "compact.started",
                            "inputLength": input.encode_utf16().count(),
                            "module": "core.runtime",
                            "status": "started",
                        }),
                    )),
                );
            }

            ensure_session_persisted(runtime, input, turn_trace_context)?;

            let turn_number = runtime.lock().turn_number;
            let mut started_payload = Map::new();
            started_payload.insert("turnNumber".into(), json!(turn_number));
            started_payload.insert("input".into(), json!(input));
            if let Some(input_id) = input_id {
                started_payload.insert("inputId".into(), json!(input_id));
            }
            // A manual /compact is a maintenance command, not a real user query. The event
            // keeps the raw input for recovery and diagnosis, but the v4 projection must not
            // render it as a user bubble.
            started_payload.insert("inputVisibility".into(), json!("model-only"));
            let turn_started_event = create_event(
                runtime,
                SessionEventType::TurnStarted,
                Value::Object(started_payload),
                turn_trace_context,
            );
            append_event(runtime, turn_started_event.clone(), turn_trace_context)?;
            events.push(turn_started_event);

            let body = (|| -> Result<TurnResult, RuntimeError> {
                throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
                let compact_result = compact_active_conversation(
                    runtime,
                    custom_instructions,
                    turn_trace_context,
                    &mut events,
                    Some(CompactActiveConversationOptions {
                        abort_signal: abort_signal.cloned(),
                        compact_reason: Some(CompactReason::UserRequested),
                        phase: Some(CompactPhase::StandaloneTurn),
                        source_command_id: input_id.map(str::to_string),
                        model: model.cloned(),
                        ..CompactActiveConversationOptions::default()
                    }),
                )?;
                throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;

                let turn_usage = create_model_usage_summary_from_events(&events);
                let cache_stats = runtime.lock().message_history.get_cache_stats();
                let mut complete_payload = Map::new();
                complete_payload.insert("response".into(), json!(compact_result.display_text));
                complete_payload.insert("tokenCount".into(), json!(compact_result.token_count));
                if let Some(turn_usage) = &turn_usage {
                    complete_payload.insert("usage".into(), json!(turn_usage));
                }
                complete_payload.insert("toolCallCount".into(), json!(0));
                complete_payload.insert("historyRoundCount".into(), json!(1));
                complete_payload.insert("duration".into(), json!(now_ms() - started_at));
                complete_payload.insert("resultType".into(), json!("success"));
                complete_payload.insert("cacheStats".into(), json!(cache_stats));
                if let Some(input_id) = input_id {
                    complete_payload.insert("inputId".into(), json!(input_id));
                }
                let complete_event = create_event(
                    runtime,
                    SessionEventType::TurnComplete,
                    Value::Object(complete_payload),
                    turn_trace_context,
                );
                append_event(runtime, complete_event.clone(), turn_trace_context)?;
                events.push(complete_event);
                record_turn_usage_fact(
                    runtime,
                    RecordTurnUsageFactInput {
                        completed_at: now_ms(),
                        error: None,
                        events: &events,
                        started_at,
                        status: TurnUsageFactStatus::Completed,
                        trace_context: turn_trace_context.clone(),
                        turn_id: turn_id.clone(),
                        user_message_id: None,
                    },
                )?;

                runtime.lock().turn_number += 1;
                let projection = rebuild_projection(runtime)?;
                if let Some(logger) = &logger {
                    logger.info(
                        "Compact completed",
                        Some(&trace_log_context(
                            turn_trace_context,
                            json!({
                                "durationMs": now_ms() - started_at,
                                "event": "compact.completed",
                                "module": "core.runtime",
                                "status": "completed",
                            }),
                        )),
                    );
                }

                Ok(TurnResult {
                    response: compact_result.display_text,
                    turn_id: turn_id.clone(),
                    trace_id: turn_trace_context.trace_id.clone(),
                    usage: turn_usage,
                    events: events.clone(),
                    projection,
                })
            })();

            match body {
                Ok(result) => Ok(result),
                Err(error) => {
                    let core_error =
                        create_turn_failure_error(&error, abort_signal, "Compact failed");
                    let preserve_queue_auto_drain_on_cancel = {
                        let mut internal = runtime.lock();
                        let preserve = core_error.type_ == CoreErrorType::TurnCancelled
                            && internal.active_foreground_execution.as_ref().is_some_and(
                                |execution| execution.preserve_queue_auto_drain_on_cancel,
                            );
                        if core_error.type_ == CoreErrorType::TurnCancelled && !preserve {
                            // Stopping a compact means the same as a normal Stop: the queue
                            // pauses again and the outer FIFO recovery window closes.
                            internal.queue_auto_drain = false;
                            internal.queue_external_drain_active = false;
                        }
                        preserve
                    };
                    append_turn_outcome_event(
                        runtime,
                        AppendTurnOutcomeEventParams {
                            core_error: &core_error,
                            events: &mut events,
                            duration_ms: now_ms() - started_at,
                            turn_phase: "compact",
                            input_id,
                            highspeed_card_id: None,
                            highspeed_fallback_unavailable: None,
                            trace_context: turn_trace_context,
                            fallback_message: "Compact failed",
                            log_event: "compact.failed",
                            log_label: "Compact",
                            preserve_queue_auto_drain_on_cancel: Some(
                                preserve_queue_auto_drain_on_cancel,
                            ),
                            background_subagent_result_consumed: None,
                            workflow_result_consumed: None,
                            history_round_count: None,
                        },
                    )?;
                    let status = if core_error.type_ == CoreErrorType::TurnCancelled {
                        TurnUsageFactStatus::Cancelled
                    } else {
                        TurnUsageFactStatus::Error
                    };
                    let thrown = RuntimeError::from(core_error);
                    record_turn_usage_fact(
                        runtime,
                        RecordTurnUsageFactInput {
                            completed_at: now_ms(),
                            error: Some(thrown.clone()),
                            events: &events,
                            started_at,
                            status,
                            trace_context: turn_trace_context.clone(),
                            turn_id: turn_id.clone(),
                            user_message_id: None,
                        },
                    )?;

                    Err(thrown)
                }
            }
        })();
        finish_active_turn(runtime, Some(&active_turn));
        result
    }

    /// `autoCompactIfNeeded(turnTraceContext, events, abortSignal, context)`.
    pub fn auto_compact_if_needed(
        runtime: &AgentRuntime,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        abort_signal: Option<&CancelToken>,
        context: &mut AutoCompactLoopContext,
    ) -> Result<AutoCompactOutcome, RuntimeError> {
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;

        let (config, consecutive_failures, logger) = {
            let internal = runtime.lock();
            let compact = internal.config.compact.clone().unwrap_or_default();
            // `{ contextWindow: model.contextWindow, ...this.config.compact, maxOutputTokens,
            // modelContextBudgetStrategy }`: the spread overrides the context window only when
            // the configuration names one.
            let config = AutoCompactPolicyConfig {
                context_window: compact
                    .context_window
                    .or(Some(context.model.properties().context_window as i64)),
                max_output_tokens: Some(resolve_normal_request_max_output_tokens(
                    ResolveNormalRequestMaxOutputTokensInput {
                        model_max_output_tokens: Some(
                            context.model.option_specs().max_output_tokens.max as f64,
                        ),
                    },
                )),
                model_context_budget_strategy: internal.config.model_context_budget_strategy,
                ..compact
            };
            (
                config,
                internal.auto_compact_consecutive_failures,
                internal.logger.clone(),
            )
        };
        let active_entries = context.turn_request_state.entries.clone();
        let active_projection = build_runtime_provider_request_messages(
            &provider_request_host(runtime),
            MessageProjectionInput {
                entries: &active_entries,
                apply_cache_control: Some(false),
                skip_cache_write: None,
                model: context.model.as_ref(),
                loaded_tool_call_ids: None,
            },
        )?;
        let active_messages = &active_projection.messages;
        let source_entries = &active_projection.source_entries;
        let token_override = build_provider_usage_token_override(active_messages, source_entries);
        let decision = should_auto_compact(
            &compact_model_messages(active_messages),
            Some(&config),
            Some(consecutive_failures),
            token_override.as_ref(),
        );
        let base = |extra: Value| fields(extra, auto_compact_decision_log_context(&decision));

        if !decision.should_compact {
            if let Some(logger) = &logger {
                logger.debug(
                    "Auto compact skipped",
                    Some(&trace_log_context(
                        turn_trace_context,
                        base(json!({
                            "event": "compact.auto.skipped",
                            "module": "core.runtime",
                            "compactReason": context.compact_reason,
                            "modelStepIndex": context.model_step_index,
                            "phase": context.phase,
                            "reason": decision.reason.as_str(),
                        })),
                    )),
                );
            }
            return Ok(AutoCompactOutcome::Skipped);
        }

        if context.rapid_refill.should_block {
            if let Some(logger) = &logger {
                logger.warn(
                    "Autocompact rapid-refill breaker tripped",
                    Some(&trace_log_context(
                        turn_trace_context,
                        base(json!({
                            "event": "compact.rapid_refill_breaker",
                            "compactReason": context.compact_reason,
                            "consecutiveRapidRefills": context.rapid_refill.consecutive_rapid_refills,
                            "modelStepIndex": context.model_step_index,
                            "module": "core.runtime",
                            "phase": context.phase,
                            "status": "failed",
                            "toolTurnsSinceCompact": context.rapid_refill.tool_turns_since_compact,
                            "trigger": CompactTrigger::Auto,
                        })),
                    )),
                );
            }
            return Ok(AutoCompactOutcome::RapidRefillBlocked);
        }

        // A skipped compaction needs no listing tool contracts; a failure to read them is
        // thrown upwards and does not count as a compaction failure.
        let agent_listing_tools = context
            .get_agent_listing_tools
            .as_ref()
            .map(|get_agent_listing_tools| get_agent_listing_tools());
        if let Some(logger) = &logger {
            logger.info(
                "Auto compact started",
                Some(&trace_log_context(
                    turn_trace_context,
                    base(json!({
                        "event": "compact.auto.started",
                        "compactReason": context.compact_reason,
                        "modelStepIndex": context.model_step_index,
                        "module": "core.runtime",
                        "phase": context.phase,
                    })),
                )),
            );
        }

        let compact_result = compact_active_conversation(
            runtime,
            None,
            turn_trace_context,
            events,
            Some(CompactActiveConversationOptions {
                abort_signal: abort_signal.cloned(),
                compact_context_telemetry: Some(CompactContextTelemetry {
                    input_tokens: decision.token_count,
                    policy_context_window_tokens: decision.context_window,
                    threshold_tokens: Some(decision.threshold),
                    token_source: compact_token_source(decision.token_source),
                }),
                auto_compact_threshold: Some(decision.threshold),
                compact_reason: Some(context.compact_reason),
                phase: Some(context.phase),
                trigger: Some(CompactTrigger::Auto),
                agent_listing_tools: listing_names(agent_listing_tools),
                active_entries: Some(active_entries),
                get_continuation_tools: context.get_continuation_tools.clone(),
                model: Some(context.model.clone()),
                ..CompactActiveConversationOptions::default()
            }),
        );
        match compact_result {
            Ok(compact_result) => {
                if compact_result.outcome == CompactAttemptOutcome::Skipped {
                    return Ok(AutoCompactOutcome::Skipped);
                }
                context.turn_request_state.entries = compact_result.entries;
                runtime.lock().auto_compact_consecutive_failures = 0;
                if let Some(logger) = &logger {
                    logger.info(
                        "Auto compact completed",
                        Some(&trace_log_context(
                            turn_trace_context,
                            base(json!({
                                "event": "compact.auto.completed",
                                "compactReason": context.compact_reason,
                                "modelStepIndex": context.model_step_index,
                                "module": "core.runtime",
                                "phase": context.phase,
                            })),
                        )),
                    );
                }
                Ok(AutoCompactOutcome::Compacted)
            }
            Err(error) => {
                if is_turn_cancellation_error(&error, abort_signal) {
                    return Err(error);
                }
                let failure_count = {
                    let mut internal = runtime.lock();
                    internal.auto_compact_consecutive_failures += 1;
                    internal.auto_compact_consecutive_failures
                };
                if let Some(logger) = &logger {
                    logger.warn(
                        "Auto compact failed",
                        Some(&trace_log_context(
                            turn_trace_context,
                            base(json!({
                                "errorMessage": error.message(),
                                "event": "compact.auto.failed",
                                "failureCount": failure_count,
                                "compactReason": context.compact_reason,
                                "modelStepIndex": context.model_step_index,
                                "module": "core.runtime",
                                "phase": context.phase,
                            })),
                        )),
                    );
                }
                Ok(AutoCompactOutcome::Failed)
            }
        }
    }

    /// `reactiveCompactAfterContextExceeded(originalError, turnTraceContext, events,
    /// abortSignal, context)`.
    pub fn reactive_compact_after_context_exceeded(
        runtime: &AgentRuntime,
        original_error: &RuntimeError,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        abort_signal: Option<&CancelToken>,
        context: &mut ReactiveCompactLoopContext,
    ) -> Result<CompactAttemptOutcome, RuntimeError> {
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;

        let (compact_disabled, logger) = {
            let internal = runtime.lock();
            (
                internal
                    .config
                    .compact
                    .as_ref()
                    .and_then(|compact| compact.enabled)
                    == Some(false),
                internal.logger.clone(),
            )
        };
        if compact_disabled {
            if let Some(logger) = &logger {
                logger.warn(
                    "Reactive compact skipped because compact is disabled",
                    Some(&trace_log_context(
                        turn_trace_context,
                        json!({
                            "errorMessage": original_error.message(),
                            "event": "compact.reactive.skipped",
                            "modelStepIndex": context.model_step_index,
                            "module": "core.runtime",
                            "rapidRefillCount": context.rapid_refill_count,
                            "reason": "disabled",
                        }),
                    )),
                );
            }
            return Ok(CompactAttemptOutcome::Skipped);
        }

        let active_entries = context
            .active_entries
            .clone()
            .unwrap_or_else(|| context.turn_request_state.entries.clone());
        let active_projection = build_runtime_provider_request_messages(
            &provider_request_host(runtime),
            MessageProjectionInput {
                entries: &active_entries,
                apply_cache_control: Some(false),
                skip_cache_write: None,
                model: context.model.as_ref(),
                loaded_tool_call_ids: None,
            },
        )?;
        let active_messages = &active_projection.messages;
        let source_entries = &active_projection.source_entries;
        let compact_messages = compact_model_messages(active_messages);
        if !has_enough_messages_to_compact(&compact_messages) {
            if let Some(logger) = &logger {
                logger.warn(
                    "Reactive compact skipped because there is not enough history",
                    Some(&trace_log_context(
                        turn_trace_context,
                        json!({
                            "errorMessage": original_error.message(),
                            "event": "compact.reactive.skipped",
                            "messageCount": active_messages.len(),
                            "modelStepIndex": context.model_step_index,
                            "module": "core.runtime",
                            "rapidRefillCount": context.rapid_refill_count,
                            "reason": "not_enough_messages",
                        }),
                    )),
                );
            }
            return Ok(CompactAttemptOutcome::Skipped);
        }

        let token_override = build_provider_usage_token_override(active_messages, source_entries);
        let context_window = context.model.properties().context_window;

        if let Some(logger) = &logger {
            logger.warn(
                "Reactive compact started after model context overflow",
                Some(&trace_log_context(
                    turn_trace_context,
                    json!({
                        "errorMessage": original_error.message(),
                        "event": "compact.reactive.started",
                        "messageCount": active_messages.len(),
                        "modelStepIndex": context.model_step_index,
                        "module": "core.runtime",
                        "rapidRefillCount": context.rapid_refill_count,
                        "tokenCount": estimate_message_tokens(&compact_messages),
                    }),
                )),
            );
        }

        let compact_result = compact_active_conversation(
            runtime,
            None,
            turn_trace_context,
            events,
            Some(CompactActiveConversationOptions {
                abort_signal: abort_signal.cloned(),
                compact_context_telemetry: Some(CompactContextTelemetry {
                    input_tokens: token_override
                        .as_ref()
                        .map(|token_override| token_override.token_count)
                        .unwrap_or_else(|| estimate_message_tokens(&compact_messages)),
                    // `contextWindow` is an unsigned integer here: finite, and positive
                    // unless zero.
                    policy_context_window_tokens: if context_window > 0 {
                        context_window as i64
                    } else {
                        DEFAULT_COMPACT_CONTEXT_WINDOW
                    },
                    threshold_tokens: None,
                    token_source: if token_override.is_some() {
                        CompactTokenSource::ProviderUsage
                    } else {
                        CompactTokenSource::Estimate
                    },
                }),
                compact_reason: Some(CompactReason::ProviderOverflow),
                initial_prompt_too_long_cause: Some(original_error.clone()),
                phase: Some(CompactPhase::Reactive),
                trigger: Some(CompactTrigger::Reactive),
                agent_listing_tools: listing_names(context.agent_listing_tools.clone()),
                active_entries: Some(active_entries),
                get_continuation_tools: context.get_continuation_tools.clone(),
                model: Some(context.model.clone()),
                ..CompactActiveConversationOptions::default()
            }),
        );
        match compact_result {
            Ok(compact_result) => {
                if compact_result.outcome == CompactAttemptOutcome::Skipped {
                    return Ok(CompactAttemptOutcome::Skipped);
                }
                context.turn_request_state.entries = compact_result.entries;
                runtime.lock().auto_compact_consecutive_failures = 0;
                if let Some(logger) = &logger {
                    logger.info(
                        "Reactive compact completed; retrying model request",
                        Some(&trace_log_context(
                            turn_trace_context,
                            json!({
                                "event": "compact.reactive.completed",
                                "modelStepIndex": context.model_step_index,
                                "module": "core.runtime",
                                "rapidRefillCount": context.rapid_refill_count,
                            }),
                        )),
                    );
                }
                Ok(CompactAttemptOutcome::Compacted)
            }
            Err(error) => {
                if is_turn_cancellation_error(&error, abort_signal) {
                    return Err(error);
                }
                let failure_count = {
                    let mut internal = runtime.lock();
                    internal.auto_compact_consecutive_failures += 1;
                    internal.auto_compact_consecutive_failures
                };
                if let Some(logger) = &logger {
                    logger.warn(
                        "Reactive compact failed after model context overflow",
                        Some(&trace_log_context(
                            turn_trace_context,
                            json!({
                                "errorMessage": error.message(),
                                "event": "compact.reactive.failed",
                                "failureCount": failure_count,
                                "modelStepIndex": context.model_step_index,
                                "module": "core.runtime",
                                "rapidRefillCount": context.rapid_refill_count,
                            }),
                        )),
                    );
                }
                Ok(CompactAttemptOutcome::Failed)
            }
        }
    }
}
