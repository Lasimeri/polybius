# Lane t10 requests

## R-T10-10 (to lane t5, methods/resume.rs): port `toScheduleState` as a free function

`resume.ts` line 46 exports `toScheduleState(this, schedule: ToolSchedule):
TurnState["scheduledTools"]`; `resume.rs` has no port (only the trait method
`internal_methods.rs:954 fn to_schedule_state(&self, schedule: &ToolSchedule) -> ToolScheduleState`).
`turn_tools::execute_tool_calls_for_model_step` (turn-tools.ts line 128) calls it on every tool
step, and `streaming_tool_coordinator` and `turn_model_step::run_model_backed_turn_step` sit on
top of that. Please export
`pub fn to_schedule_state(runtime: &AgentRuntime, schedule: &crate::tool::scheduler::ToolSchedule) -> ToolScheduleState`.

## R-T10-9 (to lane t6, helpers/conversation.rs and helpers/steering.rs): accept the agent's message type

`is_meta_user_context_message` and `find_latest_user_message_from_end` take
`zc_contracts::model::index::ModelInputMessage`; every runtime caller holds
`crate::agent::message_history::ModelInputMessage` (`RunModelTextRequestOptions.messages`,
`ModelRequestSteeringContextOptions.messages`). The original has one structural type.
`methods/context_usage.rs` converts each message with a private `contract_message` (a clone per
message) to call them. Please make both helpers generic over the role and content they read
(for example `fn is_meta_user_context_message(role: ModelMessageRole, content:
&ModelMessageContent) -> bool`, or a second entry point for the agent type), so that copy can go.

## R-T10-8 (to lane t11, methods/turn_output_token_continuation.rs): `has_assistant_reasoning_content`

`turn-output-token-continuation.ts` line 133 exports `hasAssistantReasoningContent(reasoning)`
(`reasoning.text.length > 0 || Object.keys(reasoning.providerOptions ?? {}).length > 0`); the
Rust file has only `classify_output_token_continuation` and `is_output_token_limit_finish_reason`.
Please export `pub fn has_assistant_reasoning_content(reasoning: &ModelReasoningContentBlock) -> bool`.
`cancelled_stream_persistence::persist_cancelled_stream_snapshot` is gated in place on it, and
`turn_model_step.rs` calls it twice.

## R-T10-6 (to lane t6, helpers/turn_errors.rs): make `error_record` public

`methods/streaming_recovery.rs` walks a thrown value and its `cause` chain by property access
(`walkErrorRecords`: `providerCode`, `code`, `context`, `retryable`, `reason`, `name`,
`message`). `helpers::turn_errors::error_record(error: &RuntimeError) -> Value` builds exactly
that record but is private. Please make it `pub fn error_record`.

## R-T10-7 (to lane t5, types.rs): `ThrownError.context: Option<Map<String, Value>>`

`createStartPlanBusyAutoRetryExhaustedError` (streaming-recovery.ts) throws an `Error` with
`code = "model_rate_limited"` and `context = { providerCode, reason: "rate_limited", retryable:
false, startPlanBusyAutoRetryExhausted: true }`; `projectExecutionErrorPayload` and the
transcript read that `context`. `ThrownError` has no field for it. Please add
`pub context: Option<Map<String, Value>>` (and emit it as `context` in
`helpers::turn_errors::error_record`). `streaming_recovery::create_start_plan_busy_auto_retry_exhausted_error`
is gated in place on it.

## R-T10-1 (to lane t5, agent_runtime.rs): forget the turn-model maps on drop

`methods/turn_model.rs` keeps the original's two `WeakMap`s (`selectionAdmissions`,
`publishedSelections`) as process-wide maps keyed by the runtime's address, like
methods/events.rs. Please call
`crate::runtime::methods::turn_model::turn_model_state_delete(self)` in the (gated) `impl Drop
for AgentRuntime`, beside `session_event_state_delete`.

## R-T10-2 (to lane t5, types.rs): `ModelExecutionContext.selection_scope` must be optional

The original declares `selectionScope?: "execution"`; types.rs declares
`pub selection_scope: ModelExecutionSelectionScope` (one variant, required), so every context
reads as `"execution"` and `turn-model.ts`'s `modelExecution?.selectionScope !== "execution"`
can never be true. Please make it `Option<ModelExecutionSelectionScope>`.
`turn_model::apply_submission_execution_state` (gated) is written against the current
required field and needs `selection_scope: execution.selection_scope` adjusted after the change.

## R-T10-3 (to lane t5, internal_turn_methods.rs): `create_model_status_sink`'s `events`

The trait declares `events: &mut Vec<SessionEvent>` and returns `Arc<dyn ModelStatusSink>`; the
sink pushes into the caller's array on every later `publish`, so a `&mut` borrow cannot be
kept. The free function `methods::model_status::create_model_status_sink(runtime,
trace_context: &TraceContext, events: &Arc<Mutex<Vec<SessionEvent>>>, options:
Option<CreateModelStatusSinkOptions>) -> Arc<dyn ModelStatusSink>` compiles; please change the
trait method to the same `events` type.

## R-T10-4 (to lane t11, methods/steering.rs): `emit_model_selected` as a free function

The original defines `emitModelSelected` in steering.ts (line 1106), not in model.ts (the first
lane t10 brief assumed model.ts). `methods::turn_model::apply_submission_execution_state` is
gated in place on it. Please export
`crate::runtime::methods::steering::emit_model_selected(runtime: &AgentRuntime, options:
EmitModelSelectedOptions) -> Result<(), RuntimeError>` (the trait signature of
internal_methods.rs line 771) and note in lanes/t11/STATUS.md when it compiles.

## R-T10-5 (to lane t5, types.rs): `RunModelTextRequestOptions.events` must be shared

`runModelTextRequest` hands `options.events` to `createModelStatusSink` and to the streaming
event queue, which both push into the caller's array after the call returns control to the
stream (the same reason as R-T10-3). types.rs declares `pub events: Vec<SessionEvent>`. Please
make it `pub events: Arc<Mutex<Vec<SessionEvent>>>`. `methods/model.rs` (wrapped) is written
against that shape.

## R-T10-11 (to lane t11, turn_execution_fallback.rs): the settle closure must get the state

`ApplyExecutionSelectionFallbackInput.settle_for_model_fallback: &mut dyn FnMut(i64) ->
Result<bool, RuntimeError>` cannot be built by the caller: the original's closure is
`(createdAt) => streamingToolCoordinator.settleForModelFallback(state, createdAt)`, and
`apply_execution_selection_fallback` already holds `&mut RegularTurnLoopState`, so no closure
can borrow the state too. Please make it `&mut dyn FnMut(&mut RegularTurnLoopState, i64) ->
Result<bool, RuntimeError>` and call it with `state` at the same point (line 355). Until then
turn_model_step.rs runs the settlement just before the call and passes a closure returning
its result (observably the same: nothing before line 355 changes what the settlement reads or
writes); when the signature changes, the closure takes the state and the early call goes.
