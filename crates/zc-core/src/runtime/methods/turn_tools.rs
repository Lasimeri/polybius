//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-tools.ts` (298 lines):
//! `executeToolCallsForModelStep`, the tool calls of one model step (pending parts, schedule,
//! execution, settlement, the stop-turn tool control and the step finish). Written, not compiled
//! (wrapped).
//!
//! Differences, each forced by the port:
//! - No trait method declares it; the free function takes the runtime, the loop state and
//!   `ExecuteToolCallsForModelStepOptions`, and returns the `ModelStepResult` of
//!   `turn_model_step.rs` (`"continue" | "break"`).
//! - `onBatchStart` is an `Arc<dyn Fn + Send + Sync>` (`ExecuteToolsBatchStart`): the tool parts
//!   it updates are shared (`Arc<Mutex<HashMap>>`) and the ledger events it emits go to a shared
//!   list that is appended to `state.events` right after the execution returns and before
//!   `execution.events` (the original pushes them into `state.events` at once; no other push
//!   into `state.events` happens between them, so the order is the same).
//! - `state.model` is never absent in the port (`Arc<dyn Model>`), so the original's "requires the
//!   loop Model" throw cannot happen.
//!
//! - A rejected turn machine transition (`Result<TurnState, Box<CoreError>>`) is thrown as the
//!   `CoreError`, as the original's transition throws.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::events::stream_recovery_events::{
    StreamingToolExecutionTiming as ExecutionTiming, StreamingToolLedgerStatus as LedgerStatus,
};
use zc_contracts::interfaces::shared::{MessageId, create_part_id};
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::index::ModelToolCall;
use zc_contracts::tools::tool_search::ToolSearchExecutionContext;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};

use crate::agent::message_history::ToolCallInput;
use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
use crate::agent::turn_state::ToolCall;
use crate::agent::turn_state::TurnResultType;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::index::to_record_input;
use crate::runtime::helpers::streaming_tool_ledger::{
    EmitLedgerUpdateOptions, emit_streaming_tool_ledger_update,
};
use crate::runtime::internal_methods::{
    FallbackPendingGuidesToQueueOptions, GuideFallbackReasonCode,
};
use crate::runtime::methods::message_persistence::persist_part;
use crate::runtime::methods::resume::to_schedule_state;
use crate::runtime::methods::steering::fallback_pending_guides_to_queue;
use crate::runtime::methods::streaming_tool_synthetic_result::emit_synthetic_streamed_tool_error;
use crate::runtime::methods::tool_part_metadata::mcp_tool_part_metadata;
use crate::runtime::methods::tool_part_persistence::{
    PersistPendingToolPartOptions, persist_pending_tool_part,
    project_tool_name_for_non_empty_boundary,
};
use crate::runtime::methods::tool_result_settlement::{
    SettleToolResultsOptions, ToolResultPart, settle_tool_results,
};
use crate::runtime::methods::tools::{emit_tool_scheduled_events, execute_tools, schedule_tools};
use crate::runtime::methods::turn_guide_drain::drain_inline_guide_for_next_request;
use crate::runtime::methods::turn_loop_state::{
    RegularTurnLoopState, is_automation_mutation_restricted_turn,
    is_off_peak_create_restricted_turn, record_completed_tool_batch,
};
use crate::runtime::methods::turn_model_step::ModelStepResult;
use crate::runtime::methods::turn_step_finish::{
    PersistToolModelStepFinishOptions, persist_tool_model_step_finish,
};
use crate::runtime::methods::turn_tool_warnings::{
    HandleToolCallAnomalyWarningsOptions, handle_tool_call_anomaly_warnings,
};
use crate::runtime::types::{
    ExecuteToolsOptions, RuntimeError, RuntimeModelTextResult, StreamedToolExecutionResult,
};
use crate::tool::types::{ToolExecutionResult, ToolExecutionTurnControlReason};
use zc_contracts::errors::index::CoreError;

/// The options of [`execute_tool_calls_for_model_step`].
pub struct ExecuteToolCallsForModelStepOptions<'a> {
    /// `toolSearch?`.
    pub tool_search: Option<ToolSearchExecutionContext>,
    /// `assistantCreatedAt`.
    pub assistant_created_at: i64,
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `modelTraceContext`.
    pub model_trace_context: TraceContext,
    /// `result`.
    pub result: &'a RuntimeModelTextResult,
    /// `streamedToolResults?`.
    pub streamed_tool_results: Vec<StreamedToolExecutionResult>,
    /// `toolCalls`.
    pub tool_calls: Vec<ToolCallInput>,
}

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

/// A log call's plain object context (no trace fields, as the original's literal).
fn plain_context(fields: Value) -> LogContext {
    serde_json::from_value(fields).unwrap_or_default()
}

/// A rejected turn machine transition (`CoreError`) as the runtime sees it. Takes the box the
/// transitions return, so it is the `map_err` argument itself.
#[allow(clippy::boxed_local)]
fn transition_error(error: Box<CoreError>) -> RuntimeError {
    RuntimeError::from(*error)
}

/// `{ assistantMessageId, toolCall, status, ... }` with every other field absent.
fn ledger_update<'a>(
    assistant_message_id: &MessageId,
    tool_call: &'a ToolCall,
    status: LedgerStatus,
    input: Option<Map<String, Value>>,
) -> EmitLedgerUpdateOptions<'a> {
    EmitLedgerUpdateOptions {
        assistant_message_id: assistant_message_id.clone(),
        tool_call,
        status,
        input,
        started_at: None,
        committed_at: None,
        result_part_id: None,
        recovery_anchor_id: None,
        blocked_reason: None,
        execution_timing: None,
    }
}

/// `executeToolCallsForModelStep(state, options)`.
pub fn execute_tool_calls_for_model_step(
    runtime: &AgentRuntime,
    state: &mut RegularTurnLoopState,
    options: ExecuteToolCallsForModelStepOptions<'_>,
) -> Result<ModelStepResult, RuntimeError> {
    let model = Arc::clone(&state.model);
    let core_tool_calls: Vec<ToolCall> = options
        .tool_calls
        .iter()
        .map(|tc| ToolCall {
            base: ModelToolCall {
                id: tc.id.clone(),
                // Model step admission already checked types/ids; the recoverable raw blank
                // name is kept so that the executor goes the registry-miss way instead of
                // taking a storage placeholder for a real tool.
                name: tc.name.clone(),
                input: tc.input.clone(),
                provider_executed: None,
            },
            model_call_wrapper: tc.model_call_wrapper,
        })
        .collect();
    // `new Map(entries)`: the last entry of a repeated id wins.
    let mut streamed_results_by_id: HashMap<String, StreamedToolExecutionResult> = HashMap::new();
    for entry in &options.streamed_tool_results {
        streamed_results_by_id.insert(entry.tool_call_id.to_string(), entry.clone());
    }
    let mut tool_call_by_id: HashMap<String, ToolCall> = HashMap::new();
    for tool_call in &core_tool_calls {
        tool_call_by_id.insert(tool_call.id.clone(), tool_call.clone());
    }
    let tool_parts: Arc<Mutex<HashMap<String, ToolResultPart>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let (registry, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.registry.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let mcp_metadata_of = |name: &str| {
        mcp_tool_part_metadata(
            registry
                .get_metadata(name)
                .and_then(|metadata| metadata.mcp_presentation)
                .as_ref(),
        )
    };
    for (declaration_index, tool_call) in core_tool_calls.iter().enumerate() {
        if let Some(streamed) = streamed_results_by_id.get(&tool_call.id) {
            lock(&tool_parts).insert(
                tool_call.id.clone(),
                ToolResultPart {
                    declaration_index,
                    part_id: streamed.part_id.clone(),
                    input: streamed.input.clone(),
                    started_at: streamed.result.started_at,
                },
            );
            if streamed.ledger_recorded == Some(false) {
                persist_pending_tool_part(
                    runtime,
                    PersistPendingToolPartOptions {
                        assistant_message_id: options.assistant_message_id.clone(),
                        declaration_index: declaration_index as i64,
                        input: streamed.input.clone(),
                        part_id: streamed.part_id.clone(),
                        tool_call,
                        trace_context: options.model_trace_context.clone(),
                        model: Arc::clone(&model),
                        metadata: mcp_metadata_of(&tool_call.name),
                    },
                )?;
                emit_streaming_tool_ledger_update(
                    runtime,
                    &mut state.events,
                    &options.model_trace_context,
                    EmitLedgerUpdateOptions {
                        execution_timing: Some(ExecutionTiming::DuringStream),
                        ..ledger_update(
                            &options.assistant_message_id,
                            tool_call,
                            LedgerStatus::ToolCallClosed,
                            Some(streamed.input.clone()),
                        )
                    },
                )?;
                emit_synthetic_streamed_tool_error(
                    runtime,
                    &mut state.events,
                    &options.model_trace_context,
                    &streamed.result,
                )?;
            }
            continue;
        }
        let part_id = create_part_id(None);
        let normalized_input = to_record_input(&tool_call.input);
        lock(&tool_parts).insert(
            tool_call.id.clone(),
            ToolResultPart {
                declaration_index,
                part_id: part_id.clone(),
                input: normalized_input.clone(),
                started_at: now_ms(),
            },
        );
        persist_pending_tool_part(
            runtime,
            PersistPendingToolPartOptions {
                assistant_message_id: options.assistant_message_id.clone(),
                declaration_index: declaration_index as i64,
                input: normalized_input.clone(),
                part_id,
                tool_call,
                trace_context: options.model_trace_context.clone(),
                model: Arc::clone(&model),
                metadata: mcp_metadata_of(&tool_call.name),
            },
        )?;
        emit_streaming_tool_ledger_update(
            runtime,
            &mut state.events,
            &options.model_trace_context,
            ledger_update(
                &options.assistant_message_id,
                tool_call,
                LedgerStatus::ToolCallClosed,
                Some(normalized_input),
            ),
        )?;
    }

    // Once the assistant tool_use is in history, a Stop cannot throw before the tool results
    // exist. The aborted signal goes on to the executor, whose cancellation path makes a
    // ToolCancelled result for each tool call; the turn loop then sees the abort.
    let schedule = schedule_tools(runtime, &core_tool_calls)?;
    state.turn_machine = TurnMachineImpl::new(
        state
            .turn_machine
            .schedule_tools(&core_tool_calls, to_schedule_state(runtime, &schedule))
            .map_err(transition_error)?,
    );
    let pending_tool_calls: Vec<ToolCall> = core_tool_calls
        .iter()
        .filter(|tool_call| !streamed_results_by_id.contains_key(&tool_call.id))
        .cloned()
        .collect();
    let mut pending_execution_results: Vec<ToolExecutionResult> = Vec::new();
    state.turn_machine = TurnMachineImpl::new(
        state
            .turn_machine
            .start_tool_execution()
            .map_err(transition_error)?,
    );
    if !pending_tool_calls.is_empty() {
        let pending_schedule = if pending_tool_calls.len() == core_tool_calls.len() {
            schedule.clone()
        } else {
            schedule_tools(runtime, &pending_tool_calls)?
        };
        let scheduled_events = emit_tool_scheduled_events(
            runtime,
            &pending_tool_calls,
            &pending_schedule,
            &options.assistant_message_id,
            &options.model_trace_context,
        )?;
        state.events.extend(scheduled_events);
        for tool_call in &pending_tool_calls {
            let input = lock(&tool_parts)
                .get(&tool_call.id)
                .map(|part| part.input.clone());
            emit_streaming_tool_ledger_update(
                runtime,
                &mut state.events,
                &options.model_trace_context,
                ledger_update(
                    &options.assistant_message_id,
                    tool_call,
                    LedgerStatus::ToolQueued,
                    input,
                ),
            )?;
        }

        if let Some(logger) = logger.as_ref() {
            logger.debug(
                    "Executing tools",
                    Some(&plain_context(json!({
                        "streamedToolCallCount": streamed_results_by_id.len(),
                        "toolCallCount": pending_tool_calls.len(),
                        "tools": pending_tool_calls.iter().map(|tc| tc.name.clone()).collect::<Vec<_>>(),
                    }))),
                );
        }
        let batch_events: Arc<Mutex<Vec<SessionEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let on_batch_start = {
            let runtime_weak = runtime.weak();
            let abort_signal = state.turn_abort_signal.clone();
            let tool_call_by_id = tool_call_by_id.clone();
            let tool_parts = Arc::clone(&tool_parts);
            let batch_events = Arc::clone(&batch_events);
            let registry = registry.clone();
            let session_id = session_id.clone();
            let assistant_message_id = options.assistant_message_id.clone();
            let trace_context = options.model_trace_context.clone();
            move |tool_call_ids: &[String]| -> Result<(), RuntimeError> {
                // A cancelled batch still gets cancelled results from the executor, but tool
                // parts that never entered a handler must not be marked running.
                if abort_signal.is_cancelled() {
                    return Ok(());
                }
                let Some(runtime) = runtime_weak.upgrade() else {
                    return Ok(());
                };
                for tool_call_id in tool_call_ids {
                    let Some(tool_call) = tool_call_by_id.get(tool_call_id) else {
                        continue;
                    };
                    let persisted = {
                        let mut parts = lock(&tool_parts);
                        let Some(persisted) = parts.get_mut(&tool_call.id) else {
                            continue;
                        };
                        persisted.started_at = now_ms();
                        persisted.clone()
                    };
                    let projected_tool_name =
                        project_tool_name_for_non_empty_boundary(&tool_call.name);
                    let mut metadata = projected_tool_name.metadata.clone().unwrap_or_default();
                    if let Some(wrapper) = tool_call.model_call_wrapper.as_ref() {
                        metadata.insert("modelCallWrapper".to_string(), json!(wrapper));
                    }
                    persist_part(
                        &runtime,
                        &serde_json::from_value(json!({
                            "id": persisted.part_id,
                            "sessionID": session_id,
                            "messageID": assistant_message_id,
                            "type": "tool",
                            "callID": tool_call.id,
                            "declarationIndex": persisted.declaration_index,
                            "tool": projected_tool_name.tool_name,
                            "metadata": metadata,
                            "state": {
                                "status": "running",
                                "input": persisted.input,
                                "title": projected_tool_name.tool_name,
                                "metadata": mcp_tool_part_metadata(
                                    registry
                                        .get_metadata(&tool_call.name)
                                        .and_then(|metadata| metadata.mcp_presentation)
                                        .as_ref(),
                                )
                                .map_or_else(|| json!({}), |metadata| json!(metadata)),
                                "time": { "start": persisted.started_at },
                            },
                        }))
                        .map_err(|error| RuntimeError::new(error.to_string()))?,
                        &trace_context,
                        None,
                    )?;
                    emit_streaming_tool_ledger_update(
                        &runtime,
                        &mut lock(&batch_events),
                        &trace_context,
                        EmitLedgerUpdateOptions {
                            started_at: Some(persisted.started_at),
                            ..ledger_update(
                                &assistant_message_id,
                                tool_call,
                                LedgerStatus::ToolStarted,
                                Some(persisted.input.clone()),
                            )
                        },
                    )?;
                }
                Ok(())
            }
        };
        let execution = execute_tools(
            runtime,
            &pending_tool_calls,
            &pending_schedule,
            Some(ExecuteToolsOptions {
                automation_turn: Some(is_automation_mutation_restricted_turn(state)),
                off_peak_turn: Some(is_off_peak_create_restricted_turn(state)),
                signal: Some(state.turn_abort_signal.clone()),
                trace_context: Some(options.model_trace_context.clone()),
                subagent_model_override: state.subagent_model_override.clone(),
                model: Some(Arc::clone(&state.model)),
                tool_search: options.tool_search.clone(),
                on_batch_start: Some(Arc::new(on_batch_start)),
            }),
        );
        state.events.append(&mut lock(&batch_events));
        let execution = execution?;
        pending_execution_results = execution.results;
        state.events.extend(execution.events);
    }
    let mut result_by_id: HashMap<String, ToolExecutionResult> = HashMap::new();
    for streamed in streamed_results_by_id.values() {
        result_by_id.insert(
            streamed.result.tool_call_id.clone(),
            streamed.result.clone(),
        );
    }
    for pending in pending_execution_results {
        result_by_id.insert(pending.tool_call_id.clone(), pending);
    }
    let results: Vec<ToolExecutionResult> = core_tool_calls
        .iter()
        .filter_map(|tool_call| result_by_id.get(&tool_call.id).cloned())
        .collect();
    let tool_parts_snapshot = lock(&tool_parts).clone();
    settle_tool_results(
        runtime,
        state,
        SettleToolResultsOptions {
            assistant_message_id: options.assistant_message_id.clone(),
            model_trace_context: options.model_trace_context.clone(),
            results: results.clone(),
            tool_parts: &tool_parts_snapshot,
            tool_call_by_id: &tool_call_by_id,
            streamed_results_by_id: &streamed_results_by_id,
        },
    )?;

    let step_finish = || PersistToolModelStepFinishOptions {
        assistant_created_at: options.assistant_created_at,
        assistant_message_id: options.assistant_message_id.clone(),
        model_trace_context: options.model_trace_context.clone(),
        result: options.result,
    };
    let stop_turn_result = results.iter().find(|result| {
        result
            .turn_control
            .as_ref()
            .is_some_and(|control| control.stop_turn_after_result)
    });
    if let Some(stop_turn_result) = stop_turn_result {
        persist_tool_model_step_finish(runtime, state, step_finish())?;
        let reason = stop_turn_result
            .turn_control
            .as_ref()
            .map(|control| control.reason);
        if reason == Some(ToolExecutionTurnControlReason::AutomationCreateLimit) {
            // Only the user can free a slot after the limit error. Handing the ordinary error
            // on to the model made it loop List/Delete/Create and even try Bash to get round
            // it. The current turn keeps only one text closing.
            state.automation_create_limit_reached = Some(true);
            record_completed_tool_batch(state);
            if let Some(logger) = logger.as_ref() {
                logger.info(
                    "Automation create limit switched turn to text-only response",
                    Some(&plain_context(json!({
                        "event": "automation.create_limit.text_only_continuation",
                        "module": "core.runtime",
                        "reason": reason,
                        "status": "completed",
                        "toolCallId": stop_turn_result.tool_call_id,
                        "toolName": stop_turn_result.tool_name,
                    }))),
                );
            }
            return Ok(ModelStepResult::Continue);
        }
        if let Some(active_turn) = state.active_turn.as_ref() {
            fallback_pending_guides_to_queue(
                runtime,
                FallbackPendingGuidesToQueueOptions {
                    active_turn,
                    events: Some(&mut state.events),
                    reason_code: GuideFallbackReasonCode::NoToolBoundary,
                    trace_context: state.turn_trace_context.clone(),
                },
            )?;
        }
        if let Some(logger) = logger.as_ref() {
            logger.info(
                "Tool result requested turn stop",
                Some(&plain_context(json!({
                    "event": "tool.turn_control.stop",
                    "module": "core.runtime",
                    "reason": reason,
                    "status": "completed",
                    "toolCallId": stop_turn_result.tool_call_id,
                    "toolName": stop_turn_result.tool_name,
                }))),
            );
        }
        if let Some(active_turn) = state.active_turn.as_mut() {
            active_turn.steerable = false;
        }
        state.turn_machine = TurnMachineImpl::new(
            state
                .turn_machine
                .complete(&state.model_response, Some(TurnResultType::Success))
                .map_err(transition_error)?,
        );
        return Ok(ModelStepResult::Break);
    }

    handle_tool_call_anomaly_warnings(
        runtime,
        state,
        HandleToolCallAnomalyWarningsOptions {
            model_trace_context: &options.model_trace_context,
            tool_calls: &options.tool_calls,
        },
    )?;
    persist_tool_model_step_finish(runtime, state, step_finish())?;
    if !core_tool_calls.is_empty() && results.len() == core_tool_calls.len() {
        state.completed_real_tool_result_batch = true;
    }
    drain_inline_guide_for_next_request(runtime, state)?;
    record_completed_tool_batch(state);
    if let Some(logger) = logger.as_ref() {
        let count = runtime.lock().message_history.get_message_count();
        logger.debug(
            "After inject, message count",
            Some(&plain_context(json!({
                "compactToolTurnsSinceLastCompact": state
                    .compact_tracking
                    .as_ref()
                    .map(|tracking| tracking.tool_turns_since_compact),
                "count": count,
                "reactiveCompactAttemptedInCurrentModelStep":
                    state.reactive_compact_attempted_in_current_model_step,
            }))),
        );
    }
    Ok(ModelStepResult::Continue)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
