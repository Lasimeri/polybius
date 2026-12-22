//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/streaming-tool-coordinator.ts`
//! (426 lines): the coordinator that admits the tool calls of a model stream, runs the
//! read-only, concurrency-safe ones while the stream is still open, and settles them when the
//! stream fails, falls back to another model or is abandoned. Written, not compiled (wrapped).
//!
//! Differences, each forced by the port:
//! - A streamed execution is a thread (`std::thread::spawn`) holding the runtime through
//!   `AgentRuntime::weak`; its promise is a `HandleSlot` (a mutex and a condvar), awaited whole
//!   by `drain` and raced against a 250 ms timer by `abandon` / settlement. The timer loses by
//!   being dropped before the result is handed out (the original's `clearTimeout` in `finally`
//!   runs in the same tick as the resolution).
//! - `state.events` is the step's array in the original, written by the stream threads too. Here
//!   the coordinator lends a shared list (`lend_events`) to the model request and to its stream
//!   threads and hands every event back into `state.events` in arrival order
//!   (`reclaim_events`): after the request and at the end of `drain`, `abandon`,
//!   `recover_from_model_failure` and `settle_for_model_fallback`.
//! - The state a streamed execution reads (`subagentModelOverride`, `model`, the two
//!   restricted-turn flags, the turn abort signal) is captured when the coordinator is created;
//!   the original reads the same fields of the same state, which no code changes while a request
//!   is open.
//! - `AbortController` is a child `CancelToken` of the turn signal (the abort listener and its
//!   removal are the child link and its guard).
//!
//! - The original's one `ToolCall` shape is three Rust types: the model's `ModelToolCall` (the
//!   public `admit`/`accept`/`drain`), the admission's `ExecutableToolCall` (kept per accepted
//!   call) and the runtime's `ToolCall` (executor, ledger); `providerExecuted` is carried back
//!   from the model's call where the original's spread keeps it.
//! - `abortController.abort()` cancels with the default AbortError message.
//! - The original's calls run up to their scheduled events one after the other: in every recorded
//!   stream with two or three calls (lanes/t23/order_probe_original.out) the scheduled event of a
//!   call stands before the next call is even accepted. Here each accepted call carries a latch
//!   that is set once its scheduled events are out, or when it ends without them, and the next
//!   call waits for it ahead of its pending part. The tools themselves run side by side.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::CoreError;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::events::stream_recovery_events::{
    StreamingToolExecutionTiming as ExecutionTiming, StreamingToolLedgerStatus as LedgerStatus,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, ToolCallId, create_part_id};
use zc_contracts::interfaces::subagent_port::SubagentModelOverride;
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::index::{ModelToolCall, ModelUsage};
use zc_contracts::model::model::Model;
use zc_contracts::tools::contract::ToolSideEffectScope;
use zc_contracts::tools::tool_search::ToolSearchExecutionContext;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::cancel::{CancelGuard, CancelToken};
use zc_rt::{CancelReason, Clock, Latch, SystemClock};

use crate::agent::message_history::{
    MessageModelIdentity, RuntimeMessageEntry, ToolCallInput, create_runtime_assistant_entry,
};
use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
use crate::agent::turn_state::ToolCall;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::index::{throw_if_turn_aborted, to_record_input};
use crate::runtime::helpers::model_tool_call_validation::{
    ModelToolCallValidationContext, ModelToolCallValidationModel, require_runtime_tool_call_name,
};
use crate::runtime::helpers::streaming_tool_ledger::{
    EmitLedgerUpdateOptions, emit_streaming_tool_ledger_update,
};
use crate::runtime::methods::message_persistence::persist_part;
use crate::runtime::methods::streaming_recovery::{
    EmitStreamRecoveryOptions, RecoverPartialAssistantOutputFailureInput,
    StreamRecoveryRetryDetails, begin_stream_recovery_attempt, emit_stream_recovery_retry_events,
    emit_stream_recovery_started, has_stream_recovery_budget,
    recover_partial_assistant_output_failure,
};
use crate::runtime::methods::streaming_tool_synthetic_result::{
    SyntheticStreamedToolResultReason, create_synthetic_streamed_tool_result,
};
use crate::runtime::methods::tool_part_metadata::mcp_tool_part_metadata;
use crate::runtime::methods::tool_part_persistence::{
    PersistPendingToolPartOptions, persist_pending_tool_part,
};
use crate::runtime::methods::tools::{emit_tool_scheduled_events, execute_tools, schedule_tools};
use crate::runtime::methods::turn_loop_state::{
    RegularTurnLoopState, is_automation_mutation_restricted_turn,
    is_off_peak_create_restricted_turn, record_model_history_round,
};
use crate::runtime::methods::turn_output_token_continuation::on_runtime::commit_turn_request_entries;
use crate::runtime::methods::turn_tools::{
    ExecuteToolCallsForModelStepOptions, execute_tool_calls_for_model_step,
};
use crate::runtime::types::{
    ExecuteToolsOptions, ModelStreamingMode, RuntimeError, RuntimeModelTextResult,
    StreamedToolExecutionResult, StreamingToolExecutionMode,
};
use crate::tool::deferred_call::{ResolvedDeferredToolCall, resolve_deferred_tool_call};
use crate::tool::types::ExecutableToolCall;

/// A log call's plain object context (no trace fields, as the original's literal).
fn plain_context(fields: Value) -> LogContext {
    serde_json::from_value(fields).unwrap_or_default()
}

/// A thrown `CoreError` (turn machine transition, abort check, name check). Takes the box the
/// callees return, so it is the `map_err` argument itself.
#[allow(clippy::boxed_local)]
fn core_error(error: Box<CoreError>) -> RuntimeError {
    RuntimeError::from(*error)
}

/// The model's call as the admission's `ExecutableToolCall` (no wrapper on a model call).
fn executable_of(call: &ModelToolCall) -> ExecutableToolCall {
    ExecutableToolCall {
        model_call_wrapper: None,
        id: call.id.clone(),
        name: call.name.clone(),
        input: call.input.clone(),
    }
}

/// An admitted call as the model's `ModelToolCall` (`{ ...call, name, input }`: the
/// original spread keeps `providerExecuted`).
fn model_call_of(call: &ExecutableToolCall, provider_executed: Option<bool>) -> ModelToolCall {
    ModelToolCall {
        id: call.id.clone(),
        name: call.name.clone(),
        input: call.input.clone(),
        provider_executed,
    }
}

/// An admitted call as the runtime's `ToolCall` (the executor and the ledger take it).
fn agent_call_of(call: &ExecutableToolCall) -> ToolCall {
    ToolCall {
        base: model_call_of(call, None),
        model_call_wrapper: call.model_call_wrapper,
    }
}

/// An admitted call as the history's `ToolCallInput`.
fn tool_call_input_of(call: &ExecutableToolCall) -> ToolCallInput {
    ToolCallInput {
        model_call_wrapper: call.model_call_wrapper,
        id: call.id.clone(),
        name: call.name.clone(),
        input: call.input.clone(),
    }
}

/// `{ assistantMessageId, toolCall, status, executionTiming: "during_stream", ... }` with
/// every other field absent.
fn during_stream_update<'a>(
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
        execution_timing: Some(ExecutionTiming::DuringStream),
    }
}

/// `STREAMING_TOOL_CANCEL_DRAIN_TIMEOUT_MS`.
pub const STREAMING_TOOL_CANCEL_DRAIN_TIMEOUT_MS: u64 = 250;
/// `STREAMING_TOOL_EXECUTION_MODE`.
pub const STREAMING_TOOL_EXECUTION_MODE: &str = "readOnly";

/// `abandon(reason: "cancelled" | "model_failed")`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbandonReason {
    /// `"cancelled"`.
    Cancelled,
    /// `"model_failed"`.
    ModelFailed,
}

impl AbandonReason {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            AbandonReason::Cancelled => "cancelled",
            AbandonReason::ModelFailed => "model_failed",
        }
    }
}

/// The options of [`create_streaming_tool_coordinator`].
pub struct CreateStreamingToolCoordinatorOptions {
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `toolSearch?`.
    pub tool_search: Option<ToolSearchExecutionContext>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `recoverFromModelFailure`'s `recoveryOptions`.
#[derive(Clone, Debug, Default)]
pub struct RecoverFromModelFailureOptions {
    /// `failedRequestId?`.
    pub failed_request_id: Option<String>,
}

/// One `Promise<StreamedToolExecutionResult | undefined>` of `handles`.
struct HandleSlot {
    value: Mutex<Option<Option<StreamedToolExecutionResult>>>,
    ready: Condvar,
}

impl HandleSlot {
    fn new() -> Arc<HandleSlot> {
        Arc::new(HandleSlot {
            value: Mutex::new(None),
            ready: Condvar::new(),
        })
    }

    fn settle(&self, value: Option<StreamedToolExecutionResult>) {
        let mut slot = lock(&self.value);
        if slot.is_none() {
            *slot = Some(value);
        }
        drop(slot);
        self.ready.notify_all();
    }

    /// `await handle`.
    fn wait(&self) -> Option<StreamedToolExecutionResult> {
        let mut slot = lock(&self.value);
        loop {
            if let Some(value) = slot.as_ref() {
                return value.clone();
            }
            slot = self
                .ready
                .wait(slot)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// `raceWithTimeout(handle, timeoutMs)`: `None` when the timer wins. The timer is a
    /// deadline local to this call, so it is gone (cleared) before the value is returned.
    fn wait_timeout(&self, timeout: Duration) -> Option<Option<StreamedToolExecutionResult>> {
        let deadline = Instant::now() + timeout;
        let mut slot = lock(&self.value);
        loop {
            if let Some(value) = slot.as_ref() {
                return Some(value.clone());
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            slot = self
                .ready
                .wait_timeout(slot, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The mutable closure state of the original's coordinator.
#[derive(Default)]
struct CoordinatorState {
    /// `handles` (insertion order kept: `Promise.allSettled(handles.values())`).
    handles: Vec<(String, Arc<HandleSlot>)>,
    /// `acceptedToolCalls` (insertion order kept: JS `Map`).
    accepted_tool_calls: Vec<(String, ResolvedDeferredToolCall)>,
    discarded_reasoning_bytes: usize,
    discarded_text_bytes: usize,
    abort_guard: Option<CancelGuard>,
    /// The latch of the call accepted last (port only): the next call waits for it.
    last_scheduled: Option<Latch>,
}

/// A call's own latch: set when this is dropped, on every way out of the call (its scheduled
/// events are out, an error, an abort, the runtime gone, a panic).
struct ScheduledLatch(Latch);

impl Drop for ScheduledLatch {
    fn drop(&mut self) {
        self.0.set();
    }
}

impl CoordinatorState {
    fn handle(&self, id: &str) -> Option<Arc<HandleSlot>> {
        self.handles
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, slot)| Arc::clone(slot))
    }
}

struct CoordinatorInner {
    runtime: std::sync::Weak<AgentRuntime>,
    options: CreateStreamingToolCoordinatorOptions,
    abort_controller: CancelToken,
    turn_abort_signal: CancelToken,
    subagent_model_override: Option<SubagentModelOverride>,
    state_model: Arc<dyn Model>,
    automation_turn: bool,
    off_peak_turn: bool,
    events: Arc<Mutex<Vec<SessionEvent>>>,
    state: Mutex<CoordinatorState>,
}

/// The object `createStreamingToolCoordinator` returns.
#[derive(Clone)]
pub struct StreamingToolCoordinator {
    inner: Arc<CoordinatorInner>,
}

/// `createStreamingToolCoordinator(runtime, state, options)`.
pub fn create_streaming_tool_coordinator(
    runtime: &AgentRuntime,
    state: &RegularTurnLoopState,
    options: CreateStreamingToolCoordinatorOptions,
) -> StreamingToolCoordinator {
    // `new AbortController()` + `addEventListener("abort", abortOnTurnCancel, { once })`.
    let abort_controller = CancelToken::new();
    let linked = abort_controller.clone();
    let abort_guard = state.turn_abort_signal.on_cancel(move |reason| {
        linked.cancel(reason.clone());
    });
    StreamingToolCoordinator {
        inner: Arc::new(CoordinatorInner {
            runtime: runtime.weak(),
            options,
            abort_controller,
            turn_abort_signal: state.turn_abort_signal.clone(),
            subagent_model_override: state.subagent_model_override.clone(),
            state_model: Arc::clone(&state.model),
            automation_turn: is_automation_mutation_restricted_turn(state),
            off_peak_turn: is_off_peak_create_restricted_turn(state),
            events: Arc::new(Mutex::new(Vec::new())),
            state: Mutex::new(CoordinatorState {
                abort_guard: Some(abort_guard),
                ..Default::default()
            }),
        }),
    }
}

/// The result of `prepareAcceptedToolSettlement`.
struct AcceptedToolSettlement {
    tool_calls: Vec<ExecutableToolCall>,
    streamed_tool_results: Vec<StreamedToolExecutionResult>,
}

impl StreamingToolCoordinator {
    /// Lends `state.events` to the model request and the stream threads (port only).
    pub fn lend_events(&self, events: &mut Vec<SessionEvent>) -> Arc<Mutex<Vec<SessionEvent>>> {
        lock(&self.inner.events).append(events);
        Arc::clone(&self.inner.events)
    }

    /// Hands every lent or streamed event back into `state.events` (port only).
    pub fn reclaim_events(&self, events: &mut Vec<SessionEvent>) {
        events.append(&mut lock(&self.inner.events));
    }

    /// `abortController.abort()`.
    fn abort(&self) {
        self.inner
            .abort_controller
            // `abort()` without a reason: the default AbortError's message.
            .cancel(CancelReason::Other(
                "This operation was aborted".to_string(),
            ));
    }

    /// `state.turnAbortSignal.removeEventListener("abort", abortOnTurnCancel)`.
    fn remove_abort_listener(&self) {
        lock(&self.inner.state).abort_guard.take();
    }

    /// The inner `admit(toolCall)`: the cached admission, or a new one.
    fn admit_inner(
        &self,
        runtime: &AgentRuntime,
        tool_call: &ModelToolCall,
    ) -> ResolvedDeferredToolCall {
        let mut coordinator = lock(&self.inner.state);
        if let Some((_, accepted)) = coordinator
            .accepted_tool_calls
            .iter()
            .find(|(id, _)| *id == tool_call.id)
        {
            return accepted.clone();
        }
        let registry = runtime.lock().registry.clone();
        let admission = resolve_deferred_tool_call(
            &executable_of(tool_call),
            self.inner.options.tool_search.as_ref(),
            registry.as_ref(),
        );
        coordinator
            .accepted_tool_calls
            .push((tool_call.id.to_string(), admission.clone()));
        admission
    }

    /// `admit: (toolCall) => admit(toolCall).call`.
    pub fn admit(&self, tool_call: ModelToolCall) -> ModelToolCall {
        match self.inner.runtime.upgrade() {
            Some(runtime) => model_call_of(
                &self.admit_inner(&runtime, &tool_call).call,
                tool_call.provider_executed,
            ),
            None => tool_call,
        }
    }

    /// `accept(toolCall)`.
    pub fn accept(&self, tool_call: ModelToolCall) {
        // Keep the empty name after the runtime admission, so a normal finish goes the
        // registry-miss way and a broken stream keeps the synthetic interrupted error.
        let normalized_tool_call = tool_call;
        if normalized_tool_call.provider_executed == Some(true) {
            return;
        }
        let Some(runtime) = self.inner.runtime.upgrade() else {
            return;
        };
        let admission = self.admit_inner(&runtime, &normalized_tool_call);
        let accepted_call = admission.call.clone();
        if admission.error.is_some()
            || !should_execute_tool_during_stream(
                &runtime,
                &model_call_of(&accepted_call, normalized_tool_call.provider_executed),
            )
        {
            return;
        }
        let id = normalized_tool_call.id.to_string();
        let (slot, previous, scheduled) = {
            let mut coordinator = lock(&self.inner.state);
            if coordinator.handle(&id).is_some() {
                return;
            }
            let slot = HandleSlot::new();
            coordinator.handles.push((id.clone(), Arc::clone(&slot)));
            let own = Latch::new();
            let previous = coordinator.last_scheduled.replace(own.clone());
            (slot, previous, ScheduledLatch(own))
        };
        // The model admission is already deduplicated; a read-only tool may persist first,
        // so the index must come from every local declaration.
        let declaration_index = lock(&self.inner.state).accepted_tool_calls.len() - 1;
        let inner = Arc::clone(&self.inner);
        let tool_name = normalized_tool_call.name.clone();
        std::thread::spawn(move || {
            // Owned by the thread from its first line, so that every way out sets it.
            let scheduled = scheduled;
            let Some(runtime) = inner.runtime.upgrade() else {
                slot.settle(None);
                return;
            };
            let outcome = execute_during_stream(
                &runtime,
                &inner,
                ExecuteDuringStreamOptions {
                    declaration_index,
                    previous,
                    scheduled,
                    tool_call: accepted_call,
                },
            );
            match outcome {
                Ok(result) => slot.settle(result),
                Err(error) => {
                    if let Some(logger) = runtime.lock().logger.clone() {
                        logger.warn(
                            "Streaming tool execution fell back to end-of-stream execution",
                            Some(&plain_context(json!({
                                "error": error.message(),
                                "event": "tool.streaming.execution_failed",
                                "module": "core.runtime",
                                "status": "failed",
                                "toolCallId": id,
                                "toolName": tool_name,
                            }))),
                        );
                    }
                    slot.settle(None);
                }
            }
        });
    }

    /// `abandon(reason)`.
    pub fn abandon(
        &self,
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        reason: AbandonReason,
    ) -> Result<(), RuntimeError> {
        self.abort();
        let status = match reason {
            AbandonReason::Cancelled => LedgerStatus::ToolCancelled,
            AbandonReason::ModelFailed => LedgerStatus::ToolAbandoned,
        };
        let (accepted, handles): (Vec<_>, Vec<_>) = {
            let coordinator = lock(&self.inner.state);
            (
                coordinator
                    .accepted_tool_calls
                    .iter()
                    .map(|(_, admission)| admission.call.clone())
                    .collect(),
                coordinator
                    .handles
                    .iter()
                    .map(|(_, slot)| Arc::clone(slot))
                    .collect(),
            )
        };
        self.reclaim_events(&mut state.events);
        // `Promise.all(...)`: every update is started before any rejection is observed.
        let mut first_error = None;
        for tool_call in &accepted {
            let tool_call = agent_call_of(tool_call);
            if let Err(error) = emit_streaming_tool_ledger_update(
                runtime,
                &mut state.events,
                &self.inner.options.trace_context,
                EmitLedgerUpdateOptions {
                    blocked_reason: Some(reason.as_str().to_owned()),
                    ..during_stream_update(
                        &self.inner.options.assistant_message_id,
                        &tool_call,
                        status,
                        None,
                    )
                },
            ) {
                first_error.get_or_insert(error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        // `raceWithTimeout(Promise.allSettled(handles.values()), 250)`: one timer for all.
        let deadline =
            Instant::now() + Duration::from_millis(STREAMING_TOOL_CANCEL_DRAIN_TIMEOUT_MS);
        for slot in &handles {
            let left = deadline.saturating_duration_since(Instant::now());
            if slot.wait_timeout(left).is_none() {
                break;
            }
        }
        self.reclaim_events(&mut state.events);
        self.remove_abort_listener();
        Ok(())
    }

    /// `drain(toolCalls)`.
    pub fn drain(
        &self,
        _runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        tool_calls: &[ModelToolCall],
    ) -> Result<Vec<StreamedToolExecutionResult>, RuntimeError> {
        let mut results = Vec::new();
        for tool_call in tool_calls {
            let Some(handle) = lock(&self.inner.state).handle(&tool_call.id.to_string()) else {
                continue;
            };
            if let Some(result) = handle.wait() {
                results.push(result);
            }
        }
        self.reclaim_events(&mut state.events);
        self.remove_abort_listener();
        Ok(results)
    }

    /// `recordReasoningDelta(text)`: UTF-8 byte length.
    pub fn record_reasoning_delta(&self, text: &str) {
        lock(&self.inner.state).discarded_reasoning_bytes += text.len();
    }

    /// `recordTextDelta(text)`: UTF-8 byte length.
    pub fn record_text_delta(&self, text: &str) {
        lock(&self.inner.state).discarded_text_bytes += text.len();
    }

    /// `prepareAcceptedToolSettlement()`.
    fn prepare_accepted_tool_settlement(&self) -> AcceptedToolSettlement {
        self.abort();
        let (tool_calls, handles): (Vec<ExecutableToolCall>, Vec<Option<Arc<HandleSlot>>>) = {
            let coordinator = lock(&self.inner.state);
            let calls: Vec<ExecutableToolCall> = coordinator
                .accepted_tool_calls
                .iter()
                .map(|(_, admission)| admission.call.clone())
                .collect();
            let handles = calls
                .iter()
                .map(|call| coordinator.handle(&call.id.to_string()))
                .collect();
            (calls, handles)
        };
        let settled_results = collect_completed_results(&handles);
        let streamed_tool_results = tool_calls
            .iter()
            .zip(&handles)
            .map(|(tool_call, handle)| {
                settled_results
                    .iter()
                    .find(|result| result.tool_call_id == tool_call.id)
                    .cloned()
                    .unwrap_or_else(|| {
                        create_synthetic_streamed_tool_result(
                            &model_call_of(tool_call, None),
                            if handle.is_some() {
                                SyntheticStreamedToolResultReason::UnknownExecutionState
                            } else {
                                SyntheticStreamedToolResultReason::NotExecuted
                            },
                        )
                    })
            })
            .collect();
        AcceptedToolSettlement {
            tool_calls,
            streamed_tool_results,
        }
    }

    /// `commitAcceptedToolSettlement(assistantCreatedAt, providerMetadata, settlement)`.
    fn commit_accepted_tool_settlement(
        &self,
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        assistant_created_at: i64,
        provider_metadata: Map<String, Value>,
        settlement: AcceptedToolSettlement,
    ) -> Result<(), RuntimeError> {
        state.model_response = String::new();
        state.model_step_count += 1;
        record_model_history_round(state);
        state.tool_call_count +=
            i64::try_from(settlement.streamed_tool_results.len()).unwrap_or(i64::MAX);
        // A complete tool_call has set up a pairing obligation; before switching models the
        // live, the durable ToolPart and a cold resume must see the same call/result set.
        let tool_call_inputs: Vec<ToolCallInput> = settlement
            .tool_calls
            .iter()
            .map(tool_call_input_of)
            .collect();
        commit_turn_request_entries(
            runtime,
            &mut state.turn_request_state,
            &[RuntimeMessageEntry::Message(
                create_runtime_assistant_entry(
                    "",
                    Some(&tool_call_inputs),
                    None,
                    Some(&MessageModelIdentity {
                        provider_id: self.inner.options.model.provider_id().clone(),
                        model_id: self.inner.options.model.model_id().clone(),
                    }),
                    None,
                ),
            )],
        );
        state.turn_machine = TurnMachineImpl::new(
            state
                .turn_machine
                .receive_model_response("")
                .map_err(core_error)?,
        );
        let result = RuntimeModelTextResult {
            context_usage_breakdown: None,
            finish_reason: "tool-calls".to_owned(),
            provider_metadata: Some(provider_metadata),
            reasoning: None,
            text: String::new(),
            tool_calls: Some(
                settlement
                    .tool_calls
                    .iter()
                    .map(|call| model_call_of(call, None))
                    .collect(),
            ),
            usage: ModelUsage::default(),
        };
        execute_tool_calls_for_model_step(
            runtime,
            state,
            ExecuteToolCallsForModelStepOptions {
                tool_search: self.inner.options.tool_search.clone(),
                assistant_created_at,
                assistant_message_id: self.inner.options.assistant_message_id.clone(),
                model_trace_context: self.inner.options.trace_context.clone(),
                result: &result,
                streamed_tool_results: settlement.streamed_tool_results,
                tool_calls: tool_call_inputs,
            },
        )?;
        self.remove_abort_listener();
        Ok(())
    }

    /// `recoverFromModelFailure(error, assistantCreatedAt, recoveryOptions = {})`.
    pub fn recover_from_model_failure(
        &self,
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        error: &RuntimeError,
        assistant_created_at: i64,
        recovery_options: Option<RecoverFromModelFailureOptions>,
    ) -> Result<bool, RuntimeError> {
        self.reclaim_events(&mut state.events);
        if state.turn_abort_signal.is_cancelled() || !has_stream_recovery_budget(state) {
            return Ok(false);
        }
        let recovery_event_options = EmitStreamRecoveryOptions {
            assistant_message_id: self.inner.options.assistant_message_id.clone(),
            failed_request_id: recovery_options
                .unwrap_or_default()
                .failed_request_id
                .filter(|id| !id.is_empty()),
            trace_context: self.inner.options.trace_context.clone(),
        };
        let (accepted_empty, discarded_reasoning_bytes, discarded_text_bytes) = {
            let coordinator = lock(&self.inner.state);
            (
                coordinator.accepted_tool_calls.is_empty(),
                coordinator.discarded_reasoning_bytes,
                coordinator.discarded_text_bytes,
            )
        };
        if accepted_empty {
            let abort_guard = lock(&self.inner.state).abort_guard.take();
            return recover_partial_assistant_output_failure(
                runtime,
                state,
                RecoverPartialAssistantOutputFailureInput {
                    abort_controller: self.inner.abort_controller.clone(),
                    assistant_created_at,
                    discarded_reasoning_bytes,
                    discarded_text_bytes,
                    error,
                    model: Arc::clone(&self.inner.options.model),
                    options: recovery_event_options,
                    turn_abort_listener: abort_guard,
                },
            );
        }
        let recovery_attempt = begin_stream_recovery_attempt(state);
        let settlement = self.prepare_accepted_tool_settlement();
        self.reclaim_events(&mut state.events);
        emit_stream_recovery_started(
            runtime,
            state,
            &recovery_event_options,
            error,
            &recovery_attempt,
        )?;
        let tool_call_ids: Vec<ToolCallId> = settlement
            .streamed_tool_results
            .iter()
            .map(|result| result.tool_call_id.clone())
            .collect();
        let mut provider_metadata = Map::new();
        provider_metadata.insert("recoveredFromStreamFailure".into(), Value::Bool(true));
        self.commit_accepted_tool_settlement(
            runtime,
            state,
            assistant_created_at,
            provider_metadata,
            settlement,
        )?;
        let (discarded_reasoning_bytes, discarded_text_bytes) = {
            let coordinator = lock(&self.inner.state);
            (
                coordinator.discarded_reasoning_bytes,
                coordinator.discarded_text_bytes,
            )
        };
        emit_stream_recovery_retry_events(
            runtime,
            state,
            &recovery_event_options,
            StreamRecoveryRetryDetails {
                attempt: recovery_attempt,
                discarded_reasoning_bytes,
                discarded_text_bytes,
                reason: "latest_committed_tool_result".to_owned(),
                tool_call_ids,
            },
        )?;
        Ok(true)
    }

    /// `settleForModelFallback(assistantCreatedAt)`.
    pub fn settle_for_model_fallback(
        &self,
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        assistant_created_at: i64,
    ) -> Result<bool, RuntimeError> {
        self.reclaim_events(&mut state.events);
        if lock(&self.inner.state).accepted_tool_calls.is_empty() {
            self.abort();
            self.remove_abort_listener();
            return Ok(false);
        }
        let settlement = self.prepare_accepted_tool_settlement();
        self.reclaim_events(&mut state.events);
        let mut provider_metadata = Map::new();
        provider_metadata.insert(
            "recoveredFromExecutionModelFallback".into(),
            Value::Bool(true),
        );
        self.commit_accepted_tool_settlement(
            runtime,
            state,
            assistant_created_at,
            provider_metadata,
            settlement,
        )?;
        Ok(true)
    }
}

/// The options of `executeDuringStream` that are not captured in the coordinator.
struct ExecuteDuringStreamOptions {
    declaration_index: usize,
    /// The latch of the call accepted before this one (port only).
    previous: Option<Latch>,
    /// This call's own latch (port only).
    scheduled: ScheduledLatch,
    tool_call: ExecutableToolCall,
}

/// `executeDuringStream(runtime, state, options)`.
fn execute_during_stream(
    runtime: &AgentRuntime,
    inner: &CoordinatorInner,
    options: ExecuteDuringStreamOptions,
) -> Result<Option<StreamedToolExecutionResult>, RuntimeError> {
    throw_if_turn_aborted(Some(&inner.turn_abort_signal)).map_err(core_error)?;
    let tool_call = agent_call_of(&options.tool_call);
    let assistant_message_id = &inner.options.assistant_message_id;
    let trace_context = &inner.options.trace_context;
    let (logger, registry, session_id) = {
        let internal = runtime.lock();
        (
            internal.logger.clone(),
            internal.registry.clone(),
            internal.session_id.clone(),
        )
    };
    let provider_id = inner.options.model.provider_id().to_string();
    let model_id = inner.options.model.model_id().to_string();
    require_runtime_tool_call_name(
        &tool_call.id,
        &tool_call.name,
        &ModelToolCallValidationContext {
            logger: logger.as_deref(),
            model: ModelToolCallValidationModel {
                provider_id: &provider_id,
                model_id: &model_id,
            },
            source: "streamingToolCoordinator.executeDuringStream",
            trace_context,
        },
    )
    .map_err(core_error)?;
    let part_id: PartId = create_part_id(None);
    let input = to_record_input(&tool_call.input);
    let metadata = mcp_tool_part_metadata(
        registry
            .get_metadata(&tool_call.name)
            .and_then(|metadata| metadata.mcp_presentation)
            .as_ref(),
    );
    if let Some(previous) = &options.previous {
        // A stop ends the wait, not the call: what follows meets the stop where it did before.
        let _ = previous.wait(&inner.abort_controller);
    }
    // during_stream is the first durable writer of the pending/running part; bypassing the
    // metadata write of turn-tools would degrade a Stop before drain to a generic tool card
    // on cold resume.
    persist_pending_tool_part(
        runtime,
        PersistPendingToolPartOptions {
            assistant_message_id: assistant_message_id.clone(),
            declaration_index: options.declaration_index as i64,
            input: input.clone(),
            metadata: metadata.clone(),
            model: Arc::clone(&inner.options.model),
            part_id: part_id.clone(),
            tool_call: &tool_call,
            trace_context: trace_context.clone(),
        },
    )?;
    emit_streaming_tool_ledger_update(
        runtime,
        &mut lock(&inner.events),
        trace_context,
        during_stream_update(
            assistant_message_id,
            &tool_call,
            LedgerStatus::ToolCallClosed,
            Some(input.clone()),
        ),
    )?;

    let schedule = schedule_tools(runtime, std::slice::from_ref(&tool_call))?;
    let scheduled_events = emit_tool_scheduled_events(
        runtime,
        std::slice::from_ref(&tool_call),
        &schedule,
        assistant_message_id,
        trace_context,
    )?;
    lock(&inner.events).extend(scheduled_events);
    drop(options.scheduled);
    emit_streaming_tool_ledger_update(
        runtime,
        &mut lock(&inner.events),
        trace_context,
        during_stream_update(
            assistant_message_id,
            &tool_call,
            LedgerStatus::ToolQueued,
            Some(input.clone()),
        ),
    )?;

    let batch_tool_call = tool_call.clone();
    let batch_input = input.clone();
    let batch_metadata = metadata.clone();
    let batch_part_id = part_id.clone();
    let batch_events = Arc::clone(&inner.events);
    let batch_message_id = assistant_message_id.clone();
    let batch_trace = trace_context.clone();
    let batch_runtime = runtime.weak();
    let execution = execute_tools(
        runtime,
        std::slice::from_ref(&tool_call),
        &schedule,
        Some(ExecuteToolsOptions {
            subagent_model_override: inner.subagent_model_override.clone(),
            model: Some(Arc::clone(&inner.state_model)),
            tool_search: inner.options.tool_search.clone(),
            automation_turn: Some(inner.automation_turn),
            off_peak_turn: Some(inner.off_peak_turn),
            signal: Some(inner.abort_controller.clone()),
            trace_context: Some(trace_context.clone()),
            on_batch_start: Some(Arc::new(move |_tool_call_ids: &[String]| {
                let Some(runtime) = batch_runtime.upgrade() else {
                    return Ok(());
                };
                let runtime = runtime.as_ref();
                let started_at = SystemClock::new().wall_ms();
                let mut part = json!({
                    "id": batch_part_id,
                    "sessionID": session_id,
                    "messageID": batch_message_id,
                    "type": "tool",
                    "callID": batch_tool_call.id,
                    "declarationIndex": options.declaration_index,
                    "tool": batch_tool_call.name,
                    "state": {
                        "status": "running",
                        "input": batch_input,
                        "title": batch_tool_call.name,
                        "metadata": batch_metadata
                            .as_ref()
                            .map_or_else(|| json!({}), |metadata| json!(metadata)),
                        "time": { "start": started_at },
                    },
                });
                if let Some(wrapper) = batch_tool_call.model_call_wrapper.as_ref() {
                    part["metadata"] = json!({ "modelCallWrapper": wrapper });
                }
                persist_part(
                    runtime,
                    &serde_json::from_value(part)
                        .map_err(|error| RuntimeError::new(error.to_string()))?,
                    &batch_trace,
                    None,
                )?;
                emit_streaming_tool_ledger_update(
                    runtime,
                    &mut lock(&batch_events),
                    &batch_trace,
                    EmitLedgerUpdateOptions {
                        started_at: Some(started_at),
                        ..during_stream_update(
                            &batch_message_id,
                            &batch_tool_call,
                            LedgerStatus::ToolStarted,
                            Some(batch_input.clone()),
                        )
                    },
                )?;
                Ok(())
            })),
        }),
    )?;
    lock(&inner.events).extend(execution.events);
    let Some(result) = execution.results.into_iter().next() else {
        return Ok(None);
    };
    Ok(Some(StreamedToolExecutionResult {
        input,
        ledger_recorded: Some(true),
        part_id,
        result,
        tool_call_id: tool_call.id.clone(),
    }))
}

/// `shouldExecuteToolDuringStream(runtime, toolCall)`.
fn should_execute_tool_during_stream(runtime: &AgentRuntime, tool_call: &ModelToolCall) -> bool {
    if tool_call.provider_executed == Some(true) {
        return false;
    }
    if tool_call
        .name
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return false;
    }
    let (model_streaming, streaming_tool_execution, registry) = {
        let internal = runtime.lock();
        (
            internal.config.model_streaming,
            internal.config.streaming_tool_execution,
            internal.registry.clone(),
        )
    };
    if model_streaming != Some(ModelStreamingMode::On) {
        return false;
    }
    // `?? STREAMING_TOOL_EXECUTION_MODE` ("readOnly").
    if streaming_tool_execution.unwrap_or(StreamingToolExecutionMode::ReadOnly)
        == StreamingToolExecutionMode::Off
    {
        return false;
    }
    let Some(entry) = registry.get(&tool_call.name) else {
        return false;
    };
    let metadata = &entry.metadata;
    // The entry extends ToolContractDeclaration, whose `permission` is required: its scope
    // always wins over the metadata's, as `entry.permission?.sideEffectScope ?? ...` does.
    let side_effect_scope_is_none =
        entry.declaration.permission.side_effect_scope == ToolSideEffectScope::None;
    let requires_user_interaction = entry
        .declaration
        .requires_user_interaction
        .or(metadata.requires_user_interaction)
        .unwrap_or(false);
    metadata.read_only
        && metadata.concurrent_safe
        && !metadata.destructive
        && !metadata.needs_approval
        && !requires_user_interaction
        && side_effect_scope_is_none
}

/// `collectCompletedResults(handles, toolCalls)`: `Promise.all` of one 250 ms race per call,
/// all started at once (so one shared deadline).
fn collect_completed_results(
    handles: &[Option<Arc<HandleSlot>>],
) -> Vec<StreamedToolExecutionResult> {
    let deadline = Instant::now() + Duration::from_millis(STREAMING_TOOL_CANCEL_DRAIN_TIMEOUT_MS);
    handles
        .iter()
        .filter_map(|handle| {
            let handle = handle.as_ref()?;
            let left = deadline.saturating_duration_since(Instant::now());
            handle.wait_timeout(left).flatten()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::thread::ThreadId;

    use zc_contracts::events::session_events::SessionEventType;
    use zc_contracts::interfaces::session_port::{PortError, SessionEventStorePort};
    use zc_contracts::interfaces::shared::SessionId;
    use zc_contracts::model::index::ModelToolContract;
    use zc_shared::model_selection::ModelSelection;

    use super::*;
    use crate::runtime::agent_runtime::test_support::{
        TestRuntimeModel, test_deps, test_runtime_with, test_trace,
    };
    use crate::runtime::types::AgentRuntimeConfig;
    use crate::tool::handlers::glob::glob_tool_entry;
    use crate::tool::registry::{ToolRegistry, ToolRegistryRegisterOptions, create_tool_registry};
    use crate::tool::types::{ToolEntry, ToolMetadata};

    /// The limit of every wait of these tests.
    const LIMIT: Duration = Duration::from_secs(10);
    /// How long an earlier call stands back once the later one is ready: the later call uses
    /// it to overtake when nothing holds it.
    const HEAD_START: Duration = Duration::from_millis(2);

    /// What a call's own thread meets at its first look into the registry (ahead of its
    /// pending part).
    #[derive(Clone)]
    enum Hold {
        /// Stand back until the call of this tool is ready, and give it a head start.
        UntilReady(&'static str),
        /// Stand until the test releases the tool.
        UntilReleased,
        /// Panic.
        Panic,
    }

    #[derive(Default)]
    struct GateState {
        arrived: HashSet<String>,
        ready: HashSet<String>,
        released: HashSet<String>,
        /// `closed#<tool>` and `scheduled#<tool>` in the order the event store got them.
        order: Vec<String>,
    }

    /// The gate under the test's control: a registry and an event store in one.
    struct Gate {
        test_thread: ThreadId,
        holds: HashMap<&'static str, Hold>,
        /// The tool whose `tool_call_closed` event the store refuses.
        refused: Option<&'static str>,
        state: Mutex<GateState>,
        changed: Condvar,
        registry: Arc<dyn ToolRegistry>,
        store: Arc<dyn SessionEventStorePort>,
    }

    impl Gate {
        /// Waits until `ready` holds; false when `limit` passes first.
        fn wait(&self, limit: Duration, ready: impl Fn(&GateState) -> bool) -> bool {
            let (state, _) = self
                .changed
                .wait_timeout_while(lock(&self.state), limit, |state| !ready(state))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            ready(&state)
        }

        fn change(&self, change: impl FnOnce(&mut GateState)) {
            change(&mut lock(&self.state));
            self.changed.notify_all();
        }

        fn order(&self) -> Vec<String> {
            lock(&self.state).order.clone()
        }

        fn pass(&self, name: &str) {
            if std::thread::current().id() == self.test_thread {
                return;
            }
            let mut first = false;
            self.change(|state| first = state.arrived.insert(name.to_string()));
            if !first {
                return;
            }
            match self.holds.get(name).cloned() {
                None => {}
                Some(Hold::Panic) => panic!("the test's registry panics for {name}"),
                Some(Hold::UntilReleased) => {
                    self.wait(LIMIT, |state| state.released.contains(name));
                }
                Some(Hold::UntilReady(later)) => {
                    self.wait(LIMIT, |state| state.ready.contains(later));
                    let overtaken = format!("scheduled#{later}");
                    self.wait(HEAD_START, |state| state.order.contains(&overtaken));
                }
            }
            self.change(|state| {
                state.ready.insert(name.to_string());
            });
        }
    }

    impl ToolRegistry for Gate {
        fn register(&self, entry: ToolEntry, options: ToolRegistryRegisterOptions) {
            self.registry.register(entry, options);
        }
        fn unregister(&self, name: &str) {
            self.registry.unregister(name);
        }
        fn get(&self, name: &str) -> Option<Arc<ToolEntry>> {
            self.registry.get(name)
        }
        fn has(&self, name: &str) -> bool {
            self.registry.has(name)
        }
        fn list(&self) -> Vec<String> {
            self.registry.list()
        }
        fn get_metadata(&self, name: &str) -> Option<ToolMetadata> {
            self.pass(name);
            self.registry.get_metadata(name)
        }
        fn to_contracts(&self) -> Vec<ModelToolContract> {
            self.registry.to_contracts()
        }
    }

    impl SessionEventStorePort for Gate {
        fn append(&self, event: SessionEvent) -> Result<SessionEvent, PortError> {
            let tool = event.payload["toolName"].as_str().unwrap_or_default();
            let entry = match event.type_ {
                SessionEventType::ToolCallScheduled => Some(format!("scheduled#{tool}")),
                SessionEventType::StreamingToolLedgerUpdated
                    if event.payload["status"] == "tool_call_closed" =>
                {
                    if self.refused == Some(tool) {
                        return Err(PortError::failed("the test's store refuses the event"));
                    }
                    Some(format!("closed#{tool}"))
                }
                _ => None,
            };
            if let Some(entry) = entry {
                self.change(|state| state.order.push(entry));
            }
            self.store.append(event)
        }
        fn get_events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, PortError> {
            self.store.get_events(session_id)
        }
        fn get_events_after(
            &self,
            session_id: &SessionId,
            sequence_number: i64,
        ) -> Result<Vec<SessionEvent>, PortError> {
            self.store.get_events_after(session_id, sequence_number)
        }
        fn get_latest_sequence_number(&self, session_id: &SessionId) -> Result<i64, PortError> {
            self.store.get_latest_sequence_number(session_id)
        }
        fn delete_session(&self, session_id: &SessionId) -> Result<(), PortError> {
            self.store.delete_session(session_id)
        }
    }

    /// A runtime whose registry and event store are the gate, and a coordinator over it.
    struct Fixture {
        gate: Arc<Gate>,
        runtime: Arc<AgentRuntime>,
        coordinator: StreamingToolCoordinator,
        turn: CancelToken,
    }

    impl Fixture {
        fn new(holds: &[(&'static str, Hold)], refused: Option<&'static str>) -> Fixture {
            let mut deps = test_deps();
            let gate = Arc::new(Gate {
                test_thread: std::thread::current().id(),
                holds: holds.iter().cloned().collect(),
                refused,
                state: Mutex::default(),
                changed: Condvar::new(),
                registry: create_tool_registry(),
                store: Arc::clone(&deps.event_store),
            });
            deps.event_store = gate.clone();
            deps.tool_registry = Some(gate.clone());
            let runtime = test_runtime_with(
                AgentRuntimeConfig {
                    model_streaming: Some(ModelStreamingMode::On),
                    ..AgentRuntimeConfig::default()
                },
                deps,
            );
            for name in ["T1", "T2", "T3"] {
                let mut entry = glob_tool_entry();
                entry.metadata.name = name.to_string();
                entry.handler = Arc::new(|_, _| Ok(json!({})));
                gate.register(entry, ToolRegistryRegisterOptions::default());
            }
            let model: Arc<dyn Model> = Arc::new(TestRuntimeModel::new(&ModelSelection {
                provider_id: "p".to_string(),
                model_id: "m".to_string(),
                options: None,
            }));
            let turn = CancelToken::new();
            let abort_controller = CancelToken::new();
            let linked = abort_controller.clone();
            let abort_guard = turn.on_cancel(move |reason| {
                linked.cancel(reason.clone());
            });
            let coordinator = StreamingToolCoordinator {
                inner: Arc::new(CoordinatorInner {
                    runtime: runtime.weak(),
                    options: CreateStreamingToolCoordinatorOptions {
                        assistant_message_id: serde_json::from_value(json!("msg_1"))
                            .expect("a message id parses"),
                        model: Arc::clone(&model),
                        tool_search: None,
                        trace_context: test_trace(),
                    },
                    abort_controller,
                    turn_abort_signal: turn.clone(),
                    subagent_model_override: None,
                    state_model: model,
                    automation_turn: false,
                    off_peak_turn: false,
                    events: Arc::default(),
                    state: Mutex::new(CoordinatorState {
                        abort_guard: Some(abort_guard),
                        ..Default::default()
                    }),
                }),
            };
            Fixture {
                gate,
                runtime,
                coordinator,
                turn,
            }
        }

        fn accept(&self, names: &[&str]) {
            for name in names {
                self.coordinator.accept(ModelToolCall {
                    id: format!("call-{name}"),
                    name: name.to_string(),
                    input: json!({ "pattern": "*" }),
                    provider_executed: None,
                });
            }
        }

        fn release(&self, name: &str) {
            self.gate.change(|state| {
                state.released.insert(name.to_string());
            });
        }

        /// Whether the call's thread settles its promise within the limit.
        fn settles(&self, name: &str) -> bool {
            let handle = lock(&self.coordinator.inner.state).handle(&format!("call-{name}"));
            handle
                .expect("the call was accepted")
                .wait_timeout(LIMIT)
                .is_some()
        }
    }

    /// The first position at which the order differs from the calls' own, over 200 runs.
    fn runs_out_of_order(holds: &[(&'static str, Hold)], names: &[&str]) -> (usize, Vec<String>) {
        let expected: Vec<String> = names
            .iter()
            .flat_map(|name| [format!("closed#{name}"), format!("scheduled#{name}")])
            .collect();
        let mut wrong = 0;
        let mut example = Vec::new();
        for _ in 0..200 {
            let fixture = Fixture::new(holds, None);
            fixture.accept(names);
            for name in names {
                assert!(fixture.settles(name), "{name} settles");
            }
            let order = fixture.gate.order();
            if order != expected {
                wrong += 1;
                example = order;
            }
        }
        (wrong, example)
    }

    /// lanes/t23/order_probe_original.out, every row with two calls (oa-two, oa-two-slow,
    /// an-two, an-two-slow, oa-split, an-split): `scheduled#1` stands before `tool_call#2` and
    /// `tool_call_closed#2`. The second call is ready first in every run here.
    #[test]
    fn two_calls_are_closed_and_scheduled_in_the_order_of_the_answer() {
        assert_eq!(
            runs_out_of_order(&[("T1", Hold::UntilReady("T2"))], &["T1", "T2"]),
            (0, Vec::new())
        );
    }

    /// The same record, rows oa-three and an-three; the third call is ready first, then the
    /// second.
    #[test]
    fn three_calls_are_closed_and_scheduled_in_the_order_of_the_answer() {
        assert_eq!(
            runs_out_of_order(
                &[
                    ("T1", Hold::UntilReady("T2")),
                    ("T2", Hold::UntilReady("T3")),
                ],
                &["T1", "T2", "T3"]
            ),
            (0, Vec::new())
        );
    }

    #[test]
    fn a_failed_first_call_does_not_hold_the_second() {
        let fixture = Fixture::new(&[("T1", Hold::UntilReady("T2"))], Some("T1"));
        fixture.accept(&["T1", "T2"]);
        assert!(fixture.settles("T1") && fixture.settles("T2"));
        assert_eq!(fixture.gate.order(), ["closed#T2", "scheduled#T2"]);
    }

    #[test]
    fn a_first_call_that_panics_does_not_hold_the_second() {
        let fixture = Fixture::new(&[("T1", Hold::Panic)], None);
        fixture.accept(&["T1", "T2"]);
        assert!(fixture.settles("T2"));
        assert_eq!(fixture.gate.order(), ["closed#T2", "scheduled#T2"]);
    }

    /// The turn is stopped while the first call still stands: the second one's wait ends with
    /// the stop, not with the first call.
    #[test]
    fn a_stopped_turn_ends_the_wait_for_the_first_call() {
        let fixture = Fixture::new(&[("T1", Hold::UntilReleased)], None);
        fixture.accept(&["T1", "T2"]);
        assert!(
            fixture
                .gate
                .wait(LIMIT, |state| state.arrived.contains("T1")
                    && state.ready.contains("T2"))
        );
        fixture
            .turn
            .cancel(CancelReason::Other("stopped".to_string()));
        assert!(fixture.settles("T2"));
        fixture.release("T1");
        assert!(fixture.settles("T1"));
    }

    /// The host lets go of the runtime while both calls are open: both end and neither keeps a
    /// hold on the runtime (the fixture's runtime holds itself, so the count is compared).
    #[test]
    fn a_dropped_runtime_leaves_no_call_waiting() {
        let mut fixture = Fixture::new(&[("T1", Hold::UntilReleased)], None);
        let weak = fixture.runtime.weak();
        let holders = weak.strong_count();
        fixture.accept(&["T1", "T2"]);
        assert!(
            fixture
                .gate
                .wait(LIMIT, |state| state.arrived.contains("T1")
                    && state.ready.contains("T2"))
        );
        fixture.runtime = Fixture::new(&[], None).runtime;
        fixture.release("T1");
        assert!(fixture.settles("T1") && fixture.settles("T2"));
        let deadline = Instant::now() + LIMIT;
        while weak.strong_count() >= holders && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(weak.strong_count(), holders - 1);
    }

    /// A call that ends before it reaches its scheduled events (its thread finds no runtime, for
    /// one) drops its latch, and that sets it.
    #[test]
    fn a_dropped_latch_is_set() {
        let latch = Latch::new();
        drop(ScheduledLatch(latch.clone()));
        assert!(latch.is_set());
    }
}
