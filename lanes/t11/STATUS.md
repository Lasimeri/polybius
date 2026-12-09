# Lane t11 status: the turn, the command queue, steering

TENTH RUN (2026-12-09), ITEM 1 DONE: un-gated over `test_support::test_runtime(Default::default())`:
runtime_command_queue `promotion_lease_and_stop_follow_the_original` (PASS), context_usage
`metric_builders_match_the_original`, `group2_details_match_the_original`,
`message_tail_diagnostics_match_the_original` (PASS), steering `tests` module (PASS; now also
compares the CoreError type/message/context/recoverable and the kept reservation the probe printed).
FAILURE MET: group2 panicked at the fixture parse, `unknown variant external` (lanes/t10 probe
passed sideEffectScope "external", outside the original's union). Fixed in the test: new probe
lanes/t11/context_usage_tools_probe.ts with "network" (chars 127 tokens 43 for the mcp tool), the
whole detail JSON compared. turn_execution_fallback / hooks / turn_step_finish carry only a
`WAITS ON: AgentRuntime::new` comment, no gated test body (nothing to un-gate).
ITEM 2 (d) two prompts in a row: probe rows `two.*` (turn_e2e_probe.ts takes `prompts`, prints
`two.requestN` via `summarize`); Rust test `two_prompts_in_a_row_...` PASSES (second request =
first request + assistant "First answer." + user "Say it again."; projection turnCount 2, 30 tokens).
(e) steered turn: probe rows `steer.*`; `a_steered_input_while_the_stream_is_open_is_queued` PASSES
(queued, queueLength 1, sink turn_steer_queued after model_request, 1 request, the steered input
does not reach the model in this turn: the step finishes with stop). Test helper `run_prompts(script,
abort, prompts, steer)` calls steering::steer_turn from inside the first stream_text (lock released).
(f) invalid tool input: rows `badtool.*`; `a_tool_call_with_invalid_input_...` PASSES (tool message
`<tool_use_error>InputValidationError: TodoWrite failed ...`, sink tool_call_error, part `error`).
(g) model error: rows `ratelimit.*`, `badrequest.*`: the ORIGINAL runtime does not retry (retry is in
the provider transport); both reject Error / "Turn execution failed" / UNKNOWN_ERROR, 1 request,
sink [title, turn_started, model_request, turn_error]. `a_model_error_fails_the_turn_without_a_
runtime_retry` PASSES. A script step `[{"error":{code,message}}]` throws before the first event.
(h) queue: rows `queue.*` (probe calls runtime.enqueueRuntimeCommand twice, cmd-1/cmd-2, priority
next); `two_queued_prompt_commands_drain_in_order` PASSES (One./Two., turnCount 1 then 2, the second
request carries First./One.). Helper `run_driven(.., queued)` waits on each command's deferred.
OPEN: the drain thread's end is not asserted (its handle is dropped inside enqueue; the deferreds
settle before `runtime_command_drain_active` resets). turn::runtime_tests: 8 of 8 pass, 3 repeated runs.
NEXT: item 3 (control_only_turn::record_external_user_prompt gate; prompt_admission out of mod waiting);
apply_execution_selection_fallback / hooks runtime / persist_tool_model_step_finish tests (need probes).

NINTH RUN (2026-12-09): A TURN RUNS END TO END. `turn.rs` `mod runtime_tests` (3 tests, values from
lanes/t11/turn_e2e_probe.ts, original runtime + recording store + scripted stream, modelStreaming on,
title generation off): `an_abort_while_the_stream_is_open_cancels_the_turn` PASSES (TURN_CANCELLED, 6
sink events, 4 persisted messages). `a_plain_turn_answers_one_text` and
`a_turn_with_a_todo_write_call_runs_the_tool_and_answers` GATED, WAITS ON R-T11-9-1
(stable_fork_boundary.rs:94 `read_target(..)?` against the original's `typeof readTarget` guard; the
fixture fake answers Err). They run through the model and the loop to that point.
FIXED: `execute_turn` waited on the deferred with the abort token (abort surfaced as a raw
AbortError "cancelled by the user"); now it waits on the settled result, as the original awaits.
ITEM 1 DONE: gates removed in turn_loop.rs (consume_pending_project_memory_update), turn_model_step.rs
(recover_model_step_after_context_exceeded + 2 call sites; agent listing tools mapped to
AgentListingTool), turn.rs (plugin reference reminder: turn.rs has no `#[cfg(any())]` outside the
test module); model.rs / sample_model.rs use `RuntimeError::from` (local conversions deleted).
NEXT: item 3 (WAITS ON: AgentRuntime::new modules in turn_execution_fallback, runtime_command_queue,
turn_step_finish, hooks, steering, context_usage), item 4.

EIGHTH RUN, END: `crate::runtime::methods::turn::execute_turn(runtime: &AgentRuntime, input: &str, attachments: Option<Vec<TurnAttachment>>, options: Option<ExecuteTurnOptions>) -> Result<TurnResult, RuntimeError>` compiles; mod turn_body, mod turn_command and the old import block are deleted; turn.rs has one statement gate (plugin reference reminder).
handle_turn_failure: identity via frame flag `creation_failure_rethrown` (set where execute_turn_main rethrows the creation failure). turn_loop.rs: initialize_mcp, refresh_mcp_tools_if_changed, auto_compact_if_needed now called (gates removed).
STILL GATED: turn_loop.rs project_memory_dream::consume_pending_project_memory_update; turn_model_step.rs recover_model_step_after_context_exceeded + its 2 call sites (reactive_compact_after_context_exceeded).

EIGHTH RUN, QUEUE COMPILES: `crate::runtime::methods::runtime_command_queue::enqueue_runtime_command(runtime: &AgentRuntime, command: RuntimeCommand)`; also `crate::runtime::methods::runtime_command_submit::enqueue_cancellable_runtime_command<T: Send + 'static>(runtime: &AgentRuntime, input: EnqueueCancellableRuntimeCommandInput<T>) -> Deferred<Result<T, RuntimeError>>`.
The drain, run_runtime_command, run_task_notification_batch, release_foreground_promotion_lease and target_continuation_loop::{continue_active_target_loop, run_active_target_continuation_loop} are un-gated with no statement gate (persist_subagent_message_command called directly).
Queue tests module is `#[cfg(test)]` again; the lease test stays `#[cfg(any())]` (waits on AgentRuntime::new).

EIGHTH RUN (2026-12-09): COMPILES at top level: `crate::runtime::methods::turn::execute_turn_command(runtime: &AgentRuntime, input: &str, attachments: Option<Vec<TurnAttachment>>, options: Option<ExecuteTurnOptions>, start_reservation: Option<ActiveTurnStartReservation>) -> Result<TurnResult, RuntimeError>`.
Also compiles: private `execute_turn_body`; all five TEMP items deleted (grep -c TEMP = 0); `mod turn_command` gone. AdmittedTurn.compact_instructions is now `Maybe<String>` (Null = no command, Absent = bare /compact).
Left out by project decision (one comment line each): prepareOffPeakTurn / offPeakTurn.release, agentTelemetry turn run/finish, runWithContextAsync. NEXT: queue, then execute_turn.

SEVENTH RUN (2026-12-09): OUT of the wrapper and compiling in turn.rs: the helpers (preparation_stage, begin_preparation, log_info, log_warn, now_ms, consts), CreationFallback, TurnCommandFrame + impl, AdmittedTurn, handle_turn_failure, start_target_run_heartbeat, MainTurnInputs, execute_turn_main (plugin reference reminder statement-gated). `./x mine` 0 diagnostics.
STILL INSIDE `#[cfg(any())]`: `mod turn_body` (imports + execute_turn) and `mod turn_command` (execute_turn_command, execute_turn_body). Temporary `#[allow(dead_code)]` on four structs and fn `turn_items_waiting_on_body` (marked TEMP) keep the lint quiet until execute_turn_body is out; remove them then.
NEXT: move execute_turn_body, then execute_turn_command, then execute_turn, then the queue (runtime_command_queue.rs / runtime_command_submit.rs).

## SIXTH RUN (2026-12-08, BRIEF-6): IN PROGRESS
GROUP 1 DONE (compiles, outside the wrapper): `crate::runtime::methods::turn::{inject_date_change_reminder_into_message_history(runtime: &AgentRuntime), inject_referenced_session_context_reminder_into_message_history(runtime: &AgentRuntime, input: &str, options: Option<&ExecuteTurnOptions>)}`.
NOT YET: `handle_turn_failure`, `execute_turn_main`, `execute_turn_body`, `execute_turn_command`, `execute_turn` (still in `mod turn_body`, which now starts with `use super::*;`); census with the wrapper off: 113 errors in turn.rs (2026-12-08). Run stopped at group 1 on context budget.
Imports inside the wrapper corrected this run (uncompiled): HookEventName (zc_contracts::hooks::index), SubagentModelOverride (zc_contracts::interfaces::subagent_port), ModelRequestDependencies (zc_contracts::model::invocation_context), CreateChildTraceContextOptions (zc_contracts::tracing::tracer), `Clock` trait in scope for `wall_ms`, AppendTurnOutcomeEventParams (helpers::turn_errors; fields are borrows: `core_error: &CoreError`, `turn_phase: &str`, `trace_context: &TraceContext`, `fallback_message/log_event/log_label: &str`, `input_id/highspeed_card_id: Option<&str>`), BuildRuntimeUserEntriesFromTurnOptions (helpers::conversation), BeginActiveTurnOptions (internal_methods), PersistUserPromptOptions (internal_turn_methods), read_session_target_for_context (methods::resume), OffPeakOutcome (off_peak::lifecycle), ParsedRewindCommand (types); `run_with_context` and the plugin reference import removed.
CENSUS FACTS for the next run (from the 113-error build): no `run_with_context` (call the body directly, ambient context not ported, as compact.rs/rewind.rs); `agentTelemetry` not ported (internal.rs line 14, PORTING.md s7): drop `turn_telemetry`, keep its branches' other effects; `PreparedOffPeakTurn.release` is a boxed FnOnce field: `(off_peak_turn.release)(..)`; `begin_local_turn_preparation(&LocalTurnPreparationTrace, PreparationStage, Arc<dyn Clock>) -> LocalTurnPreparationEnd` (frame field type must be that); `create_turn_id(Option<&str>)`; `TurnMachineImpl` methods come from the `TurnMachine` trait and `state` is a field; `CancelToken::wait(Duration) -> bool` (heartbeat loop), no `CancelReason::default` (pick `Superseded`/`Shutdown` as the original's clearInterval); `is_turn_cancellation_error`, `throw_if_turn_aborted`, `create_turn_failure_error` take `Option<&CancelToken>`; `throw_if_turn_aborted` returns `Box<CoreError>` (map with `RuntimeError::from(*e)`); `ExecuteTurnOptions.execution_selection` is `Option<ModelSelection>` (no flatten), `highspeed_fallback_selection` likewise; `config.output_style` is `OutputStylePromptConfig` (AdmittedTurn field type); `parse_compact_command` returns `Maybe<String>`; `input_visibility: Option<MessageVisibility>`; LogContext has no From<Value>: use `trace_log_context`; `browser_control_port.turn_ended` takes 2 args; `RuntimeCommandBase` has no Default; `PromptRuntimeCommand` is boxed in `RuntimeCommand::Prompt`; `RegularTurnLoopState` has no Default; `RebuildContextPrefixOptions.turn_request_entries` required; `record/inject` reminders use `SystemReminderSource`; `RuntimeMessageEntry`/`MessageInfo`/`MessagePart` are enums (lines ~1300-1430 of the wrapper need variant matches); `ExecutionFallbackCandidateSource` is not Serialize.
CALLEES NOW COMPILING (coordinator 2026-12-08, call directly, no gate): compact::execute_manual_compact, rewind::execute_rewind_command, stable_fork_boundary::persist_stable_fork_completion_boundary, target::execute_target_continuation_command, dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started, mcp::initialize_mcp / refresh_mcp_tools_if_changed, compact::auto_compact_if_needed (turn_loop.rs statement gates can go). STILL ONE STATEMENT GATE: plugin_reference::inject_plugin_reference_reminder_from_turn, project_memory_dream::consume_pending_project_memory_update, subagent_messages::on_runtime::persist_subagent_message_command.

## FIFTH RUN (2026-12-08, BRIEF-5): COMPILES NOW
`crate::runtime::methods::turn_loop::run_regular_turn_loop(runtime: &AgentRuntime, state: &mut RegularTurnLoopState) -> Result<(), RuntimeError>` (whole file, no wrapper)
`crate::runtime::methods::microcompact::microcompact_if_needed(runtime: &AgentRuntime, turn_trace_context: &TraceContext, events: &mut Vec<SessionEvent>, abort_signal: Option<&CancelToken>, context: MicrocompactContext<'_>) -> Result<(), RuntimeError>` (whole file; the trait's `MicrocompactContext`)
`crate::runtime::methods::runtime_command_active_loop::drain_pending_runtime_commands_for_active_loop(runtime: &AgentRuntime) -> Result<DrainedActiveLoopRuntimeCommands, RuntimeError>`
NOT YET: `turn::execute_turn_command` (turn.rs still wrapped in `mod turn_body`), `runtime_command_queue::enqueue_runtime_command`.
DONE: R-T10-11 (`ApplyExecutionSelectionFallbackInput.settle_for_model_fallback: &mut dyn
FnMut(&mut RegularTurnLoopState, i64) -> Result<bool, RuntimeError>`, called with the state at
the original's point; turn_model_step.rs's early settlement removed). Off-peak takeover branch
of turn_model_step.rs REMOVED (R-T5-21, one comment line); `refreshOffPeakTurnAfterTakeover` at
the head of the loop likewise.
STATEMENT GATES (R-T10-12) added this run:
- turn_loop.rs `compact::auto_compact_if_needed` (lane t5 `mod waiting`): absent, outcome `Skipped`.
- turn_loop.rs `mcp::initialize_mcp`, `mcp::refresh_mcp_tools_if_changed` (lane t5): absent, no MCP registration/refresh.
- turn_loop.rs `project_memory_dream::consume_pending_project_memory_update` (`mod waiting`): absent, no memory update appended.
- runtime_command_active_loop.rs `SubagentMessage` arm, WAITS ON `subagent_messages::on_runtime::persist_subagent_message_command` (lane t12); live companion statement (marked WHILE GATED) leaves a subagent reply queued for the outer drain (goes with the gate).
turn.rs item-1 corrections applied inside the wrapper (not compiled yet): `execute_manual_compact` takes
`ManualCompactTail`; `RecordTurnUsageFactInput` literals name `error` / `user_message_id`;
`MaybeStartSessionTitleGenerationOptions { .., ..Default::default() }`; `start_project_memory_recall_prefetch`
gets a bare `CancelToken`; `schedule_project_memory_extraction(..)?`.
Deviations: turn_loop.rs projects request entries to `runtime_reminders::ReminderHistoryEntry`
(private `reminder_history`: kind, role, metadata source as its serde string, tool call names),
since the reminder rules read that view; the turn machine's `turn_state::ModelMessage` is built
from the provider messages through their shared serde shape (`turn_state_messages`); the
auto-compaction context's closures return the tool list computed at the call point.
NEXT: turn.rs in groups (helpers + reminder injections, handle_turn_failure, execute_turn_main,
execute_turn_body, execute_turn_command, execute_turn); control_only_turn::record_external_user_prompt
can leave its gate (title generation compiles in lane t5); the local protocol error conversions in
model.rs / sample_model.rs can go (`impl From<ModelProtocolError> for RuntimeError` landed).

## FOURTH RUN (2026-12-08, BRIEF-4): COMPILES NOW
`crate::runtime::methods::control_only_turn::run_control_only_turn_command(runtime: &AgentRuntime, command: &ControlOnlyTurnRuntimeCommand) -> Result<(), RuntimeError>`
`crate::runtime::methods::control_only_turn::emit_control_only_user_turn(runtime: &AgentRuntime, options: EmitControlOnlyUserTurnOptions<'_>) -> Result<(), RuntimeError>`
`crate::runtime::methods::turn_guide_drain::drain_inline_guide_for_next_request(runtime: &AgentRuntime, state: &mut RegularTurnLoopState) -> Result<bool, RuntimeError>`
`crate::runtime::methods::turn_stop::finish_model_step_without_tool_calls(runtime, state: &mut RegularTurnLoopState, options: FinishModelStepWithoutToolCallsOptions<'_>)` (whole file compiles)
`crate::runtime::methods::goal_state_reminder::{record_goal_state_change_reminder(runtime, GoalStateChangeReminderInput) -> Result<(), RuntimeError>, close_goal_state_change_reminder_deferral(runtime, active_turn_id: Option<&TurnId>, trace_context: &TraceContext) -> Result<(), RuntimeError>}` (whole file)
`crate::runtime::methods::runtime_reminder_persistence::{persist_runtime_reminder_message(runtime, entry: &RuntimeMessageEntry, trace_context, PersistRuntimeReminderMessageOptions) -> Result<Option<MessageId>, RuntimeError>, resolve_persisted_reminder_model(runtime, Option<&dyn Model>) -> Option<ModelSelection>, remove_runtime_persistence_messages_best_effort(runtime, &[MessageId], &TraceContext)}` (whole file, rewritten against the real store types)
`crate::runtime::methods::browser_turn_screenshot::append_browser_turn_screenshot(runtime, state: &mut RegularTurnLoopState, assistant_message_id: &MessageId)` (whole file)
STILL GATED: `control_only_turn::record_external_user_prompt` (WAITS ON lane t5 skeletons
`session_title::maybe_start_session_title_generation`, `goal_summary_title::maybe_start_goal_summary_title_generation`);
`microcompact` (WAITS ON `compact::microcompact` skeleton and the missing
`helpers::compact::maybe_local_microcompact_runtime_entries`); `runtime_command_active_loop`
(WAITS ON `subagent_messages::on_runtime::persist_subagent_message_command`, gated);
`target_continuation_loop` (target.rs `mod waiting`, gated; submit); `prompt_admission`,
`runtime_command_submit` (enqueue_runtime_command). Gates: 78 -> 48 after item 2.
Deviations this run: `WorkflowLaunchMeta` of the queue (zc_shared protocol type) is converted to
the contract's type through its JSON form (one type in the original, identical serde shape);
`HOST_NODE_REPL_IMAGE_MAX_DIMENSION` (2048) stands as a private const in
browser_turn_screenshot.rs (lane t2 did not port it into mcp/image_normalization.rs);
`sameModelSelection(state.model, guideModel)` reads the models through a private structural view
`model_as_selection` (turn_guide_drain.rs).
FOURTH RUN per-file state (20 files): DONE 11 (`hooks`, `turn_execution_fallback`,
`turn_output_token_continuation`, `interaction_auto_resolution`, `runtime_command_generation`,
`steering` (only its runtime test gated), `turn_guide_drain`, `turn_stop`, `goal_state_reminder`,
`runtime_reminder_persistence`, `browser_turn_screenshot`); DONE EXCEPT GATED 2
(`control_only_turn`: record_external_user_prompt; `runtime_command_queue`: enqueue + drain);
WRITTEN NOT COMPILED 7 (`turn`, `turn_loop`, `microcompact`, `runtime_command_submit`,
`runtime_command_active_loop`, `prompt_admission`, `target_continuation_loop` (its options
struct compiles)). NOT compiling: `execute_turn_command`, `run_turn_loop` /
`run_regular_turn_loop`, `enqueue_runtime_command`.
turn.rs: census of this run in its header (148 errors with the wrapper removed; the wait
list and the non-wait fixes). It stays wrapped because every item reaches
`enqueue_cancellable_runtime_command` or `run_regular_turn_loop` and lane t5's skeletons
(rewind.rs had 0 functions, plugin_reference.rs / goal_summary_title.rs 1 line at 2026-12-08).
Last `ZC_LANE=t11 ./x test -p zc-core --lib runtime::` (fourth run): did not build, three
attempts, only lane t10's mid-edit `methods/streaming_recovery.rs` failing (22, 10, then 2
errors: `CancelReason::Requested`); `./x mine`: 0 diagnostics in lane t11's files; clippy-mine
0; fmt-mine applied. No test was added or changed this run (the third run's count: 220 passed).
NEXT: when lane t5's skeletons and lane t10's run_model_backed_turn_step compile: turn_loop
first, then turn.rs (fix the census list), then the drain and enqueue_runtime_command.

## THIRD RUN (2026-12-08): FOR LANE t10 (R-T10-8) -- COMPILES, 1 test pinned
`crate::runtime::methods::turn_output_token_continuation::on_runtime::has_assistant_reasoning_content(reasoning: &zc_contracts::model::index::ModelReasoningContentBlock) -> bool`

FOR LANE t6 -- `steer_turn` COMPILES (0 diagnostics, clippy clean):
`crate::runtime::methods::steering::steer_turn(runtime: &AgentRuntime, input: crate::runtime::internal_methods::SteerInputArg) -> Result<zc_contracts::interfaces::session_port::TurnSteerResult, RuntimeError>`
`steering.rs` WHOLE FILE COMPILES (all 33 functions incl. drain_pending_input,
fallback_pending_guides_to_queue, has_inline_guide_pending_input, enqueue_deferred_input, the
queue edit functions); only its runtime test stays gated (WAITS ON AgentRuntime::new).
`turn_execution_fallback.rs` WHOLE FILE COMPILES (2 pure tests pinned).
`control_only_turn.rs`: `persist_workflow_launch_user_message` compiles; `emit_control_only_user_turn`,
`run_control_only_turn_command`, `record_external_user_prompt` gated (WAITS ON lane t5's
`context::ensure_context_initialized`, itself waiting on lane t3's R-T5-12; the last also on the
skeletons `session_title` / `goal_summary_title`).
`turn_stop.rs`: `capture_assistant_persistence_anchor`, `persist_completed_assistant_step`,
`persist_output_token_limit_error_carrier` (+ types `AssistantPersistenceAnchor`,
`ModelStepStopOutcome`, the options structs) compile; `finish_model_step_without_tool_calls` and
its 3 private helpers gated (WAITS ON `turn_guide_drain::drain_inline_guide_for_next_request`).
`turn_guide_drain.rs`: its one function gated (WAITS ON lane t5's gated
`context_refresh::rebuild_context_prefix`); every other callee resolved at compile.
Also compiling now: `steering::emit_mode_changed(runtime, EmitModeChangedOptions) -> Result<(), RuntimeError>`;
`hooks::{run_session_start_hooks, run_user_prompt_submit_hooks, run_stop_hooks,
inject_hook_additional_context_into_message_history, should_continue_after_stop_hooks}` (whole
file, signatures = trait `internal_hook_methods.rs` with `runtime` first, 4 pure tests);
`turn_output_token_continuation::on_runtime::{filter_output_token_continuation_entries,
preserve_canonical_context_prefix, append_turn_request_entries, commit_turn_request_entries,
commit_assistant_to_turn_request, append_output_token_continuation,
complete_output_token_recovery, finish_output_token_recovery}`.

Step 1 DONE: all seven former skeletons written whole and wrapped (`turn_loop`,
`turn_execution_fallback`, `control_only_turn`, `turn_stop`, `hooks`,
`browser_turn_screenshot`, `turn_guide_drain`); `turn_output_token_continuation::on_runtime`
holds every runtime function of the original (all but `has_assistant_reasoning_content` in its
inner `mod unverified`, now compiling too). Probe of this run: `lanes/t11/continuation_probe.ts`.

THIRD RUN per-file state (20 files): DONE 6 (`hooks` 4 tests, `turn_execution_fallback` 2
tests, `turn_output_token_continuation` 2 tests incl. the screen's, `interaction_auto_resolution`,
`runtime_command_generation` (lane t5), and `steering` whose only gate is its runtime test);
DONE EXCEPT GATED 5 (`control_only_turn`, `turn_stop`, `runtime_command_queue`,
`goal_state_reminder`, `target_continuation_loop`); WRITTEN NOT COMPILED 9 (`turn`, `turn_loop`,
`turn_guide_drain` (compiled once, gated back on rebuild_context_prefix), `browser_turn_screenshot`,
`runtime_command_submit`, `runtime_command_active_loop`, `prompt_admission`,
`runtime_reminder_persistence`, `microcompact`); NOT WRITTEN 0.
NOT compiling: `run_control_only_turn_command`, `execute_turn_command`, `enqueue_runtime_command`
(the drain waits on execute_turn_command, run_control_only_turn_command and lane t5's three
gated drain callees). `turn.rs`: module paths corrected against the tree (compact,
plugin_reference, rewind, message_persistence, hooks, internal.prepare_agent_definitions closure,
local_turn_preparation); item names inside still unchecked; callees not written: see R-T11-4.
Last `./x test -p zc-core --lib runtime::`: 220 passed, 0 failed, 448 filtered. zc-core and
polybius: 0 errors, 0 warnings; clippy-mine clean; fmt-mine applied.
NEXT: when lane t5 un-gates ensure_context_initialized / rebuild_context_prefix, un-gate
control_only_turn, turn_guide_drain, turn_stop::finish_*; then turn.rs group by group.

## Free functions over `&AgentRuntime` that COMPILE (call as `crate::runtime::methods::<file>::<fn>`)

- `runtime_command_queue::has_active_or_queued_turn_work(runtime: &AgentRuntime) -> bool`
- `runtime_command_queue::acquire_foreground_promotion_lease(runtime: &AgentRuntime, options: AcquireForegroundPromotionLeaseOptions) -> AcquireForegroundPromotionLeaseResult`
- `runtime_command_queue::stop_active_foreground_execution(runtime: &AgentRuntime, options: Option<StopActiveForegroundExecutionOptions>) -> StopActiveForegroundExecutionResult`
- `runtime_command_queue::get_active_foreground_execution_id(runtime: &AgentRuntime) -> Option<String>`
- `interaction_auto_resolution::record_user_input_auto_resolution_update(runtime: &AgentRuntime, input: UserInputAutoResolutionUpdateInput) -> Result<(), RuntimeError>`
- `goal_state_reminder::open_goal_state_change_reminder_deferral(active_turn: Option<&mut ActiveTurnSteeringState>)` (pure)
- SECOND RUN (2026-12-08), `steering.rs` group 1 (FOR LANE t10 R-T10-4: `emit_model_selected` compiles):
  - `steering::emit_model_selected(runtime: &AgentRuntime, options: EmitModelSelectedOptions) -> Result<(), RuntimeError>`
  - `steering::release_turn_start(runtime: &AgentRuntime, turn_id: &TurnId)` (the drain waits on it)
  - `steering::reserve_turn_start(runtime: &AgentRuntime, turn_id: &TurnId, trace_context: &TraceContext, kind: ActiveTurnKind) -> Result<(), RuntimeError>` (R-T11-3: trait has no Result)
  - `steering::begin_active_turn(runtime: &AgentRuntime, turn_id: &TurnId, trace_context: &TraceContext, kind: ActiveTurnKind, steerable: bool, options: Option<BeginActiveTurnOptions>) -> Result<ActiveTurnSteeringState, RuntimeError>` (R-T11-3)
  - `steering::finish_active_turn(runtime: &AgentRuntime, active_turn: Option<&ActiveTurnSteeringState>)`
  - `steering::create_pending_input_id(runtime: &AgentRuntime, turn_id: &TurnId) -> String`
  - `steering::reject_turn_steer(runtime: &AgentRuntime, reason: TurnSteerRejectReason, options: RejectTurnSteerOptions<'_>) -> Result<TurnSteerResult, RuntimeError>`
  - `steering::set_queue_auto_drain(runtime, SetQueueAutoDrainOptions) -> Result<(), RuntimeError>`, `steering::complete_external_queue_drain(runtime)`, `steering::set_followup_mode(runtime, SetFollowupModeOptions) -> Result<(), RuntimeError>`
- Type: `target_continuation_loop::RunActiveTargetContinuationLoopOptions { base: ContinueActiveTargetLoopOptions, yield_before_first_continue: Option<bool> }`

NOT compiling (gated in place, `WAITS ON:` beside each):
- `runtime_command_queue::enqueue_runtime_command(runtime, command: RuntimeCommand)`: waits on
  its own drain `drain_runtime_command_queue`, which waits on lane t5's
  `dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started` (wrapped),
  `background_notifications::persist_background_task_notification_batch` (gated),
  `subagent_messages::persist_subagent_message_command` and `target::execute_target_continuation_command`
  (not written), and on this lane's `turn::execute_turn_command`, `steering::release_turn_start`,
  `control_only_turn::run_control_only_turn_command`,
  `target_continuation_loop::run_active_target_continuation_loop`. Request R-T11-2.
- `steering.rs`: WRITTEN WHOLE 2026-12-08 (all 33 functions of steering.ts), wrapped in
  group 1 compiles (see top), the rest gated in place. FOR LANE t10: the signature to be unwrapped first is
  `steering::emit_model_selected(runtime: &AgentRuntime, options: EmitModelSelectedOptions) -> Result<(), RuntimeError>`
  (trait `internal_methods.rs` line 771). `begin_active_turn` / `reserve_turn_start` return
  `Result` (the original throws; request R-T11-3).

## Files (20)

- `runtime_command_queue.rs`: written whole (all 14 items of the original); 4 public functions
  compile, zero diagnostics, clippy clean, fmt. Gated in place: enqueue, drain,
  release lease, run_post_command_active_target_loop, run_runtime_command,
  run_task_notification_batch, and the private helpers whose only callers are gated
  (dequeue_next_runnable_batch, runtime_command_input_id, ForegroundExecution,
  begin/finish_foreground_execution, runtime_command_abort_signal). Tests: 3 written, gated
  (2 pure ones wait on the helpers' callers, 1 on AgentRuntime::new); values pinned by
  `lanes/t11/queue_probe.ts` (run 2026-12-07, output in the test comments).
- `runtime_command_submit.rs`: written whole, gated (waits on enqueue_runtime_command).
- `runtime_command_active_loop.rs`: written whole, gated in `mod waiting` (waits on lane t5's
  persist_background_task_notification_command, persist_subagent_message_command).
- `prompt_admission.rs`: written whole, gated in `mod waiting` (waits on steering, lane t10's
  turn_model, submit). Its test (admission_intent, probe-pinned) is inside, gated.
- `target_continuation_loop.rs`: written whole; the options struct compiles; both functions
  gated in `mod waiting` (submit; lane t5's target::execute_target_continuation_command).
- `runtime_command_generation.rs`: done by lane t5.
- `interaction_auto_resolution.rs`: DONE (whole file compiles, 0 diagnostics, clippy, fmt);
  the original has no test of its own; an event test waits on AgentRuntime::new.
- `goal_state_reminder.rs`: done except gated items: `open_...deferral` compiles with 1 test
  (pinned by queue_probe.ts `openDeferral`, passes); `record_...`, `close_...`,
  `materialize_...` gated (lane t5's ensure_context_initialized,
  persist_synthetic_user_notice_for_session).
- `runtime_reminder_persistence.rs`: written, not compiled (wrapped; also waits on config
  `get_tools`, not written). Field names of `MessageInfo` / `MessagePart::text` unchecked.
- `microcompact.rs`: written, not compiled (wrapped). Module paths of the compact policy and
  the local microcompact helper are the original's names, unchecked.
- `steering.rs` (second run): written WHOLE (all 33 functions of steering.ts, original order);
  the `mod unverified` wrapper is gone; group 1 (helpers `is_current_active_turn`,
  `new_session_event`, `log_debug`, `put_opt`, `active_turn_kind_str`, and the 11 functions
  listed at the top) compiles, 0 diagnostics, clippy clean, fmt. Every other item is gated in
  place with `#[cfg(any())]` and `WAITS ON: a later group of this file` (drain and
  drain_unlocked also WAIT ON lane t5's gated `message_persistence::persist_user_prompt`;
  emit_mode_changed on `config::on_runtime::get_mode`, which takes a config). 1 test written,
  gated (WAITS ON AgentRuntime::new), pinned by `lanes/t11/steering_probe.ts` (run 2026-12-08).
  NEXT GROUP: steer_turn with its helpers (has_steer_input, steer_request,
  submission_model_execution, current_active_turn_mut), then the reservation helpers and the
  queue edit functions, then the drain.
- `turn.rs` (second run): written WHOLE (executeTurn, executeTurnCommand split into
  `execute_turn_command` / `execute_turn_body` / `execute_turn_main` / `handle_turn_failure`,
  the heartbeat thread, both reminder injections), wrapped in `mod unverified`, formatted.
  Callee paths are the original's file names, unchecked (many callees are lane t5/t10 files
  not written yet: target, hooks, context, session_title, agent_definitions, usage_observability).
- not written: `hooks`, `turn_guide_drain`, `turn_stop`, `browser_turn_screenshot`,
  `turn_execution_fallback`, `control_only_turn`, `turn_loop`;
  `turn_output_token_continuation` (runtime function `on_runtime` not added yet).
- `prompt_admission.rs` (second run): R-T11-1 voided by the coordinator; the three
  `TurnSteerInput` literals now set `tool_disallowlist` and (queue/deferred paths)
  `attachments` via `to_pending_turn_attachments` (structural TurnAttachment ->
  PendingTurnAttachment, same eight fields in the original). Still gated in `mod waiting`.

Last `./x test -p zc-core --lib runtime::` (2026-12-08): 206 passed, 0 failed, 429 filtered.
Whole zc-core build at the last check: 0 errors, 0 warnings.

## Where one to one could not be kept

- `void this.drainRuntimeCommandQueue()` runs on a named `zc_rt::registry` thread holding a
  `Weak` of the runtime (t5 STATUS section 2 rule 6); the drain flag is set on that thread.
- `beginForegroundExecution` returns a handle (controller, id); `finishForegroundExecution`
  compares by id, not by object identity (header of runtime_command_queue.rs).
- `enqueueCancellableRuntimeCommand`: no `cleanup()` at settlement (a `Resolver` has no
  settlement hook); the abort listener lives until the signal fires or drops (header).
- `TurnSteerInput` lacks `toolDisallowlist` and runtime attachments (R-T11-1).
- Gated code was written against the names of the original; field names of not-yet-existing
  callees (`TurnSteerResult` rejected receipt, `TurnSteerInput::new`) are to be checked at
  unwrap.

## Next for a successor

Step 2 of the brief: write the remaining files wrapped in `#[cfg(any())] mod unverified`,
smallest first, then `turn`, `steering` (read in parts). Then unwrap callee first.
