# Lane t10 status: the model and the model step of a turn

## RUN 8 END (2026-12-08): run_model_backed_turn_step COMPILES. 30 files = 29 done, 1 done
## except gated (turn_model_step.rs).

`crate::runtime::methods::turn_model_step::run_model_backed_turn_step(runtime: &AgentRuntime,
state: &mut RegularTurnLoopState, options: RunModelBackedTurnStepOptions) ->
Result<ModelStepResult, RuntimeError>` (re-exported from the inner `mod step`; also
`build_automation_create_limit_fallback(input: &str) -> String`). Compiling with it:
`run_model_backed_turn_step_impl`, `handle_model_request_failure`, `iteration_of`, `now_ms`,
`receive_model_response`, `aggregate_results` (both now `-> Result<(), RuntimeError>`),
`has_han_script`, `build_automation_create_limit_fallback`.

Gates left in the lane (7, each `#[cfg(any())]` with `WAITS ON`):
- turn_model_step.rs `recover_model_step_after_context_exceeded` (whole fn) and its 2 call sites
  (the `if recover(..)?` statements in `run_model_backed_turn_step_impl` and
  `handle_model_request_failure`): WAITS ON
  `crate::runtime::methods::compact::reactive_compact_after_context_exceeded` (lane t5, `mod
  waiting`, itself waiting on `compact_active::on_runtime::compact_active_conversation`).
  Until then a context-exceeded error propagates (the original's `recover == false` path).
  The gated body is already written against the real shapes (trait signature with
  `&mut ReactiveCompactLoopContext`, `CompactAttemptOutcome`, `TurnMachine::start` Result).
- turn_model_step.rs off-peak takeover branch of the failure ladder: WAITS ON
  `crate::runtime::off_peak::turn::refresh_off_peak_turn_after_takeover` (lane t5; waits on
  create_turn_model). Off-peak has no behaviour in the port, so the gated condition is false.
- context_usage.rs 3 test modules: WAITS ON `AgentRuntime::new` (still gated, checked today).

Deviations from one to one: `extractToolCallsFromResult` gets `{ toolCalls }` built from
`RuntimeModelTextResult` (not Serialize; the only key the extractor reads); the selection
fallback's settlement runs just before `apply_execution_selection_fallback` instead of from its
closure (lane t11's `&mut dyn FnMut(i64)` cannot borrow the state the fallback holds; the
fallback's earlier work only reads selection fields and builds candidate models): request
R-T10-11. No runtime test for the step: no `RegularTurnLoopState` fixture exists (only lane
t11's turn.rs literal) and `AgentRuntime::new` is gated.

Probe: lanes/t10/turn_model_step_probe.ts (fallback text over 8 inputs incl. U+3005, U+20000;
iteration over 10 counts; finish reasons). 3 live tests.
`ZC_LANE=t10 ./x test -p zc-core --lib -- runtime:: model::`: 236 passed, 0 failed, 473 filtered.
Whole zc-core 0 errors 0 warnings; clippy-mine 0; fmt-mine done.

## RUN 7 END (2026-12-08): 30 files = 29 done, 0 done-except-gated, 1 partial (turn_model_step.rs:
## group 1 `types` compiles; run_model_backed_turn_step and its helpers still in `mod unverified`).
## run_model_backed_turn_step does NOT compile yet: none of its callees is still missing; every
## callee file of this lane now compiles (model, streaming_tool_coordinator, streaming_recovery,
## turn_tools, turn_model_step_usage). Stopped at a finished file: the context budget ran out.
## `ZC_LANE=t10 ./x test -p zc-core --lib -- runtime:: model::`: 231 passed, 0 failed, 473 filtered.
## Whole zc-core 0 errors 0 warnings; clippy-mine 0; fmt-mine done.

NEXT (run 8): turn_model_step.rs remaining groups, done like this run's other files: move the
items out of `mod unverified` group by group (the imports are at the top of that module; the
group 1 types come in through `use super::types::*`), `./x mine`, fix each error against the real
callee. Known fixes still to make: `ReactiveCompactAfterContextExceededOptions` does not exist,
the call is `compact::reactive_compact_after_context_exceeded(runtime, &RuntimeError, trace,
events, abort, &mut ReactiveCompactLoopContext)`, gated in lane t5 (`mod waiting`, WAITS ON
compact_active), so gate that call's function in place; `context::on_runtime::` is just
`context::`; `zc_rt::clock::system()` does not exist (`SystemClock::new().wall_ms()`); the turn
machine methods return `Result<TurnState, Box<CoreError>>` (`.map_err(..)?`, as turn_tools.rs);
`ModelToolCall` has no `model_call_wrapper` (see the coordinator's conversion helpers).

## RUN 7 (2026-12-08), compiles now (newest first)

- streaming_tool_coordinator.rs WHOLE FILE COMPILES (DONE, 0 tests: over the runtime). Path `crate::runtime::methods::streaming_tool_coordinator::<item>`:
  `create_streaming_tool_coordinator(runtime, state: &RegularTurnLoopState, options: CreateStreamingToolCoordinatorOptions { assistant_message_id, model: Arc<dyn Model>, tool_search: Option<ToolSearchExecutionContext>, trace_context }) -> StreamingToolCoordinator`;
  methods `lend_events(&mut Vec<SessionEvent>) -> Arc<Mutex<Vec<SessionEvent>>>`, `reclaim_events(&mut Vec<SessionEvent>)`, `admit(ModelToolCall) -> ModelToolCall`, `accept(ModelToolCall)`,
  `abandon(runtime, state, AbandonReason) -> Result<(), RuntimeError>`, `drain(runtime, state, &[ModelToolCall]) -> Result<Vec<StreamedToolExecutionResult>, RuntimeError>`,
  `record_reasoning_delta(&str)`, `record_text_delta(&str)`, `recover_from_model_failure(runtime, state, &RuntimeError, assistant_created_at: i64, Option<RecoverFromModelFailureOptions>) -> Result<bool, RuntimeError>`,
  `settle_for_model_fallback(runtime, state, assistant_created_at: i64) -> Result<bool, RuntimeError>`.

- turn_tools.rs WHOLE FILE COMPILES (DONE, 0 tests: over the runtime):
  `crate::runtime::methods::turn_tools::execute_tool_calls_for_model_step(runtime, state: &mut RegularTurnLoopState, options: ExecuteToolCallsForModelStepOptions<'_>) -> Result<ModelStepResult, RuntimeError>` (calls lane t5's `to_schedule_state`).
- turn_model_step.rs GROUP 1 COMPILES (module `types`, re-exported): `enum ModelStepResult { Continue, OutputContinuation, Break }`,
  `struct RunModelBackedTurnStepOptions { drained_steer_for_next_request: Option<DrainedPendingInputDiagnostics>, latest_real_user_message_index: Option<usize>, messages: Vec<agent::message_history::ModelInputMessage>, source_entries: Vec<Option<RuntimeMessageEntry>>, recorded_messages: Vec<ModelInputMessage>, request_entries: Vec<RuntimeMessageEntry>, tools: Vec<ModelToolContract>, tool_search: Option<ToolSearchExecutionContext> }`,
  `step_finish_reason_of(ModelStepResult) -> &'static str`.

- turn_model_step_usage.rs DONE: `record_main_turn_model_usage(runtime, state: &mut RegularTurnLoopState, input: RecordMainTurnModelUsageOptions<'_>) -> Result<(), RuntimeError>` un-gated against lane t5's real `record_model_usage_fact`.
- sample_model.rs WHOLE FILE COMPILES (DONE, 0 tests: over the runtime):
  `crate::runtime::methods::sample_model::sample_model(runtime, input: SampleModelInput, options: SampleModelOptions) -> Result<McpAppsSamplingResult, RuntimeError>`; calls the real `record_model_usage_fact`.

- model.rs WHOLE FILE COMPILES (DONE, 0 tests: over the runtime):
  `crate::runtime::methods::model::run_model_text_request(runtime: &AgentRuntime, options: RunModelTextRequestOptions) -> Result<RuntimeModelTextResult, RuntimeError>`.
  `context_usage::contract_message` is now `pub(crate)` (agent ModelInputMessage -> contracts).

## RUN 6 END (2026-12-08): 30 files = 24 done, 1 done except gated (turn_model_step_usage:
## record_main_turn_model_usage WAITS ON usage_observability::record_model_usage_fact, still not
## written), 5 still wrapped (streaming_tool_coordinator, turn_tools, model, sample_model,
## turn_model_step). run_model_backed_turn_step does NOT compile yet.
## `ZC_LANE=t10 ./x test -p zc-core --lib -- runtime:: model::`: 229 passed, 0 failed, 464
## filtered out; repl::browser_turn_state 1 passed. Whole zc-core 0 errors 0 warnings; clippy-mine 0.

NEXT (run 7): turn_tools (one function, execute_tool_calls_for_model_step; it calls
`toScheduleState`, which lane t5 has not ported: request R-T10-10; gate that call's function in
place if it is still missing, then unwrap and fix the rest as tools.rs was done: drop the
`#[cfg(any())]`, rename the module, `pub use` it, fix error by error), then
streaming_tool_coordinator (imports turn_tools), model, sample_model, turn_model_step in groups.
Method that worked this run: remove the wrapper attribute, `./x mine`, fix each error against the
real callee (grep its signature first), gate only what calls a missing callee.

## RUN 6 (2026-12-08), compiles now (newest first)

- streaming_recovery.rs WHOLE FILE COMPILES (DONE; 2 live tests: regex_tests, busy_tests pinned by
  lanes/t10/streaming_recovery_busy_probe.ts). Path `crate::runtime::methods::streaming_recovery::<item>`:
  consts `STREAM_RECOVERY_MAX_RETRIES: i64`, `START_PLAN_BUSY_AUTO_RETRY_EXHAUSTED_MESSAGE: &str`;
  types `StreamRecoveryAttempt`, `EmitStreamRecoveryOptions`, `StreamRecoveryRetryDetails`,
  `StartPlanBusyAdmissionRetryDelayInput<'a>`, `RecoverPartialAssistantOutputFailureInput<'a>`;
  `has_stream_recovery_budget(&RegularTurnLoopState) -> bool`, `is_start_plan_busy_stream_recovery_failure(&RuntimeError) -> bool`,
  `create_start_plan_busy_auto_retry_exhausted_error(&RuntimeError) -> RuntimeError`,
  `begin_stream_recovery_attempt(&mut RegularTurnLoopState) -> StreamRecoveryAttempt`, `begin_start_plan_busy_admission_retry_attempt(..)`,
  `get_start_plan_busy_admission_retry_delay_ms(StartPlanBusyAdmissionRetryDelayInput<'_>) -> Option<i64>`,
  `emit_stream_recovery_started(runtime, state, &EmitStreamRecoveryOptions, &RuntimeError, &StreamRecoveryAttempt) -> Result<(), RuntimeError>`,
  `emit_stream_recovery_retry_events(runtime, state, &EmitStreamRecoveryOptions, StreamRecoveryRetryDetails) -> Result<(), RuntimeError>`,
  `recover_partial_assistant_output_failure(runtime, state, RecoverPartialAssistantOutputFailureInput<'_>) -> Result<bool, RuntimeError>`,
  `classify_stream_recovery_failure(&RuntimeError) -> &'static str`.

- tools.rs WHOLE FILE COMPILES (DONE, 0 tests: all over the runtime). Group 2, path `crate::runtime::methods::tools::<fn>`:
  `schedule_tools(runtime, tool_calls: &[crate::agent::turn_state::ToolCall]) -> Result<crate::tool::scheduler::ToolSchedule, RuntimeError>`,
  `execute_tools(runtime, tool_calls: &[ToolCall], schedule: &ToolSchedule, options: Option<ExecuteToolsOptions>) -> Result<ExecuteToolsResult, RuntimeError>`,
  `emit_tool_scheduled_events(runtime, tool_calls: &[ToolCall], schedule: &ToolSchedule, assistant_message_id: &MessageId, trace_context: &TraceContext) -> Result<Vec<SessionEvent>, RuntimeError>`,
  `emit_permission_request(runtime, tool_call_id: &ToolCallId, tool_name: &str, risk_level: &str) -> Result<(), RuntimeError>`,
  `resolve_permission(runtime, tool_call_id: &ToolCallId, decision: PermissionDecisionResult) -> Result<(), RuntimeError>`.
  Deviation: `execute_tools` returns Err("executeTools: no tool executor") where the runtime has none (the original always has one).

- `crate::runtime::methods::tool_result_settlement::settle_tool_results(runtime: &AgentRuntime, state: &mut RegularTurnLoopState, options: SettleToolResultsOptions<'_>) -> Result<(), RuntimeError>`
  UN-WRAPPED (file DONE). CHANGED: `SettleToolResultsOptions.tool_call_by_id` is now
  `&HashMap<String, crate::agent::turn_state::ToolCall>` (the agent's ToolCall, which has
  `model_call_wrapper`; the contracts' `ModelToolCall` has none).
- `crate::runtime::methods::tools::emit_file_mutation_checkpoint(runtime: &AgentRuntime, options: EmitFileMutationCheckpointOptions<'_>) -> Result<(), RuntimeError>` (tools.rs group 1; rest of tools.rs still wrapped).
- `crate::repl::browser_turn_state` DONE (1 live test, probe lanes/t10/browser_turn_state_probe.ts):
  `struct BrowserTurnScreenshotCandidate { browser_generation: i64, browser_id: String }`,
  `struct BrowserTurnState { candidate: Option<BrowserTurnScreenshotCandidate> }`,
  `record_browser_turn_page_activity(RecordBrowserTurnPageActivityInput<'_> { meta: &BrowserResponseMeta (zc_contracts::interfaces::browser_control_port), session_id: String, turn_id: Option<String> })`,
  `record_browser_turn_tool_result(RecordBrowserTurnToolResultInput<'_> { output: &Value, session_id: String, tool_name: String, turn_id: String })`,
  `consume_browser_turn_state(session_id: &str, turn_id: &str) -> Option<BrowserTurnState>`,
  `clear_browser_turn_state(session_id: &str, turn_id: &str)`.

## RUN 5 END (2026-12-08): 29 files = 20 done, 1 done except gated (turn_model_step_usage),
## 1 partial (tool_result_settlement: settle_tool_results still wrapped), 7 still wrapped
## (model, sample_model, turn_model_step, streaming_tool_coordinator, streaming_recovery,
## tools, turn_tools). Tests: 20 (17 live, 3 gated on AgentRuntime::new).
## `./x test -p zc-core --lib runtime::`: 222 passed, 0 failed, 456 filtered out. Whole zc-core
## 0 errors 0 warnings; clippy-mine 0. No function of turn_model_step.rs compiles yet.

NEXT (run 6): tools.rs in GROUPS (its header lists the 13 wrong guesses the first check found:
35 errors on the whole file); emit_file_mutation_checkpoint first (it un-gates nothing alone:
settle_tool_results also waits on repl/browser_turn_state.rs, a skeleton); then
streaming_recovery (its three regexes are already zc_regex literals, pinned by a live test),
streaming_tool_coordinator, turn_tools, model, sample_model, turn_model_step in groups.
REGEX (brief fact): streaming_recovery's 3 hand-written matchers and turn_model_step's Han range
table are now `zc_regex::JsRegex` literals (`\b`, alternation, `i`; `\p{Script=Han}` with `u`:
all supported); probe lanes/t10/streaming_recovery_regex_probe.ts, live test
`streaming_recovery::regex_tests` (23 inputs x 4 patterns, equal to JavaScript). No hand-written
matcher remains in the lane.

- tool_result_settlement.rs PARTIAL: types `ToolResultPart`, `SettleToolResultsOptions<'a>` and
  `enqueue_follow_up_user_input_from_tool_result(runtime, state: &RegularTurnLoopState, result: &ToolExecutionResult, trace_context: &TraceContext) -> Result<(), RuntimeError>` (pub(crate)) COMPILE.
  `settle_tool_results(runtime, state: &mut RegularTurnLoopState, options: SettleToolResultsOptions<'_>) -> Result<(), RuntimeError>` still in the wrapper:
  WAITS ON `crate::repl::browser_turn_state::record_browser_turn_tool_result` (one-line skeleton) and `tools::emit_file_mutation_checkpoint` (tools.rs wrapped).

- turn_model_step_usage.rs DONE EXCEPT 1 GATED (1 live test, probe turn_model_step_usage_probe.ts):
  `query_source_for_task(Option<&str>) -> &'static str`, `find_latest_committed_assistant_usage(&[Option<RuntimeMessageEntry>]) -> Option<LatestCommittedAssistantUsage>`,
  `main_turn_cache_hit_aggregate_from_messages(active: &[MessageWithParts], persisted: &[MessageWithParts]) -> MainTurnCacheHitAggregate`,
  `record_main_turn_cache_hit_usage(..)`, `model_usage_input_window_tokens(&ModelUsage) -> Option<i64>`, type `RecordMainTurnModelUsageOptions`, enum `ModelUsageStatus`
  (path `crate::runtime::methods::turn_model_step_usage::<item>`). GATED: `record_main_turn_model_usage` WAITS ON `usage_observability::record_model_usage_fact` (lane t5, not written).

- turn_tool_warnings.rs DONE (0 tests, over the runtime): `turn_tool_warnings::handle_tool_call_anomaly_warnings(runtime, state: &mut RegularTurnLoopState, options: HandleToolCallAnomalyWarningsOptions<'_> { model_trace_context: &TraceContext, tool_calls: &[agent::message_history::ToolCallInput] }) -> Result<(), RuntimeError>`.
- model_streaming_event.rs DONE: `model_streaming_event::emit_model_streaming_event(runtime, payload: ModelStreamingPayload, trace_context: &TraceContext, events: &mut Vec<SessionEvent>) -> Result<(), RuntimeError>`.
  model_streaming_event_queue.rs constructor UN-GATED: `create_model_streaming_event_queue(CreateModelStreamingEventQueueParams { events: Arc<Mutex<Vec<SessionEvent>>>, high_water_mark: Option<usize>, runtime: Arc<AgentRuntime>, trace_context: TraceContext }) -> SerialModelStreamingEventQueue`
  (the runtime has only `weak()`: a caller passes `runtime.weak().upgrade()`; model.rs's guess `runtime.strong()` does not exist).

- UN-GATED: `tool_part_metadata::mcp_tool_part_metadata(presentation: Option<&ToolMetadataMcpPresentation>) -> Option<CompletedToolPartMetadata>`;
  `turn_tool_visibility::get_turn_tools(runtime: &AgentRuntime, state: &RegularTurnLoopState) -> Result<Vec<ModelToolContract>, RuntimeError>`;
  `cancelled_stream_persistence::persist_cancelled_stream_snapshot(runtime: &AgentRuntime, options: PersistCancelledStreamSnapshotOptions<'_>) -> Result<(), RuntimeError>`.
  Those three files are DONE (no gated item left).
- context_usage.rs WHOLE FILE COMPILES (DONE). New: `build_tool_usage_detail(runtime, tool: &ModelToolContract) -> ContextUsageToolDetail`,
  `build_skill_usage_details(runtime) -> Vec<ContextUsageSkillDetail>`,
  `build_message_role_breakdown(runtime, messages: &[agent::message_history::ModelInputMessage]) -> Vec<ContextUsageMessageRoleBreakdown>`,
  `build_model_message_tail_diagnostics(runtime, messages: &[agent ModelInputMessage], limit: Option<&Value>) -> Vec<Map<String, Value>>`,
  `build_context_usage_snapshot(runtime, options: &RunModelTextRequestOptions) -> Map<String, Value>`,
  `log_context_usage_snapshot(runtime, options: &RunModelTextRequestOptions, snapshot: Option<&Map<String, Value>>)`,
  `log_model_request_steering_context(runtime, options: ModelRequestSteeringContextOptions<'_>)`
  (all at `crate::runtime::methods::context_usage::<fn>`). Tests: 1 live + 3 gated (probes
  context_usage_probe.ts, context_usage_group2_probe.ts, context_usage_tail_probe.ts).
  Request R-T10-9 (lane t6) filed: helpers take the contracts' message type.

## Free functions that COMPILE (call as `crate::runtime::methods::<file>::<fn>`)

- `turn_model::persist_runtime_model_selection(runtime: &AgentRuntime, selection: &ModelSelection) -> Result<(), RuntimeError>` (never Err: a failed save is logged and swallowed, as in the original)
- `turn_model::create_turn_model(runtime: &AgentRuntime, options: CreateTurnModelOptions) -> Result<Arc<dyn Model>, RuntimeError>`
- `turn_model::accept_submission_model_selection(runtime: &AgentRuntime, intent: Option<&TurnInputIntentMetadata>, trace_context: &TraceContext, model_execution: Option<&AcceptSubmissionModelExecution>) -> Result<(), RuntimeError>`
- `turn_model::capture_highspeed_fallback_selection(runtime: &AgentRuntime, execution: Option<ModelExecutionContext>) -> Option<ModelExecutionContext>`
- `turn_model::record_published_model_selection(runtime: &AgentRuntime, selection: &ModelSelection)`
- `turn_model::resolve_execution_model_retry_budget(input: ResolveExecutionModelRetryBudgetInput<'_>) -> Option<ModelRetryBudget>`
- `turn_model::same_model_selection(left: Option<&ModelSelection>, right: &ModelSelection) -> bool`
- `turn_model::turn_model_state_delete(runtime: &AgentRuntime)` (for `Drop`, R-T10-1)
- `runtime_model::create_runtime_model(runtime: &AgentRuntime, input: CreateRuntimeModelInput) -> Result<Arc<dyn Model>, RuntimeError>` (whole file compiles now)
- `model_runtime_headers::create_refresh_runtime_headers_before_model_attempt(runtime: &AgentRuntime, input: CreateRefreshRuntimeHeadersInput<'_>) -> Option<RefreshRuntimeHeadersBeforeAttempt>`
- `model_status::create_model_status_sink(runtime: &AgentRuntime, trace_context: &TraceContext, events: &Arc<Mutex<Vec<SessionEvent>>>, options: Option<CreateModelStatusSinkOptions>) -> Arc<dyn ModelStatusSink>` (R-T10-3: trait says `&mut Vec`)
- `model_status::log_model_network_status(runtime: &AgentRuntime, status_event: &ModelNetworkStatusEvent, trace_context: &TraceContext)`
- `model_token_limits::{resolve_normal_request_max_output_tokens, resolve_model_step_max_output_tokens, model_request_token_limit_log_context}` (pure)

RUN 4 (2026-12-08), unwrapped and COMPILING:
- `tool_part_metadata::completed_tool_part_metadata(result: &ToolExecutionResult) -> CompletedToolPartMetadata` (pure; `ToolExecutionResult` = `crate::tool::types::ToolExecutionResult`)
- `turn_tool_visibility::build_turn_disallowed_tools(state: &RegularTurnLoopState) -> Option<BTreeSet<String>>` (pure)
- `turn_step_finish::persist_tool_model_step_finish(runtime: &AgentRuntime, state: &RegularTurnLoopState, options: PersistToolModelStepFinishOptions<'_>) -> Result<(), RuntimeError>`
- `turn_nested_model_usage::emit_nested_model_usage_events(runtime: &AgentRuntime, input: EmitNestedModelUsageEventsInput<'_>) -> Result<(), RuntimeError>`; `extract_nested_model_usage(output: &Value) -> Option<Map<String, Value>>` (pure)
- `turn_tool_usage::record_tool_usage_from_result(runtime: &AgentRuntime, result: &ToolExecutionResult, trace_context: &TraceContext)`; `tool_usage_id(&SessionId, &str) -> String`, `output_size_bytes(&ToolExecutionResult) -> Option<i64>` (pure)
- `tool_part_persistence::project_tool_name_for_non_empty_boundary(tool_name: &str) -> NonEmptyToolNameProjection` (pure); `persist_pending_tool_part(runtime: &AgentRuntime, options: PersistPendingToolPartOptions<'_>) -> Result<(), RuntimeError>`
- type `cancelled_stream_persistence::PersistCancelledStreamSnapshotOptions<'a>`
- `turn_model::apply_submission_execution_state(runtime: &AgentRuntime, intent: Option<&TurnInputIntentMetadata>, trace_context: &TraceContext, model_execution: Option<&ModelExecutionContext>, prepared_model: Option<Arc<dyn Model>>) -> Result<Option<Arc<dyn Model>>, RuntimeError>` (UN-GATED run 4; turn_model.rs now has no gated item)
- context_usage.rs GROUP 1 (pure; runtime unused as in the original): `build_context_usage_breakdown_from_snapshot(_runtime, snapshot: &Map<String, Value>) -> Vec<ContextUsageBreakdownItem>`, `context_usage_breakdown_from_snapshot(&Map<String, Value>) -> Vec<ContextUsageBreakdownItem>`, `build_context_usage_category(_runtime, name: &str, source: ContextUsageCategorySource, metric: ContextUsageMetric) -> ContextUsageCategory`, `estimated_metric(runtime, content: &str, confidence: ContextUsageConfidence) -> ContextUsageMetric`, `estimated_metric_from_known(_runtime, chars: u64, tokens: u64, confidence) -> ContextUsageMetric`, `sum_metrics(_runtime, values: &[ContextUsageMetricSize], confidence) -> ContextUsageMetric`. The rest of context_usage.rs (log_context_usage_snapshot, log_model_request_steering_context, build_model_message_tail_diagnostics, build_context_usage_snapshot, build_tool_usage_detail, build_skill_usage_details, build_message_role_breakdown) is STILL WRAPPED: next group.
RUN 4 GATED IN PLACE: `tool_part_metadata::mcp_tool_part_metadata` WAITS ON lane t7's
`tool::executor::result_display::on_executor::create_mcp_tool_display` (not ported);
`turn_tool_visibility::get_turn_tools` (returns `Result<Vec<ModelToolContract>, RuntimeError>`)
WAITS ON `config::on_runtime::get_tools` (lane t5, gated on lane t8);
`cancelled_stream_persistence::persist_cancelled_stream_snapshot` WAITS ON lane t11's
`turn_output_token_continuation::has_assistant_reasoning_content` (R-T10-8).
R-T10-7 landed (commit 1147d67: `ThrownError.context: Option<Box<Map>>`): streaming_recovery.rs
line ~179 must write `context: Some(Box::new(map))`, every other ThrownError literal
`context: None` or `..ThrownError::default()`; remove its `WAITS ON: R-T10-7`.

STILL GATED: `turn_model::apply_submission_execution_state` WAITS ON `model::emit_model_selected` (lane t10, not written).

## Files

RUN 4 file states (override the lines below): tool_part_metadata done except 1 gated (1 test,
probe tool_part_metadata_probe.ts); turn_tool_visibility done except 1 gated (0 tests: the
pure function needs a RegularTurnLoopState with an `Arc<dyn Model>` and 43 fields);
turn_step_finish done (0 tests, over the runtime); turn_nested_model_usage done (1 test,
nested_usage_probe.ts); turn_tool_usage done (1 test, tool_usage_probe.ts);
tool_part_persistence done (1 test, tool_part_persistence_probe.ts); cancelled_stream_persistence
done except 1 gated (its only function). turn_model.rs: DONE (apply_submission_execution_state
un-gated, 2 tests). context_usage.rs: group 1 compiles (1 live test + 1 gated test, probe
context_usage_probe.ts), rest still wrapped.
RUN 4 END: `./x mine -p zc-core` 0 lane diagnostics, whole build 0 errors 0 warnings;
clippy-mine 0; `./x test -p zc-core --lib runtime::` 212 passed, 0 failed, 439 filtered out.
NEXT: context_usage.rs group 2 (build_tool_usage_detail, build_message_role_breakdown,
build_skill_usage_details), then group 3 (snapshot + logs); then BRIEF-4 step 2
(model_streaming_event.rs, queue constructor, turn_tool_warnings, turn_model_step_usage,
tool_result_settlement), step 3, step 4.

- turn_model.rs: done except `apply_submission_execution_state` (gated); 2 tests (probe lanes/t10/turn_model_probe.ts).
- model_token_limits.rs: done; 3 tests (probe lanes/t10/model_token_limits_probe.ts).
- model_runtime_headers.rs: done; 0 tests (over the runtime; no live test possible until AgentRuntime::new).
- model_status.rs: done; 0 tests (over the runtime).
- runtime_model.rs: done (all items un-gated).
- model_streaming_event.rs, model_streaming_event_queue.rs: lane t5's state, untouched (step 4).
- reasoning_stream.rs, model_request_session_type.rs: done by lane t5.
- written, not compiled (wrapped in `#[cfg(any())] mod unverified`, formatted; type paths
  such as MessagePart/StepFinishPart/ToolPart/ToolUsageRecord are guesses to check at unwrap):
  turn_step_finish, tool_part_metadata, turn_tool_visibility, cancelled_stream_persistence,
  turn_nested_model_usage, turn_tool_usage, tool_part_persistence.
- written, not compiled (run 2, wrapped, formatted, crate 0/0 at commit 447ccc7): model.rs
  (`run_model_text_request`), sample_model.rs (`sample_model`, own `SampleModelInput` /
  `SampleModelOptions`: no trait method exists), turn_tool_warnings.rs
  (`handle_tool_call_anomaly_warnings`). Each header lists its WAITS ON.
- RUN 3 (2026-12-08): turn_model_step.rs WRITTEN WHOLE (all 884 lines, wrapped, formatted;
  own `RunModelBackedTurnStepOptions`, `ModelStepResult`; no trait method exists).
  streaming_tool_coordinator.rs written, wrapped (threads + HandleSlot; `lend_events` /
  `reclaim_events` carry `state.events` across the request).
  Also written and wrapped (run 3): streaming_recovery, streaming_tool_synthetic_result,
  turn_model_step_usage, tool_result_settlement, tools, turn_tools, context_usage.
  context_usage_log_compact.rs: DONE (unwrapped, 1 test, probe
  lanes/t10/context_usage_log_compact_probe.ts).
- streaming_tool_synthetic_result.rs: DONE (unwrapped run 3; 1 test, probe
  lanes/t10/synthetic_result_probe.ts; `emit_synthetic_streamed_tool_error` compiles, no live
  test: over the runtime). Free functions: `create_synthetic_streamed_tool_result(tool_call:
  &ModelToolCall, reason: SyntheticStreamedToolResultReason) -> StreamedToolExecutionResult`,
  `emit_synthetic_streamed_tool_error(runtime, events: &mut Vec<SessionEvent>, trace_context,
  result: &ToolExecutionResult) -> Result<(), RuntimeError>`.
- TRAPS found at unwrap (apply to every wrapped file): there is no `zc_rt::clock::system()`;
  wall time is `zc_rt::SystemClock::new().wall_ms()` with `zc_rt::Clock` in scope.
  `ModelMessageContent` is `zc_contracts::model::index::ModelMessageContent` (not tool::types).
  `ToolExecutionResult` and `ToolExecutionError` have no `Default`: list every field.
  `RegularTurnLoopState.model` is `Arc<dyn Model>` (not Option; turn_step_finish guessed Option).
- Run 3 end: whole zc-core 0 errors 0 warnings; clippy-mine 0; `./x test -p zc-core --lib
  runtime::` 207 passed, 0 failed, 429 filtered out.
- NEXT (step 3/4 of BRIEF-3): unwrap leaves one at a time: tool_part_metadata,
  turn_tool_visibility, turn_step_finish, turn_nested_model_usage, turn_tool_usage,
  tool_part_persistence, cancelled_stream_persistence, context_usage (its pure functions first:
  estimated_metric_from_known, sum_metrics, context_usage_breakdown_from_snapshot), then
  model_streaming_event.rs + the gated queue constructor, then upward.
- ALL 29 FILES WRITTEN as of run 3. Corrections found in run 3: `logModelRequestSteeringContext`
  is in context-usage.ts (this lane), not steering; `emitFileMutationCheckpoint` is in tools.ts
  (this lane). R-T10-6/R-T10-7 filed (streaming_recovery).

CORRECTION (run 2): `emitModelSelected` lives in steering.ts (lane t11), NOT model.ts.
`turn_model::apply_submission_execution_state` now WAITS ON
`crate::runtime::methods::steering::emit_model_selected` (request R-T10-4); writing model.rs
does not un-gate it.

model.rs cannot be unwrapped yet: it WAITS ON `methods::context_usage::{build_context_usage_snapshot,
build_context_usage_breakdown_from_snapshot, log_context_usage_snapshot}` (lane t5 skeleton),
`methods::context::on_runtime::should_stream_model_text` (lane t5, wrapped),
`model_streaming_event_queue::create_model_streaming_event_queue` (gated; needs
`model_streaming_event.rs`, brief step 4) and R-T10-5 (shared `events`). sample_model.rs WAITS
ON `events::ensure_session_persisted` (t5), `usage_observability::record_model_usage_fact` (t5,
not written), `context::on_runtime::extract_tool_calls_from_result` (t5 wrapped).
turn_tool_warnings.rs WAITS ON `turn_loop_state::RegularTurnLoopState` and
`turn_output_token_continuation::commit_turn_request_entries` (lane t11).

Next: write the eight unwritten files wrapped (streaming_tool_synthetic_result first: it is a
leaf that may compile at once), then unwrap callee first, starting with the seven leaves.
Last `./x test -p zc-core --lib runtime::`: 204 passed, 0 failed, 426 filtered out.

## Places where one to one could not be kept

- RUN 4: tool_part_persistence: contracts' `ModelToolCall` has no `modelCallWrapper`, so that
  metadata key is never written. turn_nested_model_usage: the usage stays a JSON map (the
  contracts' `ModelUsage` is integer, the original copies any finite number). turn_step_finish:
  `state.model` cannot be absent, the "requires the loop Model" throw is unreachable.
  tool_part_metadata: `readFileState` goes into the passthrough `extra` map (no named field).

- turn_model: the two `WeakMap`s are address-keyed process maps (as events.rs); `selectionScope` optional only in my own `AcceptSubmissionModelExecution` (R-T10-2); `admissionSeq` is i64 so `Number.isFinite` always holds; refresh hook trace context is always the root trace (no AsyncLocalStorage, deps.rs C1).
- model_status: `events` is a shared `Arc<Mutex<Vec<_>>>` (R-T10-3); `ModelStatusSink::publish` returns `()`, so a failed append is dropped instead of rejecting to the adapter (event not pushed, as in the original).
- model_runtime_headers: the closure holds the runtime weakly; a `RuntimeError` becomes a `PortError` with the same name and message.
