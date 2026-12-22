# Lane t5 status: the original's runtime object, ported one to one

## TWENTY-SECOND RUN (2026-12-21)

DONE: `runtime/methods/index.rs`: BOTH impls compile without a gate (`AgentRuntimeCoreMethods` 112 methods, `AgentRuntimeTurnMethods` 62). 28 errors with the gate off at the start, 0 at the end; no `WAITS ON` line left.
CLOSED (side changed; what in the original decided it):
- TRAIT `account_/heartbeat_target_turn_accounting` -> no `Result`; `start_/finish_target_turn_accounting` -> `Option<SessionGoal>`: the original's bodies stand in a try/catch that logs and swallows; the promise never rejects.
- FUNCTION target.rs: its own input types removed, the trait's types re-exported (`RecordTargetChangedInput` field `base`; callers target.rs, target_completion_verification.rs, goal_summary_title.rs updated). `FinishTargetTurnAccountingInput` of target.rs KEPT (methods/turn.rs, lane t11, builds it with `GoalStatus`); new `finish_target_turn_accounting_for_method` takes the trait's type (`status?: "paused"`) and maps to it.
- FUNCTION background_notifications.rs: own `BackgroundTaskNotificationInput` replaced by the trait's (identical fields) re-exported.
- TRAIT `initialize_session_shell_environment_if_needed`, `update_config`, `get_tools`, `get_context_builder` -> `Result`: synchronous in the original but a throw of `rebuildContextPrefix` / `resolveToolSearchMode` / `createContextBuilderFromSnapshot` leaves them. No caller of the trait methods existed.
- TRAIT `AgentRuntimeConfigUpdate.output_style` -> `Option<Option<_>>`: the original tests `"outputStyle" in patch`.
- WRITTEN config.rs `on_runtime::{update_config, set_execution_state, ensure_session_persisted_for_external_activity, get_context_builder, get_pending_permission_requests}` from config.ts (one lock per stretch, none across `rebuild_context_prefix` / `create_context_builder_from_snapshot`).
- TRAIT `drain_memory_extractions` -> no `Result` (scheduler `drain()` cannot reject); FUNCTION takes `Option<Option<i64>>` (absent = default 60000, null = no timeout).
- FUNCTION `cancel_background_task` takes `Option<_>` (`options = {}`); FUNCTION `list_workspace_checkpoints` takes `Option<ListWorkspaceCheckpointsOptions>`; FUNCTION `load_checkpoint_message_previews` returns an ordered `Vec<(MessageId, String)>` (`Map` insertion order, `set` of an existing key replaces in place).
- TRAIT `build_background_task_payload` overrides required: the function declares `overrides` required and reads it unguarded; the delegation passes no runtime (the function reads no `this`).
- PATHS `enqueue_subagent_message`, `create_default_subagent_port` existed in `on_runtime` modules.
- UN-GATED `record_external_user_prompt` (duplicate options type removed, title options types fixed, `goalSummaryTargetID` truthiness kept), `admit_prompt` (written against the current types: steer input literal, rejected result, scope/kind maps, `reserve_turn_start` `?`, runtime `now`), subagent.rs `resume_from_store` (two statement gates).
TESTS: `lanes/t5/method_table_probe.ts` pins `index::tests` (1, through both traits); `lanes/t5/untested_files_probe.ts` pins `dynamic_workflow_run_progress::tests` (1) and `workspace_generate_text::tests` (1).
FIXED: `prompt_admission::waiting::tests::admission_intent_overrides_only_the_admitted_delivery` (never compiled before, failed once un-gated: its fixture lacked the six fields the contract type requires); the fixture now carries them and the result is compared as a JSON value (the spread replaces one key). Not probe-pinned.
NOT DONE: tests of `dynamic_workflow_run_track` and `dynamic_workflow_run_hole_notification`.
DEVIATIONS: `get_context_builder` returns a clone of the stored builder (the original hands out the object). `build_background_task_payload` delegation has no runtime argument. `ListWorkspaceCheckpointsOptions.limit` stays `usize` (a fractional or negative JS limit is not representable; negative means no limit there anyway).
REQUESTS: lane t11 (methods/turn.rs): build target.rs's finish input from `TargetTurnAccountingStatus` so that the target.rs duplicate type and `finish_target_turn_accounting_for_method` can go.

## TWENTY-FIRST RUN (2026-12-21)

DEFECT REMOVED: permission_full_access.rs no longer keeps `appliedGrants` in a process-wide map keyed by the runtime's address. It is the field `applied_permission_grants: HashSet<String>` of `AgentRuntimeInternal` (internal.rs, initialised empty in agent_runtime.rs `AgentRuntime::new`); read and written under the runtime's one lock (the write sits in the same critical section as the mode/plan/intent update). No Drop cleanup. Test `two_runtimes_built_one_after_the_other_do_not_share_applied_ids`.
runtime.rs: no gate left; the three re-exports (start, settings, workspace_generate_text) compile; header corrected.
DONE (compile, no gate): `methods/dynamic_workflow_run_start.rs` (`start_saved_workflow_run`, `StartSavedWorkflowRunInput`, `StartSavedWorkflowRunResult` + `to_json`, `StartSavedWorkflowRunFailure`, `bounded_compile_diagnostics` over `zc_dwf::CompileDiagnostic`); `methods/dynamic_workflow_run_settings.rs` (`amend_workflow_run_settings`, `AmendWorkflowRunSettingsInput` with `Maybe` three-state fields, `AmendWorkflowRunSettingsResult` + `to_json`, `AmendWorkflowRunSettingsRejection`).
DEVIATIONS: both return `Result<_, RuntimeError>`: a throw of the original before the submit/amend (analyzer host missing, a port error of getTask/getScript/retuneConcurrency/defaultConcurrency, ensureContextInitialized) is `Err`. settings: the meta of the settings turn is built as JSON and crosses into zc_shared's `WorkflowLaunchMeta` through serde (the contracts' `bound_workflow_launch_meta` takes the contracts type); `ceiling`/`maxConcurrency` from/to are `u64` (negative clamps to 0). The absent-executor case logs the JS TypeError text.
`methods/index.rs`: WRITTEN, both impls (`AgentRuntimeCoreMethods` 112 methods, `AgentRuntimeTurnMethods` 62 methods; delegation lines generated from the trait declarations) stand inside `#[cfg(any())]`. Both were compiled with the gate off: only the methods below fail (28 errors), each named in a `WAITS ON` line at the impl's top:
- core: methods/config.rs runtime-first `update_config`, `get_context_builder`, `set_execution_state`, `ensure_session_persisted_for_external_activity` (absent); config.rs `on_runtime::get_tools` returns `Result` (trait `Vec`); methods/session_shell_environment.rs `initialize_session_shell_environment_if_needed` returns `Result<bool>` (trait `bool`); methods/control_only_turn.rs `record_external_user_prompt` (gated); methods/background_notifications.rs `enqueue_background_task_notification` (own input type); methods/subagent_messages.rs `enqueue_subagent_message` and methods/subagent.rs `create_default_subagent_port` (not found); helpers/project_memory_extraction.rs `drain_memory_extractions` (arg `Option<u64>`, no `Result`); methods/target.rs `record_target_changed`, `continue_active_target_if_idle`, `account_target_turn_completion`, `start_/heartbeat_/finish_target_turn_accounting` (own input types, some without `Result`).
- turn: methods/prompt_admission.rs `admit_prompt` (gated, lanes t1/t11); config.rs runtime-first `get_pending_permission_requests` returning `Vec`; methods/background.rs `cancel_background_task` (non-Option options) and `build_background_task_payload` (no runtime parameter, non-Option overrides); methods/workspace_checkpoints.rs `list_workspace_checkpoints` (takes `limit`) and `load_checkpoint_message_previews` (`HashMap`, trait `Vec`) (lane t13).
REQUESTS: (1) owner of crates/zc-core/src/index.rs (not lane t5): the `#[cfg(any())]` on the re-export of `AmendWorkflowRunSettingsInput`, `AmendWorkflowRunSettingsResult`, `StartSavedWorkflowRunResult`, `WorkspaceGenerateTextInput`, `WorkspaceGenerateTextResult` (line 128) can go; all five exist. (2) owners of the files above: align each free function with the trait signature, then index.rs un-gates.
TESTS (probes run 2026-12-21, HOME = lanes/t5/scratch): `lanes/t5/permission_full_access_probe.ts` pins `permission_full_access::tests` (2); `lanes/t5/workflow_start_settings_probe.ts` pins `dynamic_workflow_run_start::tests` (2) and `dynamic_workflow_run_settings::tests` (2). 9 of 9 pass in the modules touched. NOT done: tests of dynamic_workflow_run_track, hole_notification, progress, workspace_generate_text; the busy-queue refusals of permission_full_access (the fixture store has no commitPermissionFullAccess).
NEXT: the four untested files; config.rs `set_execution_state` / `ensure_session_persisted_for_external_activity` / runtime-first `update_config` / `get_context_builder` / `get_pending_permission_requests` (lane t5 owns config.rs).

## TWENTIETH RUN (2026-12-21)

Stopped at a finished file for context: 7 of the 9 skeletons written whole and compiling (0 diagnostics in lane t5's files, `./x mine`); `dynamic_workflow_run_start.rs`, `dynamic_workflow_run_settings.rs` and `methods/index.rs` NOT written (still one-line skeletons). No `#[cfg(any())]` gate in any file of this run.
DONE (compile, no gate): `methods/background_bash_output.rs` (`read_background_bash_output(runtime, work_id, Option<&SessionId>)`, matches the trait signature of internal_turn_methods.rs:715); `methods/dynamic_workflow_run_track.rs` (`track_resumed_dynamic_workflow_run(runtime, TrackResumedDynamicWorkflowRunInput)`); `permission_full_access.rs` (`grant_permission_full_access(runtime, &str, Option<&CancelToken>) -> Result<String, RuntimeError>`, matches `AgentRuntimeCoreMethods`); `methods/dynamic_workflow_run_settings_turn.rs` (`enqueue_settings_turn`, `from_to`, `build_settings_message_text`, `run_settings_of_snapshot`, `RunSettings`, `SettingsTurn`, `SettingsMessageTextInput`); `methods/dynamic_workflow_run_hole_notification.rs` (`notify_hole_reached`, `HOLE_REACHED_EVENT_TYPE`); `methods/dynamic_workflow_run_progress.rs` (`record_dynamic_workflow_run_progress(runtime, DynamicWorkflowRunProgressInput)`, matches internal_methods.rs:626); `methods/workspace_generate_text.rs` (`test_model_connectivity`, `generate_workspace_text`, `WorkspaceGenerateTextInput`, `WorkspaceGenerateTextResult`, `ModelConnectivityTestInput`, `WorkspaceModelCallOptions`).
DEVIATIONS: workspace_generate_text: the operation telemetry (`agentTelemetry.detached` and its finish calls) is not ported (PORTING.md section 7, no telemetry); `result.usage` is always `Some`. settings_turn: the meta and amend types are zc_shared's `workflow_row_meta` ones (the command queue's `ControlOnlyTurnRuntimeCommand.workflow_launch` binds them). permission_full_access: `appliedGrants` is a process-wide map keyed by the runtime's address; a cancelled `signal` given as `None` commits with a fresh token; hole/progress notifications cast JS numbers to the meta's `u64` with `as`.
REQUESTS: (1) owner of `runtime/agent_runtime.rs` (`impl Drop for AgentRuntime`): also clear the `applied_grants` entry of permission_full_access.rs (needs a `pub fn applied_grants_delete(runtime)` there, to be added with it), else a later runtime at the same address inherits applied ids. (2) owner of `runtime/runtime.rs`: the gate on the `workspace_generate_text::{WorkspaceGenerateTextInput, WorkspaceGenerateTextResult}` re-export can go.
TESTS (probes run 2026-12-21 from lanes/t5/scratch): `background_bash_output::runtime_tests` 2 (pinned by `lanes/t5/background_bash_output_probe.ts`), `dynamic_workflow_run_settings_turn::tests` 3 (pinned by `lanes/t5/settings_turn_probe.ts`): 5 of 5 pass. No tests yet for track, permission_full_access, hole, progress, workspace_generate_text.
NEXT: `dynamic_workflow_run_start.rs` (325), `dynamic_workflow_run_settings.rs` (397, uses settings_turn), then `methods/index.rs` (the impls of `AgentRuntimeCoreMethods` and the trait of internal_turn_methods.rs).

## NINETEENTH RUN (2026-12-09)

STOPPED by the coordinator (usage limit) before the first edit. No code file changed this run; the nine skeletons and `methods/index.rs` are still one-line skeletons.
Survey for the next run (original line counts): background-bash-output 12, dynamic-workflow-run-track 45, permission-full-access 110, settings-turn 123, hole-notification 148, progress 203, workspace-generate-text 275, start 325, settings 397, index 395.
Found in the crate: `ExecutionPort::read_background_bash_output(task_id, session_id)` + `ExecutionOptionalMethod::ReadBackgroundBashOutput` (zc-contracts execution_port.rs); `ToolExecutor::track_external_background_task(tool_call, output, trace, turn_id)` (tool/executor/types.rs); `activate_dynamic_workflow_tools(runtime, ActivateDynamicWorkflowToolsInput)` (methods/dynamic_workflow_activation.rs); `CREATE_WORKFLOW_TOOL_NAME` (zc-contracts tools/create_workflow.rs); for permission-full-access: `read_runtime_execution_state`, `build_execution_state_entry` (execution_state.rs), `unpublished_permission_grants_{get,set,delete}`, `recover_pending_permission_grant` (permission_grant_recovery.rs), `SessionStoreOptionalMethod::CommitPermissionFullAccess`, `CommitPermissionFullAccessInput`, `PERMISSION_FULL_ACCESS_ENTRY`, `permission_full_access_receipt_schema` (parse with zod3). Trait signatures that bind: `AgentRuntimeCoreMethods::grant_permission_full_access(&self, &str, Option<&CancelToken>) -> Result<String, RuntimeError>` (internal_methods.rs), `read_background_bash_output(&self, &str, Option<&SessionId>)` (internal_turn_methods.rs:715). No `impl` of either trait exists yet: index.rs is to be that impl.

## EIGHTEENTH RUN (2026-12-09)

COMPILES (0 errors, `./x mine`): `crate::runtime::methods::resume::resume_from_store(runtime: &AgentRuntime, options: Option<ResumeSessionOptions>) -> Result<ResumeSessionResult, RuntimeError>` (types from `crate::runtime::types`). Lane t12: the statement gate on `resume_from_store(&child_runtime, Some(resume_options))?` in methods/subagent.rs can go.
With it: the private helpers `sync_persisted_session_title_for_resume`, `has_restored_title_event`, `extract_persisted_env_info` (resume.ts is now ported whole). Deviations: the message history is moved out of the state while `hydrateMessageHistoryFromSession` fills it (no lock across the hydrator's artifact reads) and put back at once; `hydrateReadFileStateFromSession` uses the port hydrator's input mapping of methods/rewind_message.rs; `modelSelection` of the result is `None` (the original's return never sets it).
TESTS (live over `test_runtime_with` + `RecordingSessionStore`, pinned by `lanes/t5/resume_from_store_probe.ts`, run 2026-12-09): `resume_restores_one_user_and_one_assistant_message`, `resume_restores_a_tool_call_and_its_result`, `resume_of_an_empty_session_restores_nothing`, `resume_from_a_store_without_the_optional_methods`, `resume_without_a_store_or_a_session_fails`: 5 of 5 pass. Fixture: `RecordingSessionStore::new_port_with_session_entries()` (implements answers `saveSessionEntry`/`sessionEntries` as the original store has them; `new_port` keeps answering them absent).
ITEM 2 DONE: `compact_summary_model_request::runtime_tests` (`a_streamed_summary_folds_into_one_result`, `a_stream_without_finish_fails`) run `on_runtime::run_compact_summary_model_request` over a scripted streaming `Model` (base `TestRuntimeModel`); pinned by `lanes/t5/compact_summary_stream_probe.ts` (run 2026-12-09): 2 of 2 pass.
Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 348 passed, 0 failed, 438 filtered out.
NOT DONE this run: item 3 (the 10 skeletons) and item 4 (`methods/index.rs`): stopped at a finished item for context.
Also un-gated: the whole of methods/session_shell_environment.rs (`restore_session_shell_environment_selection_for_resume`, `apply_session_shell_environment`, `initialize_session_shell_environment_if_needed` -> `Result<bool, RuntimeError>`).

## SEVENTEENTH RUN (BRIEF-14, 2026-12-09)

COMPILES (0 errors in lane t5 files by `./x mine`):
- R-T13-3: `crate::runtime::methods::resume::inject_target_state_into_message_history(runtime: &AgentRuntime, target: Option<&SessionGoal>)`.
- `crate::runtime::methods::plugin_reference::inject_plugin_reference_reminder_from_turn` (no gate in the file).
- `crate::runtime::methods::background_notifications::enqueue_background_task_notification(runtime: &AgentRuntime, notification: BackgroundTaskNotificationInput)` (lanes t6 and t12: your statement gates on it can go).
- `crate::runtime::methods::dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder(runtime: Weak<AgentRuntime>, clock: Arc<dyn Clock>) -> WorkflowBlockedReminderClock`.
- `crate::runtime::methods::target::continue_active_target_if_idle(runtime: &AgentRuntime, options: Option<ContinueActiveTargetIfIdleOptions>) -> Result<Option<TurnResult>, RuntimeError>`; `execute_target_continuation_command` calls `turn::execute_turn_command` (no gate).
- THE CONSTRUCTOR HAS NO GATE AT ALL: the workflow blocked reminder statement is live.
- R-T11-3: `begin_active_turn` / `reserve_turn_start` already return `Result<_, RuntimeError>` in `internal_methods.rs` (no change needed).

TESTS (live over `test_runtime`): new `resume::runtime_tests::the_target_state_becomes_one_attachment` (pinned by `lanes/t5/inject_target_state_probe.ts`); `usage_observability::tests::a_tool_usage_record_reaches_only_a_usage_store` un-gated onto `test_runtime_with` + `RecordingSessionStore::new_usage_port()` (new fixture half: `as_usage_store`, `tool_usage_records()`), re-pinned by `lanes/t5/usage_store_fixture_probe.ts` (the fixture's session id and registry add `sideEffectScope`/`readOnly`/`destructive`); compared as JSON values because the contract's `ToolUsageRecord` serializes `approvalStatus,status,startedAt` where the original's literal has `startedAt,status,approvalStatus` (same keys, same values). Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 326 passed, 0 failed, 429 filtered out.

NOT DONE this run: item 5 second test (`compact_summary_model_request::on_runtime::run_compact_summary_model_request` with a scripted streaming `Model`), item 7 (10 skeletons, `methods/index.rs`).

NOT DONE, R-T13-1: `scope: Option<RewindScope>` on `RewindConversationToMessageOptions` is NOT added: lane t13's `methods/rewind_message.rs` builds the struct with three full literals (lines 553, 567, 653) without struct update syntax, so the field would break their file. Request: lane t13: move the third parameter into the options (add `scope` to the struct and the three literals in one edit; the struct is in `runtime/internal_turn_methods.rs`, lane t5 agrees to the field).

## THE CONSTRUCTOR (sixteenth run, BRIEF-13, 2026-12-09)

COMPILES: `crate::runtime::agent_runtime::AgentRuntime::new(session_id: SessionId, config: AgentRuntimeConfig, deps: AgentRuntimeDeps) -> Result<Arc<AgentRuntime>, RuntimeError>` (`Err` only where the original throws: a `deps.context_builder` whose build fails). Lane t12: call it for the child runtime.

Statement gates in it (R-T10-12), ONE:
- `runtime.lock().workflow_blocked_reminder = Some(Arc::new(create_workflow_blocked_reminder(runtime.weak(), Arc::new(SystemClock::new()))))`, first statement of phase 2. WAITS ON `methods::dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder` (`mod unverified`, waits on lane t11's `runtime_command_queue::enqueue_runtime_command` through `enqueue_background_task_notification`). While absent: the runtime has no workflow blocked reminder clock (no reminder when a dynamic workflow run blocks while the runtime is idle); the field stays `None`.

Called directly: `create_default_subagent_port` (lane t12), `initialize_runtime_tooling` (lane t6), `initialize_message_history_from_context`, `start_mcp_startup`. The constructor does not call `enqueue_runtime_command`.

Name fixes at un-gating (Rust bridges, no behaviour change): `ExecutionStateInput.mode` is the wire string (`CollaborationMode::as_str`), the resolved `ExecutionPermissionMode` maps back variant for variant to `CollaborationMode`; the config's shared `BuiltInModelSelectionOverrides` is copied field for field into the reader's `BuiltInSubagentModelSelectionOverrides`; `max_concurrency` u64 -> usize; `ToolSchedulerOptions.read_only_tools: None` (the original passes only maxConcurrency).

FIXTURE: `agent_runtime::test_support::{test_runtime, test_runtime_with, test_deps, test_model_factory, test_session_id, test_trace, TestRuntimeModel}` compile (no gate).

TESTS: 14 runtime test modules un-gated (background, background_notifications, context, context_refresh, events, mcp, message_persistence, residency, resume, target, timeline_persistence, config, session_mode_port, helpers::agent_listing). 1 failure, re-gated with its cause: `config::on_runtime::runtime_tests::get_tools_fills_the_cache_and_invalidate_clears_it` expected the probe's 30 tool names, got 17 (missing WebSearch, ToolSearch, the ten dynamic workflow tools, ListModels): their entries are gated in `tool::handlers::index::built_in_tools` (lane t7), not a constructor gate; expected value unchanged. Still gated: `usage_observability::a_tool_usage_record_reaches_only_a_usage_store` (written against a `crate::runtime::test_fixtures` module that does not exist; needs rewriting onto `test_runtime_with` + `RecordingSessionStore`).
Counts: `-- runtime_tests` 25 passed 0 failed (26 ran, 1 re-gated as above). Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 322 passed, 0 failed, 423 filtered out. Items 3 to 6: NOT DONE this run.

## FIFTEENTH RUN (BRIEF-12, 2026-12-08)

COMPILE NOW (lane t11: un-gate from this list; zc-core and polybius 0 errors 0 warnings,
clippy-mine 0, fmt-mine applied):
- ITEM 1: `methods::target::execute_target_continuation_command(runtime: &AgentRuntime, options: crate::runtime::command_queue::TargetContinuationRuntimeCommandOptions) -> Result<Option<TurnResult>, RuntimeError>` (top level of target.rs, out of `mod waiting`). ONE STATEMENT GATE (R-T10-12): its final `execute_turn_command(..)` call, WAITS ON `crate::runtime::methods::turn::execute_turn_command` (lane t11, `mod turn_body`); while absent the function prepares and logs the continuation and answers `Ok(None)`. Un-gating: drop the `cfg`, the `let _ = (..)` and the trailing `Ok(None)`. `continue_active_target_if_idle` stays in `mod waiting` (WAITS ON lane t11's `runtime_command_submit::enqueue_cancellable_runtime_command`).
- ITEM 1: `methods::dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started(runtime: &AgentRuntime, command: &RuntimeCommand)` compiles (it did since the ninth run; it was never inside `mod unverified`). `mod unverified` (`create_workflow_blocked_reminder`, the constructor's callee) still WAITS ON `methods::background_notifications::enqueue_background_task_notification` -> lane t11's `runtime_command_queue::enqueue_runtime_command`.
- ITEM 1: `methods::target_completion_verification::{verify_active_target_completion_for_continuation(runtime, VerifyActiveTargetCompletionForContinuationInput { abort_signal: Option<CancelToken>, target: SessionGoal, trace_context: TraceContext }) -> Result<Option<TargetCompletionVerificationResult { target, verification: GoalCompletionVerificationOutput }>, RuntimeError>}` WHOLE FILE (405 original lines). `target_completion_verification_telemetry.rs`: header only, telemetry not ported (PORTING 7), the verification runs directly. `target::maybe_target` is `pub(crate)`.
- ITEM 2: `methods::mcp::{initialize_mcp(runtime: &AgentRuntime, trace_context: &TraceContext) -> Result<(), RuntimeError>, refresh_mcp_tools_if_changed(runtime, &TraceContext) -> Result<(), RuntimeError>}` + private `registration_options`, `build_plugin_id_by_server_name`, `mcp_tools_signature`: no gate left in mcp.rs (options = `mcp::index::on_registry::RegisterMcpToolsOptions`, the two computed values in `Some(..)`).
- ITEM 2: `methods::compact_active::on_runtime::compact_active_conversation(runtime: &AgentRuntime, custom_instructions: Option<&str>, turn_trace_context: &TraceContext, events: &mut Vec<SessionEvent>, options: Option<CompactActiveConversationOptions>) -> Result<CompactActiveConversationResult, RuntimeError>` COMPILES (all name fixes applied; screen code, public signatures and tests unchanged).
- ITEM 2: `methods::compact::{execute_manual_compact(runtime, input: &str, custom_instructions: Option<&str>, turn_id, turn_trace_context, tail: ManualCompactTail<'_>) -> Result<TurnResult, RuntimeError>, auto_compact_if_needed(runtime, trace, events: &mut Vec<SessionEvent>, abort: Option<&CancelToken>, context: &mut AutoCompactLoopContext) -> Result<AutoCompactOutcome, RuntimeError>, reactive_compact_after_context_exceeded(runtime, original_error: &RuntimeError, trace, events, abort, context: &mut ReactiveCompactLoopContext) -> Result<CompactAttemptOutcome, RuntimeError>}` COMPILE (no gate left in compact.rs; signatures exactly as in the twelfth run below).
- Additions beside existing code: `helpers::agent_listing::on_runtime::collect_runtime_agent_listing_by_names(runtime, entries, tool_names: &[String]) -> Option<RuntimeAttachmentEntry>` (the existing `collect_runtime_agent_listing` delegates to it; compaction's `agent_listing_tools` is a list of names); `compact_summary_model_request::on_runtime::summary_of` made `pub`.
- Rust bridges in compact_active (not behaviour changes): the caller's `events` is moved into the status sink's `Arc<Mutex<Vec<_>>>` for the summary request and moved back after it; the screen's post-compact read-state reminders (source always `resume_referenced_session_context`) become `system_reminder_attachment_entry(..)`; `readFileState.clear()` = an empty `ReadFileStateMap` (it has no `clear`); `PlanFileError` -> `Invalid` core error / `Cancelled` "This operation was aborted" / `FileSystem` message.
- ITEMS 3 to 6: NOT DONE (item 3 waits on lane t6's `crate::plugin_reference`, not written; items 4 to 6 not started: context budget).
- Skeletons left in the lane: 10 (target_completion_verification{,_telemetry} done).
- Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 296 passed, 0 failed, 418 filtered out.

## FOURTEENTH RUN (BRIEF-11 + addendum, 2026-12-08)

COMPILE NOW (lib build: 0 diagnostics in lane t5's files; the crate's other errors are all in
lane t10's `turn_model_step.rs`, mid-unwrap, so borrow check and lints of the files below run
only once that file compiles):
- ITEM 1 (R-T5-21 applied): `methods::title_generation_sidecar::{retain_title_model_context(runtime, off_peak_execution_id: Option<&str>) -> TitleModelContext` (off-peak branch not ported: explicit title selection, else the session selection; binding always None), `generate_title_candidate(runtime, input: &str, GenerateTitleCandidateOptions { message_id, query_source, trace_context, model_context }) -> Result<Option<GeneratedTitleCandidate>, RuntimeError>`}; `methods::session_title::{maybe_start_session_title_generation, maybe_start_deferred_session_title_generation, maybe_start_session_title_generation_from_external_input}` (signatures as in the twelfth run below); `methods::goal_summary_title::maybe_start_goal_summary_title_generation(runtime, input, target_id, Option<GoalSummaryTitleOptions>) -> bool`. Modules renamed `waiting` -> `on_runtime`, re-exported at the file top level as before.
- ADDENDUM: `impl From<zc_contracts::model::index::ModelProtocolError> for RuntimeError` (runtime/types.rs): `Thrown { name: ModelProtocolError::NAME, message, code: code.as_str(), context }`, identical to the local `model_protocol_error` of lane t10's model.rs / sample_model.rs, which may drop theirs. No new field or variant: size of RuntimeError unchanged.
- ITEM 2: `helpers::compact::on_runtime::maybe_local_microcompact_runtime_entries(MaybeLocalMicrocompactRuntimeEntriesInput<'_>) -> Result<RuntimeMicrocompactResult, RuntimeError>` (also re-exported as `helpers::compact::*`); `RuntimeMicrocompactResult.payload: Option<crate::compact::microcompact::LocalMicrocompactBoundaryPayload>`. Test `runtime_microcompact_equals_the_probe` (probe `lanes/t5/microcompact_runtime_probe.ts`, imports the original from `ref/ZCodium-build`, run today) written; passes (see the counts below).
- ITEM 3 (callees in lane t5's own files, ALL COMPILE; inherited code, public signatures and tests unchanged, polybius 0 errors):
  - `helpers::compact_selection`: one core per selection function, parameterized by a fallible estimate (`EntryTokenEstimate<'_, E, X> = &dyn Fn(&[E]) -> Result<i64, X>`); the screen's public functions pass the per-entry estimate (`X = Infallible`). New `compact_selection::on_runtime::{impl CompactRuntimeEntry for RuntimeMessageEntry, impl CompactPostEntry for RuntimeMessageEntry (assistant tokens invalidated), estimate_runtime_entry_tokens(&[RuntimeMessageEntry], use_mid_conversation_system: bool) -> Result<i64, RuntimeError>, prompt_too_long_cause_from_error(&RuntimeError) -> PromptTooLongCause, select_compact_entries_after_prompt_too_long(current_groups_preserved: usize, entries, cause: &RuntimeError, trigger, use_mid: bool) -> Result<Option<CompactEntrySelection<RuntimeMessageEntry>>, RuntimeError>, select_compact_entries_for_initial_prompt_too_long(entries, &RuntimeError, trigger, bool) -> same, truncate_compact_summary_request_entries_after_prompt_too_long(attempt: i64, &RuntimeError, entries, bool) -> Result<Option<Vec<RuntimeMessageEntry>>, RuntimeError>}`.
  - `helpers::compact_preservation::on_runtime::select_persisted_compact_tail(&dyn SessionStorePort, &SessionId, groups_preserved: usize, &MessageId) -> Result<PersistedCompactTail, RuntimeError>` (store messages + session revert -> active_session_messages -> is_compact_preservable_session_message -> the existing core).
  - `methods::compact_summary_model_request::on_runtime::{RuntimeCompactModelRequest { abort_signal, max_output_tokens: i64, messages: Vec<ModelInputMessage>, metadata: LogContext, compaction_outer_attempt: i64, compaction_trigger, operation_id, status_sink: Arc<dyn ModelStatusSink>, preserve_provider_stream_boundaries, trace_context, tools, tool_search_enabled, refresh_runtime_headers_before_attempt }, run_compact_summary_model_request(Option<Arc<dyn Logger>>, &dyn Model, &RuntimeCompactModelRequest) -> Result<RuntimeModelTextResult, RuntimeError>}`: private `RuntimeSummaryModel` implements `CompactSummaryModel<ModelInputMessage>` over `&dyn Model` with the original's stream state machine; the existing core decides the fallback. No test yet (needs a scripted `Model` + stream; candidate for the next run).
  - STILL GATED: `compact_active::on_runtime::compact_active_conversation`, WAITS ON `methods::mcp::initialize_mcp` only (lane t6's `register_mcp_tools` existed mid-edit at stop, not listed in lane t6's STATUS). The module text of compact_active.rs lists the name fixes the un-gating needs. Hence `methods/compact.rs`'s three entry points STAY GATED.
- ITEMS 4 to 6: NOT DONE (item 4 waits on lane t6's listing of register_mcp_tools; plugin_reference module present as skeleton-sized files, 14 lines total, at stop).
- Skeletons left in the lane: 12 (unchanged).
- Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 293 passed, 0 failed, 417 filtered out. zc-core whole build 0 errors 0 warnings; polybius 0; clippy-mine 0; fmt-mine done.

## THIRTEENTH RUN (BRIEF-10 + addendum R-T10-10, 2026-12-08)

COMPILE NOW (lanes t10/t8/t11: un-gate from this list):
- R-T10-10: `methods::resume::to_schedule_state(runtime: &AgentRuntime, schedule: &crate::tool::scheduler::ToolSchedule) -> crate::agent::turn_state::ToolScheduleState` (test gated on AgentRuntime::new, probe `lanes/t5/schedule_state_probe.ts`, run today)
- ITEM 1: `methods::usage_observability::record_model_usage_fact(runtime: &AgentRuntime, input: RecordModelUsageFactInput<'_>) -> Result<(), RuntimeError>` (always Ok, as record_turn_usage_fact). Input = the original's `RecordModelUsageInput` field for field, NO Default (Model, TraceContext have none), name every field:
  `pub struct RecordModelUsageFactInput<'a> { assistant_message_id: Option<MessageId>, attempt_index: Option<i64>, error: Option<RuntimeError>, events: &'a [SessionEvent], model: Arc<dyn zc_contracts::model::model::Model>, network_event_start_index: usize, parent_user_message_id: Option<MessageId>, query_source: String, result: Option<RuntimeModelTextResult>, started_at: i64, status: ModelUsageFactStatus, tool_call_count: Option<i64>, trace_context: TraceContext }`
  `pub type ModelUsageFactStatus = TurnUsageFactStatus;` (enum Completed | Error | Cancelled; no `as_str`). Events BORROWED (`readonly SessionEvent[]`): a caller holding `Mutex<Vec<_>>` clones into a local and passes `&snapshot`. `error_info_for` now takes the failed network event (original's 2-parameter form); test `the_error_info_follows_the_original_branches`, probe `lanes/t5/usage_model_probe.ts`.
- ITEM 2 (partial): `OffPeakRuntimeExecution.authority: off_peak::model_binding::OffPeakTicketAuthority` compiles (plain data: `new(ticket_id, provider_id, provider_error_code)`, getters). `create_binding` NOT written: PORTING section 7 (off-peak = no behaviour; lifecycle transitions unported); ruling asked, R-T5-21 in REQUESTS.md. Therefore STILL GATED: `retain_title_model_context`, `generate_title_candidate` (calls it; its two usage calls are already adapted to item 1's input), session_title's three `maybe_start_*`, `maybe_start_goal_summary_title_generation`.
- ITEM 3 (part): `methods/compact_persistence.rs` WHOLE, compiles: `build_compact_timeline_payload(runtime, &CompactTimelineContext, CompactTimelineUpdate) -> CompactTimelinePayload`, `persist_compact_timeline(runtime, &CompactTimelinePayload, &TraceContext) -> Result<(), RuntimeError>`, `finish_compact_timeline_failure(runtime, FinishCompactTimelineFailureOptions<'_>) -> Result<(), RuntimeError>` (logs, never throws the persist failure), `recover_interrupted_compact_timelines(runtime, &mut [MessageWithParts], &TraceContext) -> Result<usize, RuntimeError>` (trait corrected to `&mut`: the original assigns into the parts), `persist_compact_summary(runtime, &MessageId, content, summary, &CompactBoundaryPayload, &TraceContext, Option<PersistCompactSummaryOptions>) -> Result<(), RuntimeError>`, `compact_failure_error(&RuntimeError) -> CompactFailureError`.
- ITEM 3 (more): COMPILE: `compact_active_helpers::on_runtime::{persist_compact_timeline_event(runtime, SessionEventType, &CompactTimelinePayload, &TraceContext, &mut Vec<SessionEvent>) -> Result<(), RuntimeError>, build_compact_summary_request_messages(&[RuntimeMessageEntry], &str, BuildCompactSummaryRequestMessagesOptions { use_mid_conversation_system, loaded_tool_call_ids }) -> Result<Vec<ModelInputMessage>, RuntimeError>}`; `helpers::plan_file_continuity::read_approved_plan_file_reference_entry(&dyn FileSystemPort, session_id, Option<TraceContext>, workspace_root, &CancelToken) -> Result<Option<RuntimeMessageEntry>, PlanFileError>`.
  WRITTEN WHOLE, GATED IN PLACE: `compact_active::on_runtime::compact_active_conversation(runtime, custom_instructions: Option<&str>, &TraceContext, &mut Vec<SessionEvent>, Option<CompactActiveConversationOptions>) -> Result<CompactActiveConversationResult, RuntimeError>` (signature = the trait's). WAITS ON (module text lists them): `helpers::runtime_provider_request_messages::prepare_runtime_provider_request` (t6), `methods::mcp::initialize_mcp` (gated on mcp::index::register_mcp_tools), `helpers::project_memory_recall::reset_project_memory_recall` (t6), the runtime-shaped forms of lane t2's screen helpers (selection fns with use_mid_conversation_system; `select_persisted_compact_tail` over the session store; `run_compact_summary_model_request` over the runtime Model with the full request: needs a `CompactSummaryModel` impl over `Arc<dyn Model>` or a runtime-shaped request, NOT written). Unchecked code: expect name fixes on un-gating. Telemetry wrapper dropped (PORTING 7). Hence compact.rs's three entry points STAY GATED.
- ITEM 4: `methods/plugin_reference.rs` WRITTEN WHOLE, GATED IN PLACE: `inject_plugin_reference_reminder_from_turn(runtime, user_input: &str, &TraceContext, tool_disallowlist: Option<&[String]>) -> Result<(), RuntimeError>` (always Ok; matches turn.rs's call) + the three collectors. WAITS ON lane t3's `crate::plugin_reference::{extract_plugin_references, build_plugin_reference_reminder_body, BuildPluginReferenceReminderBodyInput, LivePlugin{McpServer,Skill,Subagent}}` (all four files 1-line skeletons) and `methods::mcp::initialize_mcp`.
- NOT DONE: item 5 (lane t8's `maybe_local_microcompact_messages<T: LocalMicrocompactMessage>` exists now, 802-line file: match the types in helpers/compact.rs on_runtime and un-gate, with a probe), item 6 (BRIEF-9 items 2 to 6), `create_binding` (R-T5-21). Skeletons left in the lane: 12 (background_bash_output, dynamic_workflow_run_{hole_notification,progress,settings,settings_turn,start,track}, methods/index, target_completion_verification{,_telemetry}, workspace_generate_text, permission_full_access).
- Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 288 passed, 0 failed, 416 filtered out. zc-core and polybius 0 errors, clippy-mine 0, fmt-mine done.
  CALLERS (lane t10): sample_model.rs: name the 4 missing fields `None`, `events: &snapshot`, add `?` or `let _ =`; turn_model_step_usage.rs: `status:` takes the enum, not `.as_str()`; add `attempt_index: None`.

## TWELFTH RUN (BRIEF-9, 2026-12-08): the six skeletons the turn calls

COMPILE NOW (lane t11/t10: un-gate from this list):
- `methods::compact::estimate_current_model_input_tokens(messages: &[ModelInputMessage], source_entries: &[Option<RuntimeMessageEntry>]) -> i64`
- `methods::compact::compact_model_messages(&[ModelInputMessage]) -> Vec<CompactModelMessage>` (pub(crate), Rust bridge to the compact policy's message type)
- `methods::compact_log_context::auto_compact_decision_log_context(&AutoCompactDecision) -> serde_json::Map<String, Value>` (whole file)
- `methods::usage_observability::record_turn_usage_fact(runtime, RecordTurnUsageFactInput<'_>) -> Result<(), RuntimeError>` (always Ok; struct `RecordTurnUsageFactInput { completed_at: i64, error: Option<RuntimeError>, events: &[SessionEvent], started_at: i64, status: TurnUsageFactStatus, trace_context: TraceContext, turn_id: TurnId, user_message_id: Option<MessageId> }`, NO Default: TraceContext has none; enum `TurnUsageFactStatus { Completed, Error, Cancelled }`)
- `methods::title_generation_sidecar::{normalize_title_input(&str) -> String, build_title_messages(&str) -> Vec<ModelInputMessage>, clean_generated_title(&str) -> Option<String>, positive_timeout_ms(Option<u64>) -> u64, log_title_generation_skipped(runtime, query_source: &str, trace_context: &TraceContext, reason: &str), TitleModelContext { selection, request_dependencies, binding }.release(), SESSION_TITLE_QUERY_SOURCE, GOAL_SUMMARY_TITLE_QUERY_SOURCE}`; 4 tests (probe `lanes/t5/title_sidecar_probe.ts`, run today)
- `methods::session_title::{set_custom_session_title(runtime, SetCustomSessionTitleInput) -> Result<(), RuntimeError>, persist_generated_session_title(runtime, PersistGeneratedSessionTitleInput) -> Result<(), RuntimeError>, MaybeStartSessionTitleGenerationOptions { defer_if_provider_runtime_headers_refresh, goal_summary_target_id, off_peak_execution_id } (Default)}` and the private first-query-edit checks
WRITTEN, GATED IN PLACE (`mod waiting`):
- compact.rs `execute_manual_compact(runtime, input, custom_instructions: Option<&str>, turn_id, turn_trace_context, tail: ManualCompactTail<'_>) -> Result<TurnResult, RuntimeError>`, `auto_compact_if_needed(runtime, trace, events: &mut Vec<SessionEvent>, abort: Option<&CancelToken>, context: &mut AutoCompactLoopContext) -> Result<AutoCompactOutcome, RuntimeError>`, `reactive_compact_after_context_exceeded(runtime, original_error: &RuntimeError, trace, events, abort, context: &mut ReactiveCompactLoopContext) -> Result<CompactAttemptOutcome, RuntimeError>`: signatures EXACTLY as the trait in internal_turn_methods.rs. WAIT ON `compact_active::on_runtime::compact_active_conversation` (lane t5's own: compact-active.ts over the runtime is not written; lane t2's host-trait core exists).
- title_generation_sidecar.rs `retain_title_model_context` WAITS ON `OffPeakRuntimeExecution.authority` (absent in off_peak/runtime.rs); `generate_title_candidate(runtime, input, GenerateTitleCandidateOptions) -> Result<Option<GeneratedTitleCandidate>, RuntimeError>` WAITS ON `usage_observability::record_model_usage_fact` (not written: its callers turn_model_step_usage.rs and sample_model.rs disagree on the input shape, events borrowed vs owned, status enum vs str).
- session_title.rs `maybe_start_session_title_generation(runtime, input, &MessageId, &TraceContext, Option<MaybeStartSessionTitleGenerationOptions>) -> bool`, `maybe_start_deferred_session_title_generation(runtime, input, &MessageId, &TraceContext, Option<String>) -> bool`, `maybe_start_session_title_generation_from_external_input`: WAIT ON the sidecar's two gated functions and goal_summary_title (skeleton).
FOR LANE t11 (callers do not match the trait, which binds per R-T5-15): turn_loop.rs passes an invented `AutoCompactContext` (not declared anywhere) by value: the free function takes `&mut AutoCompactLoopContext`; turn_model_step.rs passes `ReactiveCompactAfterContextExceededOptions` (does not exist): it is `&mut ReactiveCompactLoopContext`; turn.rs calls `execute_manual_compact` with 8 arguments: the tail is `ManualCompactTail { abort_signal, input_id, model }`; turn.rs builds `RecordTurnUsageFactInput { .., ..default() }`: name `error: None` / `user_message_id` instead; `MaybeStartSessionTitleGenerationOptions` has a third field (use `..Default::default()`).
- goal_summary_title.rs COMPILES: `persist_generated_goal_summary_title(runtime, PersistGeneratedGoalSummaryTitleInput { target_id, title, trace_context }) -> Result<(), RuntimeError>`, `persist_fallback_goal_summary_title(runtime, PersistFallbackGoalSummaryTitleInput { objective, reason, target_id, trace_context }) -> Result<(), RuntimeError>`, `should_attempt_goal_summary_title_generation`, `fallback_goal_summary_title(&str) -> Option<String>` (1 test, probe rows goalFallback), `log_goal_summary_fallback_failure`. GATED: `maybe_start_goal_summary_title_generation(runtime, input, target_id, Option<GoalSummaryTitleOptions>) -> bool` WAITS ON sidecar `generate_title_candidate`.
- session_title.rs: `should_attempt_session_title_generation`, `should_defer_session_title_for_runtime_headers` made pub (callers gated; dead-code otherwise).
- COORDINATOR ADDENDUM (microcompact): `helpers::compact::on_runtime::maybe_local_microcompact_runtime_entries(MaybeLocalMicrocompactRuntimeEntriesInput<'_> { config: Option<&LocalMicrocompactPolicyConfig>, entries: &[RuntimeMessageEntry], last_assistant_completed_at_ms: Option<i64>, now_ms: Option<i64>, use_mid_conversation_system: Option<bool> }) -> Result<RuntimeMicrocompactResult, RuntimeError>` WRITTEN, GATED: WAITS ON `crate::compact::microcompact::maybe_local_microcompact_messages` (still a 1-line skeleton at stop; the input/decision/payload type names are guesses to be matched to lane t8's). Header corrected; screen code untouched; polybius 0 errors. No probe test yet (needs t8's callee). Note lane t11's microcompact.rs imports it from `helpers::local_microcompact` (wrong path) with positional args.
Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 286 passed, 0 failed, 404 filtered out. zc-core, polybius 0 errors; clippy-mine 0.
NOT DONE: rewind, stable_fork_boundary, plugin_reference (item 1), compact_active on_runtime (blocks compact.rs's three), record_model_usage_fact, items 2 to 6.

## ELEVENTH RUN (BRIEF-8 + addendum 06:55, 2026-12-08): the context builder knot

R-T5-12, the four pieces, ALL COMPILE (zc-core and polybius 0 errors in lane t5's files,
clippy-mine 0; context:: and subagent::context_builder tests pass unchanged):
- `context::types::ContextBuilderConfig.{agent_profiles: Option<Vec<AgentProfile>>, compact: Option<AutoCompactPolicyConfig>}`; `ContextBuilderConfig::new` unchanged, both `None`.
- `context::builder::ContextBuilder::set_tool_registry(&mut self, Arc<dyn ToolRegistry>) -> &mut Self` (no-op, as the original).
- `runtime::types::RuntimeContextBuilder { Main(Box<ContextBuilder>), Subagent(Box<SubagentContextBuilder>) }` with `build() -> Result<ContextBuildResult, ContextBuildError>`, `set_env_info`, `set_tool_registry`, `From<ContextBuilder>`, `From<SubagentContextBuilder>`. An enum, not a trait: the runtime calls three methods of the interface, the screen's two types keep their shape. `AgentRuntimeInternal.context_builder`, `AgentRuntimeDeps.context_builder` are `Option<RuntimeContextBuilder>`; trait `get_context_builder -> RuntimeContextBuilder`, `create_context_builder_from_snapshot -> Result<RuntimeContextBuilder, RuntimeError>`, `initialize_message_history_from_context(&RuntimeContextBuilder, ..)`.
- `impl From<WorkflowActorConfig> for WorkflowActorContext` (runtime/types.rs).
NEW free functions that COMPILE (un-gated this run):
- `methods::context::ensure_context_initialized(runtime: &AgentRuntime, trace_context: &TraceContext, model: Option<&Arc<dyn Model>>) -> Result<(), RuntimeError>`
- `methods::context::get_skill_catalog(runtime, trace_context: &TraceContext) -> Result<SkillLoadOutcome, RuntimeError>`
- `methods::context::create_context_builder_from_snapshot(runtime, snapshot: &ContextSourceSnapshot, memory_root: Option<&str>, options: Option<ContextBuilderFromSnapshotOptions>) -> Result<RuntimeContextBuilder, RuntimeError>`
- `methods::context::initialize_message_history_from_context(runtime, context_builder: &RuntimeContextBuilder, trace_context) -> Result<(), RuntimeError>` (parameter type changed)
- `methods::context_refresh::rebuild_context_prefix(runtime, options: RebuildContextPrefixOptions) -> Result<Vec<RuntimeMessageEntry>, RuntimeError>` (whole file compiles)
- `methods::background_notifications::persist_background_task_notification_batch(runtime, commands: &[TaskNotificationRuntimeCommand], mid_turn: bool) -> Result<PersistedBackgroundTaskNotificationBatch, RuntimeError>` (fixed on un-gating: a `runtime.lock()` inside the callee's argument list would have been held through the call)
- `methods::background_notifications::persist_background_task_notification_command(runtime, command: TaskNotificationRuntimeCommand) -> Result<String, RuntimeError>`
- `methods::resume::read_session_todos_for_context(runtime, trace_context: &TraceContext) -> Result<Vec<TodoItem>, RuntimeError>` (FOR LANE t11: turn_loop.rs imports it from `methods::todos`, which is wrong; the original has it in resume.ts)
- `helpers::agent_listing::append_runtime_agent_listing(runtime, state: &mut TurnRequestState, tools: &[ModelToolContract], trace_context: &TraceContext) -> Result<(), RuntimeError>`
- `helpers::agent_listing::on_runtime::collect_runtime_agent_listing(runtime, entries: &[RuntimeMessageEntry], tools: &[ModelToolContract]) -> Option<RuntimeAttachmentEntry>` (the top-level `collect_runtime_agent_listing` is the screen's core, unchanged)
`turn.rs` calls nothing of `helpers/rewind.rs`: it imports `methods::rewind::execute_rewind_command` (methods/rewind.rs, skeleton, item 3).
STILL GATED: `background_notifications::enqueue_background_task_notification`, `dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder` (WAIT ON lane t11's `runtime_command_queue::enqueue_runtime_command`).
TESTS (item 2, partial). Probe `lanes/t5/runtime_tests_probe.ts` extended to 90 rows (rows
`context.ensure.*`, `context.get_skill_catalog*`, `context.create_builder.*`, `refresh.*`,
`resume.read_session_todos.no_store`, `listing.*`, `store.*`; run 2026-12-08).
- COMPILES AND PASSES: `agent_runtime.rs::test_session_store::RecordingSessionStore` (ungated
  `#[cfg(test)]`), the port of the original's `tests/subagent-test-store.ts`
  (`createRecordingSubagentSessionStore`): `new_port() -> (Arc<RecordingSessionStore>,
  Arc<dyn SessionStorePort>)`; sessions, entries, messages, parts, permissions, todos as the
  original; every other method answers `PortError` "store.<name> is not a function". 1 test
  (`the_fake_answers_as_the_original_store`, rows `store.*`).
- GATED on `AgentRuntime::new` (written, not compiled): context.rs +3 (4 in all),
  context_refresh.rs 2, resume.rs 1, helpers/agent_listing.rs 1. Total gated now 26 (+7).
NOT DONE THIS RUN: item 2's tests over the store fake (persist_*, append_event, target
accounting) and runtime_command_generation.rs (needs a probe row with a branch generation);
item 3 (rest of config, usage facts, methods/index.rs, the skeletons session_title,
goal_summary_title, compact, plugin_reference first).
Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 280 passed, 0 failed, 403 filtered out.

## TENTH RUN (BRIEF-7 + addendum 06:20, 2026-12-08): un-gating first

NEW free functions that COMPILE (zc-core: no error in lane t5's files; clippy-mine 0):
- `methods::config::on_runtime::get_tools(runtime: &AgentRuntime, model: Option<&Arc<dyn Model>>) -> Result<Vec<ModelToolContract>, RuntimeError>` (imports trait `ResolvedToolSearchModeName`)
- `methods::message_persistence::persist_user_prompt(runtime, message_id: &MessageId, input: &str, attachments: Option<&[ResolvedTurnAttachment]>, trace_context: &TraceContext, options: Option<PersistUserPromptOptions>) -> Result<(), RuntimeError>`
- `methods::message_persistence::persist_synthetic_user_notice(runtime, message_id: &MessageId, text: &str, trace_context: &TraceContext) -> Result<(), RuntimeError>`
- `methods::message_persistence::persist_synthetic_user_notice_for_session(runtime, options: PersistSyntheticUserNoticeForSessionOptions) -> Result<..., RuntimeError>` (whole file compiles; `tool_flags` now propagates what `getTools` throws)
- `methods::context::load_project_memory_root(runtime, trace_context: &TraceContext) -> Result<Option<String>, RuntimeError>`
STILL GATED, exact remaining wait:
- `context::{create_context_builder_from_snapshot, ensure_context_initialized, get_skill_catalog}` WAIT ON lane t3's R-T5-12 (checked today: no `From<SubagentContextBuilder> for ContextBuilder`, no `ContextBuilder::set_tool_registry`, no `ContextBuilderConfig.{agent_profiles, compact}`, no `From<WorkflowActorConfig> for WorkflowActorContext`). The `userInstructions.workingDirectory ?? cwd` fallback was dropped: the field is a required string in TS and Rust.
- `background_notifications::persist_background_task_notification_batch` / `_command` WAIT ON `context::ensure_context_initialized` only.
- `dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder` WAITS ON `background_notifications::enqueue_background_task_notification` -> lane t11's `runtime_command_queue::enqueue_runtime_command` (gated on its drain); lane t8's input type matches the call as written.

TESTS WAITING ON `AgentRuntime::new` (item 1), each a `#[cfg(any())] #[cfg(test)] mod runtime_tests`
beside the code, expected values from `lanes/t5/runtime_tests_probe.ts` (run 2026-12-08, 58 rows;
`HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/runtime_tests_probe.ts`; the probe builds the
original's runtime with its own `createTestAgentRuntime` over the unbounded in-memory event store):
fixture `agent_runtime.rs::test_support::{test_runtime(config), test_runtime_with(config, deps),
test_deps(), test_model_factory(), TestRuntimeModel, test_session_id(), test_trace()}` (gated).
Per file: config.rs `on_runtime::runtime_tests` 6; events.rs 2; residency.rs 2; target.rs 1;
message_persistence.rs 1; context.rs 1; mcp.rs 1; workspace_checkpoint_persistence.rs 1;
timeline_persistence.rs 1; background_notifications.rs 1; background.rs 1; session_mode_port.rs 1
(covers execution_state.rs `read_runtime_execution_state` too). Total 19 tests (+ fixture).
Not covered this run: runtime_command_generation.rs (its two functions need a RuntimeCommand /
SessionEvent with a branch generation: no probe row yet), the port-dependent functions
(persist_*, append_event, ensure_session_persisted, record_target_changed, accounting functions:
they need a session store fake; next run).
Facts the probe showed: the constructor already runs `startMcpStartup` (a runtime without an MCP
port is `mcpInitialized`/`mcpToolsRegistered` before any call); `mode: "plan"` resolves to
`getMode() == "build"` with `planEnabled` true; the projection of an empty store has id `"unknown"`.
Last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::`: 267 passed, 0 failed, 399 filtered out.
NOT DONE THIS RUN: items 3 (rest of config, record_model_usage_fact, record_turn_usage_fact), 4
(methods/index.rs), 5 (skeletons).

## NINTH RUN (BRIEF-6, 2026-12-08): for lanes t6, t7, t10, t11

Lane t10's requests, each COMPILES (whole zc-core 0 errors 0 warnings):
- R-T10-1 DONE: `impl Drop for AgentRuntime` un-gated; calls `turn_model::turn_model_state_delete(self)`.
- R-T10-2 DONE: `types::ModelExecutionContext.selection_scope: Option<ModelExecutionSelectionScope>`.
- R-T10-3 DONE: trait `create_model_status_sink(.., events: &Arc<Mutex<Vec<SessionEvent>>>, ..)`.
- R-T10-5 DONE: `types::RunModelTextRequestOptions.events: Arc<Mutex<Vec<SessionEvent>>>`.
`methods/context_usage.rs`, `context_usage_log_compact.rs` left this lane (lane t10's, 102 files).
- R-T10-7 STEP 1 DONE: `ThrownError` derives `Default`. STEP 2 (the field `pub context: Option<Map<String, Value>>`) is NOT added yet: four compiled exhaustive literals in lane t6's `crates/zc-core/src/runtime/helpers/turn_errors.rs` (lines 68, 189, 202, 538) would break the crate. Lane t6: end each literal with `..ThrownError::default()` (or add `context: None` the moment step 2 lands); lane t10's `methods/streaming_recovery.rs` line 179 (wrapped) likewise. Lane t5 adds the field once turn_errors.rs carries `..ThrownError::default()`.
- R-T11-3 DONE: trait `begin_active_turn(..) -> Result<ActiveTurnSteeringState, RuntimeError>`, `reserve_turn_start(..) -> Result<(), RuntimeError>` (internal_methods.rs).
- FOR LANE t11 (`emit_mode_changed`): the runtime getter is `crate::runtime::methods::config::on_runtime::get_mode(runtime: &AgentRuntime) -> CollaborationMode`. `config::get_mode(&RuntimeConfigFields) -> &str` is the screen's core (inherited file, must stay): import the `on_runtime` path. Every `on_runtime` function takes `runtime: &AgentRuntime` first (checked: get_mode, get_plan_enabled, get_session_model_selection, set_session_model_selection, get_project_id, set_working_directory, get_active_turn_info, invalidate_tool_cache, get_tool_registry, get_tool_executor, subscribe_events, get_session_event_store, get_projection, get_session_id, get_tools); no signature changed.

Item 2, NEW free functions that COMPILE:
- `methods::events::ensure_session_persisted(runtime: &AgentRuntime, input: &str, trace_context: &TraceContext) -> Result<(), RuntimeError>` (and private `persist_session`)
- `methods::message_persistence::persist_assistant_message(runtime, message_id: &MessageId, parent_id: &MessageId, created: i64, update: Option<AssistantMessageUpdate>, trace_context: &TraceContext, model: Option<&Arc<dyn Model>>) -> Result<(), RuntimeError>`
- `methods::embedded_search_branch::{resolve_runtime_embedded_search_enabled(runtime) -> bool, refresh_branch_aware_built_in_tools(runtime), filter_embedded_search_runtime_visible_tools(runtime, Vec<ModelToolContract>) -> Vec<ModelToolContract>}`
- `methods::dynamic_workflow_activation::{activate_dynamic_workflow_tools(runtime, ActivateDynamicWorkflowToolsInput) -> bool, restore_dynamic_workflow_activation_on_resume(runtime, &[MessageWithParts]) -> Result<(), RuntimeError>, persisted_messages_show_dynamic_workflow(&[MessageWithParts]) -> bool, write_dynamic_workflow_activation_entry_if_activated(runtime) -> Result<(), RuntimeError>}` (whole file)
- `methods::synthetic_notice_metadata::build_synthetic_user_notice_part_metadata(source, visibility, Option<&Map>) -> Map` (whole file; test pinned)
- `helpers::runtime_reminders::runtime_metadata_for_synthetic_user_message_source(SyntheticUserMessageSource) -> RuntimeMessageMetadata` (pure)
Item 3, context.rs (unwrapped in two groups), COMPILE:
- `methods::context::should_stream_model_text(runtime: &AgentRuntime) -> bool` (for lane t10)
- `methods::context::initialize_message_history_from_context(runtime, context_builder: &ContextBuilder, trace_context: &TraceContext) -> Result<(), RuntimeError>` (CONSTRUCTOR CALLEE 1 of 4)
- `methods::context::{create_config_only_context_snapshot(runtime, &str) -> ContextSourceSnapshot, load_project_memory_index_content(runtime, Option<&str>, ProjectMemoryRetrievalBranch) -> Option<String>, log_memory_skipped(runtime, &TraceContext, &str, Option<&Map>), discover_skills_for_context(runtime, &TraceContext) -> Result<Option<SkillLoadOutcome>, RuntimeError>, extract_tool_calls_from_result(runtime, &Value) -> Vec<ModelToolCall>}`
GATED in context.rs: `ensure_context_initialized`, `get_skill_catalog`, `create_context_builder_from_snapshot` (R-T5-12 lane t3, get_tools/R-T5-19), `load_project_memory_root` (lane t8's `ensure_memory_directory_exists`).
Item 3, residency.rs (whole file) COMPILES: `methods::residency::{track_residency_blocking_work<T>(runtime, work: impl FnOnce() -> Result<T, RuntimeError>) -> Result<T, RuntimeError>, track_residency_blocking_work_detached<T>(runtime, name: &str, work) -> SharedPromise<T>, has_residency_blocking_work(runtime) -> bool}`.
context_refresh.rs: `RebuildContextPrefixOptions` compiles; `rebuild_context_prefix` gated (WAITS ON context::create_context_builder_from_snapshot).
dynamic_workflow_blocked_reminder.rs COMPILES: `note_workflow_reminder_command_started(runtime: &AgentRuntime, command: &RuntimeCommand)` (DRAIN CALLEE 1 of 4, for lane t11), `note_workflow_reminder_run_event(runtime, &DynamicWorkflowRunProgressPayload)`. GATED: `create_workflow_blocked_reminder` (CONSTRUCTOR CALLEE 2) WAITS ON lane t8's `runtime_task::workflow_notification_copy::format_workflow_blocked_notification` (R-T5-20) and `background_notifications::enqueue_background_task_notification` (waits on lane t11's `enqueue_runtime_command`).
mcp.rs: `methods::mcp::start_mcp_startup(runtime, trace_context: &TraceContext) -> Option<SharedPromise<McpConnectionSnapshot>>` COMPILES (CONSTRUCTOR CALLEE 3). Gated: registration_options, initialize_mcp, build_plugin_id_by_server_name, mcp_tools_signature, refresh_mcp_tools_if_changed (lane t2 R-T5-13). The runtime's zc-shared `McpServerConfig` crosses to the port's contracts mirror as JSON; a failed conversion takes the "MCP startup failed" path.
CONSTRUCTOR CALLEE 4 `subagent::on_runtime::create_default_subagent_port`: NOT WRITTEN (470 TS lines incl. runExploreAgent, which builds a child runtime); WAITS ON lane t3's `crate::subagent::runner::create_explore_subagent_port` (not ported) and `AgentRuntime::new`.
DRAIN CALLEES (R-T11-2): 1 `note_workflow_reminder_command_started` COMPILES; 2 `background_notifications::persist_background_task_notification_batch` / `_command` GATED (WAIT ON context::ensure_context_initialized, persist_synthetic_user_notice_for_session; the gated body's options type corrected); 3 `subagent_messages::on_runtime::persist_subagent_message_command(runtime, &SubagentMessageRuntimeCommand, mid_turn: bool) -> Result<MessageId, RuntimeError>` WRITTEN, GATED (same two callees), with `enqueue_subagent_message` (WAITS ON enqueue_runtime_command); 4 `target::execute_target_continuation_command(runtime, TargetContinuationRuntimeCommandOptions) -> Result<Option<TurnResult>, RuntimeError>` WRITTEN, GATED in `target::waiting` (WAITS ON lane t5's target_completion_verification.rs, not written, and lane t11's turn::execute_turn_command).
target.rs COMPILES: `record_target_changed(runtime, RecordTargetChangedInput) -> Result<(), RuntimeError>`, `target_continuation_candidate(runtime, &TraceContext) -> Result<Option<SessionGoal>, RuntimeError>`, `has_running_background_task_for_goal_continuation(runtime) -> bool`, `account_target_turn_completion(runtime, AccountTargetTurnCompletionInput)`, `start_target_turn_accounting(runtime, StartTargetTurnAccountingInput) -> Option<SessionGoal>`, `heartbeat_target_turn_accounting(runtime, HeartbeatTargetTurnAccountingInput)`, `finish_target_turn_accounting(runtime, FinishTargetTurnAccountingInput) -> Option<SessionGoal>`, `pause_active_target_for_cancellation(runtime, &TraceContext) -> Result<(), RuntimeError>`, `activate_paused_target_after_resume(runtime, &TraceContext) -> Result<Option<SessionGoal>, RuntimeError>`.
TRAIT/FREE-FUNCTION MISMATCHES for methods/index.rs: `get_tools` free fn returns `Result<Vec<..>, RuntimeError>` (trait: Vec); `create_context_builder_from_snapshot` returns `Result<ContextBuilder, RuntimeError>` (trait: ContextBuilder).
NOT DONE THIS RUN: item 4 (tests waiting on the constructor), item 5 (rest of config.rs), item 6 (methods/index.rs), create_default_subagent_port.
STILL GATED: `message_persistence::{persist_user_prompt, persist_synthetic_user_notice, persist_synthetic_user_notice_for_session}` WAIT ON `config::on_runtime::get_tools` (written, gated), which WAITS ON lane t8's `crate::tool::search::exposure::resolve_tool_search_mode` (skeleton, request R-T5-19).

## Runtime cycle (lanes/RUNTIME-CYCLE-2026-12-07.md): STEP 2 DONE (2026-12-07, fifth run)

`&AgentRuntime` IS A REAL TYPE. Exported and compiling (zero diagnostics, clippy clean, whole
zc-core build 0 errors 0 warnings at the check):
- `crate::runtime::agent_runtime::{AgentRuntime, AgentRuntimeGuard}`; `AgentRuntime::lock(&self)
  -> AgentRuntimeGuard<'_>` (Deref/DerefMut to `AgentRuntimeInternal`; panics on re-entry from
  the holding thread), `weak(&self) -> Weak<AgentRuntime>`, `control_off_peak_execution`,
  `begin_shutdown`. Gated in place: `new` (step 4), `close_browser_session`, `impl Drop`.
- `crate::runtime::internal::AgentRuntimeInternal`: every field of internal.ts except
  `memory_extraction_scheduler`, gated in place (WAITS ON `ProjectMemoryExtractionScheduler`,
  lane t6's R-T6-2).
- `crate::runtime::methods::background_stop_types::*` (`RuntimeBackgroundStopOptions`,
  `RuntimeBackgroundStopResult`, ...), re-exported by `methods::background`; the trait method
  `AgentRuntimeTurnMethods::stop_background_task` is unwrapped.
- SIXTH RUN (ruling on R-T5-15 applied). Free functions over `&AgentRuntime` that COMPILE
  (call them as `crate::runtime::methods::<file>::<fn>(runtime, ..)`):
  - `methods::events::create_event(runtime: &AgentRuntime, type_: SessionEventType, payload: Value, trace_context: &TraceContext) -> SessionEvent`
  - `methods::events::notify_event_sinks(runtime: &AgentRuntime, event: &SessionEvent, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - `methods::events::is_session_persisted(runtime: &AgentRuntime) -> bool`
  - `methods::message_persistence::persist_message(runtime: &AgentRuntime, input: &MessageInfo, trace_context: &TraceContext, copy_from: Option<&CopyFrom>) -> Result<(), RuntimeError>`
  - `methods::message_persistence::persist_part(runtime: &AgentRuntime, input: &MessagePart, trace_context: &TraceContext, copy_from: Option<&CopyFrom>) -> Result<(), RuntimeError>`
  - `methods::message_persistence::rebuild_projection(runtime: &AgentRuntime) -> Result<SessionProjection, RuntimeError>`
  - `methods::timeline_persistence::record_pending_model_change(runtime: &AgentRuntime, input: PendingModelChangeInput)`
  STILL GATED (callee first, read before you unwrap a caller): `events::append_event` WAITS ON
  `usage_observability::record_tool_usage_from_event` (lane t5 part 5, skeleton) and lane t2's
  `workspace_checkpoint_persistence::persist_workspace_checkpoint_entry` (R-T5-11, not
  ported); `events::ensure_session_persisted` WAITS ON `turn_model::persist_runtime_model_selection`
  and config.rs getters (R-T5-16); `message_persistence::persist_user_prompt`,
  `persist_assistant_message`, `persist_synthetic_user_notice*` WAIT ON R-T5-16 (and
  append_event, R-T5-10).
- SEVENTH RUN (BRIEF-4 items 1 and 2). NEW free functions over `&AgentRuntime` that COMPILE:
  - `methods::events::append_event(runtime: &AgentRuntime, event: SessionEvent, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - `methods::events::session_event_state_delete(runtime: &AgentRuntime)`
  - `methods::usage_observability::record_tool_usage_from_event(runtime: &AgentRuntime, event: &SessionEvent, trace_context: &TraceContext)` (never fails; usage store unreachable until R-T5-17)
  - `methods::workspace_checkpoint_persistence::persist_workspace_checkpoint_entry(runtime: &AgentRuntime, event: &SessionEvent, trace_context: &TraceContext)`
  - `methods::workspace_checkpoint_persistence::persist_workspace_file_rewind_entry(runtime: &AgentRuntime, event: &SessionEvent, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - `methods::workspace_checkpoint_persistence::restore_workspace_checkpoint_entries(runtime: &AgentRuntime, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - `methods::workspace_checkpoint_persistence::restore_workspace_file_rewind_entries(runtime: &AgentRuntime, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - `methods::timeline_persistence::persist_assistant_timeline_part_for_session(runtime: &AgentRuntime, options: PersistAssistantTimelinePartOptions) -> Result<PersistedTimelinePart, RuntimeError>`
  - `methods::timeline_persistence::persist_pending_model_change_timeline(runtime: &AgentRuntime, trace_context: &TraceContext) -> Result<(), RuntimeError>`
  - CONFIG GETTERS LIVE IN `methods::config::on_runtime::` (the screen's cores in config.rs hold the same names with other signatures):
    `get_mode(runtime) -> CollaborationMode`, `get_plan_enabled(runtime) -> bool`,
    `get_session_model_selection(runtime) -> Option<ModelSelection>`,
    `set_session_model_selection(runtime, selection: Option<ModelSelection>)`,
    `get_project_id(runtime) -> ProjectId`, `set_working_directory(runtime, cwd: &str)`,
    `get_active_turn_info(runtime) -> Option<ActiveTurnInfo>` (types.rs), `invalidate_tool_cache(runtime)`,
    `get_tool_registry(runtime) -> Arc<dyn ToolRegistry>`, `get_tool_executor(runtime) -> Arc<dyn ToolExecutor>`,
    `subscribe_events(runtime, sink: Arc<dyn SessionEventSink>) -> Unsubscribe`,
    `get_session_event_store(runtime) -> Arc<dyn SessionEventStorePort>`,
    `get_projection(runtime) -> Result<SessionProjection, RuntimeError>`, `get_session_id(runtime) -> SessionId`
  - `types::ThrownError` has `pub turn_fault: bool` (R-T6-3 point 1). `internal::AgentRuntimeInternal::memory_extraction_scheduler` un-gated; `begin_shutdown` stops it.
  STILL GATED: `events::ensure_session_persisted` / `persist_session` (WAITS ON `turn_model::persist_runtime_model_selection`, skeleton); `message_persistence::persist_user_prompt` etc. (WAIT ON ensure_session_persisted); config `get_tools`, `update_config`, `get_context_builder`, `notify_external_child_session_event`, `create_child_client_ports`, `get_pending_permission_requests`, `set_execution_state`, `get_session_shell_selection` over the runtime: not written yet.
- EIGHTH RUN (BRIEF-5 item 1, item 2, R-T5-17). The seven functions of `initialize_runtime_tooling`:
  - COMPILES `crate::runtime::deps::get_current_trace_context() -> Option<TraceContext>` (always `None`: the contracts' tracer has no AsyncLocalStorage, decision C1; readers fall back to the root trace)
  - COMPILES `methods::runtime_command_generation::is_stale_branch_runtime_task_event(runtime: &AgentRuntime, event: &SessionEvent) -> bool`
  - COMPILES `methods::runtime_command_generation::is_stale_branch_runtime_command(runtime: &AgentRuntime, command: &RuntimeCommand) -> bool`
  - COMPILES `methods::background::stop_background_task(runtime: &AgentRuntime, task_id: &str, options: RuntimeBackgroundStopOptions) -> Result<RuntimeBackgroundStopResult, RuntimeError>` (and `cancel_background_task`, `cancel_running_runtime_background_tasks`: the whole file compiles)
  - COMPILES `runtime::session_mode_port::create_runtime_session_mode_port(runtime: &Arc<AgentRuntime>) -> Arc<dyn SessionModePort>`
  - GATED `methods::embedded_search_branch::resolve_runtime_embedded_search_enabled(runtime: &AgentRuntime) -> bool`, WAITS ON `crate::embedded_search::capability::resolve_embedded_search_branch_capability` (lane t3 skeleton, request R-T5-18)
  - GATED `methods::background_notifications::enqueue_background_task_notification(runtime: &AgentRuntime, notification: BackgroundTaskNotificationInput)` (the struct compiles), WAITS ON `methods::runtime_command_queue::enqueue_runtime_command` (skeleton; its drain is the turn loop) and `methods::residency::track_residency_blocking_work` (wrapped)
  - NOT WRITTEN `methods::steering::steer_turn`: WAITS ON `turn_model.rs` and `runtime_model::create_runtime_model` (header of steering.rs)
  Also compiling now: `execution_state::apply_runtime_execution_state(runtime, input, cause) -> Result<ExecutionState, RuntimeError>`, `methods::resume::read_session_target_for_context(runtime, trace) -> Result<Option<SessionGoal>, RuntimeError>`, `methods::background_notifications::{seal_background_task_notifications(runtime, SealBackgroundTaskNotificationsInput), should_suppress_task_notification_runtime_command(runtime, &TaskNotificationRuntimeCommand) -> bool, resolve_background_task_notification_origin_meta(&[TaskNotificationRuntimeCommand]) -> Option<BackgroundResultOriginMeta>}`. `usage_store_for` asks `SessionStorePort::as_usage_store` (R-T5-17 applied).
- Lanes t6 / t7: step 3 is open for you (functions over `&AgentRuntime`). Step 4 (lane t5) waits
  on `initialize_runtime_tooling` (t6) and `create_tool_executor` (t7).

Source: `apps/zcode-cli/packages/core/src/runtime/` (163 TS files, 35,794 lines; since
2026-12-02 lane t5 owns 115 of them and lane t6 the 48 helpers, section 2a;
`guard-manifest/lanes/t5.files`). Rust: `crates/zc-core/src/runtime/`.
Read this file top to bottom before the first edit; it is the only record of this lane.

## 0. State of the files (one line per file; updated after every file)

Legend: `done` = zero diagnostics of mine (check + clippy), fmt, its tests pass;
`written, not compiled` = bulk-written, not yet checked; `unverified: <why>`; `blocked: <why>`.

| file | state |
|---|---|
| agent/turn_state.rs | done (2 tests) |
| tool/scheduler.rs | done (4 tests; the 4 groups of tests/scheduler.test.ts plus edge cases) |
| agent/message_history_usage.rs | done (1 test) |
| agent/tool_part_order.rs | done (1 test) |
| agent/turn_machine.rs | done (3 tests; tests/turn-machine.test.ts plus every step pinned) |
| hooks/types.rs | done, whole file (types only, no test in the original); `ConfiguredHookRunnerOptions` unwrapped in the third run |
| model_selection.rs | done (1 test) |
| types.rs | done, all 74 items (4 tests; `ResumeSessionResult` unwrapped in the fourth run; plus `From<PortError>` and `SharedPromise`, section 7 fourth run) |
| command_queue.rs | done (10 tests), whole file (`attachments` added 2026-12-02, second run) |
| deps.rs | done for every re-export whose source exists (2 tests; third run added the agent, hooks, scheduler, broker, registry, executor, context and subagent re-exports); the rest waits, listed in its header |
| internal_hook_methods.rs | done (trait only, no test in the original) |
| execution_state.rs | done except gated items (fifth run; 1 test, probe rows "exec entry"): `apply_runtime_execution_state` in place, WAITS ON the method traits' impl for `AgentRuntime` (methods/index.rs, part 10) |
| permission_grant_recovery.rs | done (fifth run; no test: every function takes a runtime, and none can be constructed before step 4) |
| runtime.rs | done except gated items (fifth run): the part 9/10 re-exports in place, WAITS ON methods/workspace_generate_text.rs, dynamic_workflow_run_start.rs, dynamic_workflow_run_settings.rs (skeletons) |
| session_mode_port.rs | written, wrapped: WAITS ON `apply_runtime_execution_state` (gated); the `impl SessionModePort` cannot be split. `config.mode` corrected to `Option<CollaborationMode>` in the wrapped text |
| internal_methods.rs | done (trait `AgentRuntimeCoreMethods`: all 112 methods of the interface, name sets compared mechanically; 43 named types (inline types, aliases); compiles, clippy clean; no test in the original); `resume_from_store` unwrapped in the fourth run: the whole trait compiles |
| internal_turn_methods.rs | done (trait `AgentRuntimeTurnMethods`: all 62 methods, name sets compared mechanically; 37 named types; compiles, clippy clean); the four compaction methods unwrapped in the fourth run; still in place inside `#[cfg(any())]`: `stop_background_task`, WAITS ON methods/background.rs. `executeManualCompact`'s three optional trailing parameters are `ManualCompactTail` (clippy too_many_arguments) |
| internal.rs | done except gated items (fifth run; state struct, no test): the field `memory_extraction_scheduler` in place, WAITS ON `ProjectMemoryExtractionScheduler` (lane t6, R-T6-2) |
| agent_runtime.rs | done except gated items (fifth run, cycle step 2; no test yet): struct, guard, `lock()`, `weak`, `control_off_peak_execution`, `begin_shutdown` compile; in place: `new` (WAITS ON `initialize_runtime_tooling` t6, `create_tool_executor` t7 and the rest in its header), `close_browser_session` (WAITS ON `dispose_node_repl_session`), `impl Drop` (WAITS ON permission_grant_recovery.rs and events.rs unwrap) |
| agent/file_part_hydration.rs | done (2 tests; probe `lanes/t5/file_part_probe.ts`) |
| agent/message_history.rs | done (5 tests ported from tests/message-history.test.ts; the 3 cases that need `buildProviderRequestMessages` / `buildContextHistoryEntries` go with those files) |
| agent/loaded_skills.rs | done (4 tests: all of tests/loaded-skills.test.ts) |
| agent/runtime_input_presentation.rs | done (1 test, probe `lanes/t5/run3_probe.ts`; the cases of tests/runtime-input-presentation.test.ts need helpers of lane t6 and the hydrator) |
| agent/compact_session.rs | done (3 tests, probe `lanes/t5/run3_probe.ts`) |
| tool/executor/types.rs | done (types only; exercised by the events test) |
| tool/executor/errors.rs | done (3 tests ported from tests/tool-executor-error.test.ts; its 4 other cases need `stringifyToolResultOutput` / `createTurnFailureError`, lane t6) |
| tool/executor/events.rs | done (1 test: all 7 functions, 12 events and the skipped warning, probe `lanes/t5/run3_probe.ts`) |
| agent/tool_search_hydration.rs | done (fourth run; 1 test, probe part2: 7 rows incl. the announcement's refine; returns `RuntimeToolSearchAnnouncement`, the contracts have no announcement type) |
| agent/session_history_hydrator.rs | unwrapped in the fourth run: compiles, clippy clean; 2 fixes (the message-id closure became a fn item for its lifetimes; `part_id` is `MessagePart::ids().0`); NO test yet: tests/session-history-hydrator.test.ts (2388 lines, 30+ cases) and tool-search-hydration.test.ts (192) are the original's tests, to port next (they need a fake session store and contracts fixtures) |
| agent/index.rs | done (fourth run; barrel, no test); deps.rs re-exports `active_session_messages`, `hydrate_message_history_from_session`, `SessionHistoryHydrationResult` now |
| methods/dynamic_workflow_activation.rs | done for the items that compile now (1 test, probe `lanes/t5/part2_probe.ts`): `DynamicWorkflowActivationSource`, `DynamicWorkflowActivationEntryData`, `resolve_initial_dynamic_workflow_tools_activated`, `build_dynamic_workflow_activation_entry`; in place inside `#[cfg(any())]`: the command pattern and the five runtime functions, WAITS ON `AgentRuntime`, `is_dynamic_workflow_tool_name` (tool/handlers/index.rs, lane t3, skeleton), `refresh_branch_aware_built_in_tools` (methods/embedded_search_branch.rs, part 4). Probe rows for the pattern exist (" /workflow" and "  /workflow  " are true: the text is trimmed first) |
| methods/projection_anchor.rs | done (1 test, probe part2) |
| methods/input_intent_persistence.rs | done (1 test, probe part2; `ensure_group_task_permission_scope` compiled, untested: needs a store fake) |
| methods/synthetic_notice_metadata.rs | done for 2 of 3 functions (1 test, probe part2: 28 semantics rows, message metadata); `build_synthetic_user_notice_part_metadata` in place inside `#[cfg(any())]`, WAITS ON `runtime_metadata_for_synthetic_user_message_source` (helpers/runtime_reminders.rs, lane t3, R-T5-10); its expected rows are in the probe (`notice part ...`) |
| methods/context_history_entries.rs | done (1 test, probe part2) |
| methods/events.rs | sixth run: unwrapped, compiles except gated items (0 diagnostics, clippy clean); compiles: `create_event`, `notify_event_sinks`, `is_session_persisted`; test waits on the constructor (every function takes a runtime); gated in place with WAITS ON lines: `append_event` + aggregate log, `persist_durable_session_event` + helpers, `ensure_session_persisted` / `persist_session`, the two maps and `session_event_state_delete` |
| methods/message_persistence.rs | sixth run: unwrapped, compiles except gated items (0 diagnostics, clippy clean); compiles: `persist_message`, `persist_part`, `rebuild_projection`; test waits on the constructor; gated: `persist_user_prompt`, `persist_synthetic_user_notice(_for_session)`, `persist_assistant_message` (R-T5-16, append_event, R-T5-10) |
| methods/timeline_persistence.rs | sixth run: unwrapped, compiles except gated items (0 diagnostics, clippy clean); compiles: `record_pending_model_change` (+ `now_ms`, `is_same_model_selection`); test waits on the constructor; gated: `persist_assistant_timeline_part_for_session` (R-T5-16), `persist_pending_model_change_timeline` and its two helpers |
| methods/context.rs, context_refresh.rs (older note for events and message_persistence kept below) | written, wrapped (fourth run); WAITS ON lines in each header (AgentRuntime; events: execution_state, usage_observability, session_shell_environment, turn_model, t2's `persist_workspace_checkpoint_entry` R-T5-11; message_persistence: the part metadata above; context: lane t3 items R-T5-12, t6 project_memory / gen_ui_output, embedded_search_branch) |
| methods/residency.rs, dynamic_workflow_blocked_reminder.rs | written, wrapped (fourth run); WAITS ON AgentRuntime; residency also off_peak/runtime.rs `get_off_peak_execution` and t6's memory helpers; blocked reminder also lane t3's `format_workflow_blocked_notification` (runtime_task/workflow_notification_copy.rs, skeleton); adapted to lane t8's delivered clock API at the end of the run (R-T5-14 is obsolete) |
| methods/mcp.rs | done for `MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS`, `compute_official_cua_server_names` (1 test, probe part2: the no-authority case only; the captured authority is process-global state that zc-core tests cannot set); in place inside `#[cfg(any())]`: `start_mcp_startup`, `initialize_mcp`, `refresh_mcp_tools_if_changed` and helpers, WAITS ON AgentRuntime, residency.rs, lane t2's `register_mcp_tools` with the CUA / plugin options (R-T5-13) |
| methods/bash_shell_snapshot.rs | done (2 tests, probe part2: 8 parse rows, 6 usable rows, fallback / stale) |
| methods/shell_environment.rs | done (1 test, probe part2) |
| methods/model_request_session_type.rs | done (1 test, probe part2: every task type) |
| methods/runtime_model.rs | done for `with_model_invocation_context` and its wrapper (compiled, clippy clean, NO test: zc-core has no `Model` fake yet; the first part-3 test needs one); `create_runtime_model`, `with_runtime_invocation_layer` in place inside `#[cfg(any())]`, WAITS ON AgentRuntime, off_peak/model_binding.rs. Lane t7's model_status_sink.rs can use `with_model_invocation_context(Arc<dyn Model>, CreateModelInvocationContext) -> Arc<dyn Model>` now |
| methods/turn_loop_state.rs | done (1 test, probe part2: 6 rapid-refill rows, both name lists); internal_turn_methods.rs's four compaction methods and their two types unwrapped with it |
| methods/session_shell_environment.rs | done except gated items (2 tests, probe `lanes/t5/run5_probe.ts`): everything compiles except `initialize_session_shell_environment_if_needed`, `apply_session_shell_environment`, `restore_session_shell_environment_selection_for_resume`, `refresh_pre_conversation_shell_context`, in place, WAITS ON `refresh_branch_aware_built_in_tools` (methods/embedded_search_branch.rs, part 4) and `rebuild_context_prefix` (context_refresh.rs, wrapped). `persist_session_shell_environment_snapshot` returns nothing (the original never rejects); events.rs's call adjusted |
| methods/background.rs | done except gated items (1 test, 6 probe rows): `build_background_task_payload` (a free function: the original never reads `this`), `has_running_background_tasks` and the pure helpers (`pub` until their gated callers compile); six runtime functions in place, WAITS ON the method traits' impl for `AgentRuntime` (`stop_background_task`, `rebuild_projection`, `create_event`, `append_event`: methods/index.rs part 10) |
| methods/background_stop_types.rs | done (types only, no test in the original) |
| methods/background_stop_dynamic_workflow.rs | done (fifth run; no test: needs a constructed runtime) |
| off_peak/lifecycle.rs, model_binding.rs | done (types kept, behaviour not ported: PORTING section 7; no test) |
| off_peak/runtime.rs | done (types kept, every function with its behaviour-less answer, header explains; no test: needs a constructed runtime) |
| off_peak/turn.rs | done except gated items (1 test, probe rows "takeover"): `is_off_peak_user_takeover`; `refresh_off_peak_turn_after_takeover` WAITS ON `create_turn_model` (methods/turn_model.rs, part 3) |
| methods/reasoning_stream.rs | done (1 test, probe rows "reasoning") |
| methods/model_streaming_event_queue.rs | done except gated items (1 test, probe rows "queue"; joins its thread): the queue over a writer closure; `create_model_streaming_event_queue` in place, WAITS ON its unwrap turn |
| methods/model_streaming_event.rs | written, wrapped |
| methods/usage_observability.rs | seventh run: `record_tool_usage_from_event` + helpers done (1 test, probe `lanes/t5/usage_probe.ts`); `record_model_usage_fact`, `record_turn_usage_fact` not written; `usage_store_for` answers absent until R-T5-17 |
| methods/workspace_checkpoint_persistence.rs | seventh run: the four runtime functions added beside the screen's code (screen test still passes); runtime test waits on the constructor |
| methods/config.rs | seventh run: 14 runtime functions in `config::on_runtime` (list at top); rest of config.ts over the runtime not written; screen tests pass |
| methods/events.rs (seventh run) | append_event, aggregate log, durable persist, both maps, session_event_state_delete compile; gated only ensure_session_persisted / persist_session (WAITS ON turn_model) |
| methods/timeline_persistence.rs (seventh run) | done, every function compiles; test waits on the constructor |
| methods/runtime_command_generation.rs (eighth run) | done, whole file compiles (0 diagnostics, clippy clean); test waits on the constructor |
| methods/background.rs (eighth run) | every function compiles (gates removed, free-function calls); runtime test waits on the constructor |
| session_mode_port.rs (eighth run) | unwrapped, compiles; test waits on the constructor |
| execution_state.rs (eighth run) | every item compiles |
| methods/resume.rs (eighth run) | `read_session_target_for_context` compiles; rest of resume.ts not written |
| methods/background_notifications.rs (eighth run) | compiles except gated items (1 test, probe `lanes/t5/notifications_probe.ts`, 8 rows); gated: enqueue (runtime_command_queue, residency), persist batch / command (context.rs, persist_synthetic_user_notice_for_session) |
| methods/embedded_search_branch.rs (eighth run) | written, all three functions gated in place (R-T5-18, lane t7 register_built_in_tools) |
| methods/steering.rs | not written (header lists WAITS ON) |
| methods/usage_observability.rs (eighth run) | R-T5-17 applied; gated test `a_tool_usage_record_reaches_only_a_usage_store` (probe `lanes/t5/usage_store_probe.ts`) WAITS ON AgentRuntime::new |
| agent_runtime.rs (eighth run) | `new` still gated; its trait calls rewritten to free functions; header lists the remaining WAITS ON |
| permission_full_access.rs, other methods/* | skeleton (parts 3 to 10) |

## 1. Shape of the runtime object (agent-runtime.ts, internal.ts, methods/index.ts)

- `AgentRuntime` (agent-runtime.ts) is one class with about 110 private fields and only four
  own members: `controlOffPeakExecution`, the constructor, `closeBrowserSession`,
  `beginShutdown`. Every other method (about 190) is a free function in one of the 106
  `methods/*.ts` files (signature `function foo(this: AgentRuntimeInternal, ...)`) that
  `installAgentRuntimeMethods(AgentRuntime)` (methods/index.ts) assigns onto the prototype,
  `proto.foo = foo`, one line each. The interface merged into the class (agent-runtime.ts
  lines 399-741) is the public method list; `internal.ts` (`AgentRuntimeInternal`) re-declares
  all fields publicly and extends the three method interfaces of `internal-methods.ts`
  (`AgentRuntimeCoreMethods`), `internal-turn-methods.ts` (`AgentRuntimeTurnMethods`),
  `internal-hook-methods.ts` (`AgentRuntimeHookMethods`), which hold signatures only.
- State: session id, turn number, config (`AgentRuntimeConfig`, mutated by updateConfig and
  execution-state changes), the ports from `AgentRuntimeDeps` (event store, session store,
  model factory, execution, file system, image, pdf, skills, MCP, subagents, dynamic
  workflows, model catalog, artifact store, browser control, model request admission,
  provider runtime headers, logger), the services it builds (PermissionService,
  permission broker, ToolScheduler, EventReducer, tool registry and executor, hook runner,
  context builder, MessageHistoryImpl, read-file state, memory recall state, runtime task
  registry, workflow blocked reminder clock), and the turn state: `activeTurn`
  (ActiveTurnSteeringState: kind, steerable, pendingInputs, goal reminder deferral),
  `activeTurnStartReservation`, `activeForegroundExecution` (abort controller of the running
  foreground work), `foregroundPromotionLease`, `pendingInputReservations`,
  `runtimeCommandQueue` + `runtimeCommandDrainActive`, queue flags (`queueAutoDrain`,
  `queueExternalDrainActive`), `branchGeneration` (bumped by rewind; queued notifications of
  an older generation are dropped), `latest*MessageId`, cache-hit aggregate, current turn file
  changes, shutdown and seal flags, session persisted / title / start-hook flags.
- Construction order (constructor, must stay in this order): config copy with the budget
  strategy forced to `preflight-v1` and the execution state resolved; agent definitions
  reader; telemetry facade; permission service (deps or default); broker (deps or deny);
  scheduler; event reducer; stores; root trace; app version; logger child; first event sink;
  clock; remote check; model factory and io dir; headers port; browser port; admission;
  `configureOffPeakRuntime`; session model selection clone; message history; read-file state;
  memory recall state; command queue; working directory; context source, skill, MCP ports;
  runtime task registry (+ active branch generation); workflow blocked reminder; artifact,
  execution, file system, image, pdf ports; subagent port (deps or
  `createDefaultSubagentPort`); dynamic workflow run port; model catalog; tool registry;
  workspace root; `dynamicWorkflowToolsActivated` (before tooling: registration reads it);
  `initializeRuntimeTooling` (hook runner, executor); context builder and
  `initializeMessageHistoryFromContext`; `startMcpStartup`.
- How a turn starts, runs and ends: `admitPrompt` (prompt-admission.ts) decides start / steer
  / queue atomically; a start reserves the turn (`activeTurnStartReservation`) and enqueues a
  `prompt` RuntimeCommand; `executeTurn` (turn.ts) enqueues too; the drain
  (`drainRuntimeCommandQueue`, runtime-command-queue.ts) dequeues by priority (task
  notifications of one priority and off-peak id are one batch) and runs each command:
  `runTurn` (turn.ts) records the input (TurnStarted, user message), runs hooks
  (UserPromptSubmit), builds context, then `runTurnLoop` (turn-loop.ts) repeats
  `runTurnModelStep` (turn-model-step.ts: provider request messages, model stream via
  turn-model.ts / model.ts, events and message persistence) and tool execution
  (turn-tools.ts, tools.ts, tool-result-settlement.ts, streaming-tool-coordinator.ts) until
  the model stops; steering inputs drain at step boundaries (steering.ts, turn-guide-drain.ts);
  `turn-stop.ts` runs Stop hooks and decides continuation; the turn ends with TurnCompleted /
  TurnFailed / TurnCancelled (helpers/turn-errors.ts `appendTurnOutcomeEvent`), the result
  (`TurnResult`) resolves the command, and the drain goes on (auto-drain, target
  continuation, background notifications).
- Files that hold the turn loop: methods/turn.ts, turn-loop.ts, turn-loop-state.ts,
  turn-model-step.ts, turn-model.ts, model.ts, turn-tools.ts, tools.ts, turn-stop.ts,
  steering.ts, runtime-command-queue.ts, prompt-admission.ts.

## 2. The one rule: the original's promise flow on zc-rt threads (binding for every part)

1. Every `async` function is a blocking function on the caller's thread; a `Promise<T>` that
   can reject is `Result<T, RuntimeError>`.
2. All mutable runtime state is `AgentRuntimeInternal` (internal.rs: the fields of
   internal.ts, in its order) inside ONE mutex owned by `AgentRuntime` (agent_runtime.rs).
   A method file's `function foo(this: AgentRuntimeInternal, ...)` is a free function
   `fn foo(runtime: &AgentRuntime, ...)` in the same file; `this.x` is `runtime.lock().x`.
3. A synchronous run of the original between two `await`s is one critical section: lock,
   run, unlock. Every `await` (port I/O, model stream, tool execution, a wait on a Deferred)
   happens with the lock released. This is exactly JavaScript's run-to-completion: state
   changes between awaits are atomic against every other caller, and callers interleave
   only where the original interleaves, at awaits. A single owner thread with a mailbox
   (PORTING.md section 5) cannot reproduce those interleavings without turning every async
   method into a state machine, which would break one-to-one control flow; this is the one
   deviation from section 5's wording, and its safety property (one mutator at a time, no
   lock across I/O, callbacks or mailbox sends) is kept.
4. Never hold the lock across a blocking call, a callback (event sinks, resolvers, user
   closures) or a call of another runtime method. Event sinks are copied out under the lock
   and called after it is released, in the original's order. Re-entering the lock on one
   thread panics with a message naming the invariant (self-check; it is a bug, not an error
   path).
5. `installAgentRuntimeMethods` (methods/index.rs) is `impl AgentRuntime` (the public
   methods, in the original's `proto.x = x` order) plus the impls of the traits
   `AgentRuntimeCoreMethods` / `AgentRuntimeTurnMethods` / `AgentRuntimeHookMethods`
   (internal_*_methods.rs: the signatures of the three interfaces, so the compiler proves
   the runtime has every method); each method delegates to its file's free function. Files
   of other lanes written as free functions over host traits (t2 compaction and rewind, t3
   subagent and reminders, t4 config) are called through small adapters
   `struct XHost<'a>(&'a AgentRuntime)` that implement their traits by locking per call.
6. Fire-and-forget promises (`void this.foo()`) and stored promises (`mcpStartupPromise`)
   run on a named thread from `zc_rt::registry::spawn`; a stored promise is a shared
   `zc_rt::Deferred`-backed value awaited with a cancel token. resolve/reject pairs are one
   `zc_rt::Resolver<Result<T, RuntimeError>>` held under both names. `AbortSignal` is
   `CancelToken` (an absent option stays `Option<CancelToken>` where the original tests for
   absence); `AbortController` is an owned `CancelToken`; `setTimeout` is the runtime's
   `Clock::schedule`; `Promise.all` is `zc_rt::par::par_map`; `Promise.race` and emitters
   are one `Mailbox`.
7. Where the original depends on the FIFO order of microtasks between two suspended
   callers (rare; the command queue makes it explicit), the order is made explicit with the
   queue's resolvers, never left to thread scheduling.
8. Errors: `RuntimeError` (types.rs) is the JavaScript `Error` value the runtime throws and
   inspects: `Cancelled(CancelReason)` (never logged as a failure) or `Thrown(ThrownError {
   name, message, code, core, cause })`; `name` and `code` are what the original reads
   (`error.name === "AbortError"`, `isCoreError`). zc-core has no `error.rs`, so the
   runtime's enum lives in types.rs, the first file every runtime file imports.
9. JavaScript `Map` / `Set` whose iteration order is visible become insertion-ordered
   `Vec`s (`RuntimeTurnFileChangeMap`, `toolNames`); `Date` is milliseconds (`i64`).
10. Telemetry (`RuntimeTelemetryFacade`, `agentTelemetry*`) is not ported (PORTING section
    7); off-peak (`off-peak/*`, `controlOffPeakExecution`) keeps its types and no behaviour
    (PORTING section 7: Z.ai account feature). Both are named in each file's header.

## 2a. Ownership since 2026-12-02: helpers are lane t6's

The 48 files `runtime/helpers/*.rs` are lane t6's (coordinator, 2026-12-02); lane t5 keeps 115
files (top-level runtime files, `methods/`, `off_peak/`). Lane t5 never writes a helper; it
calls them by their PORTING.md names once t6 has written them, and orders its work so that a
file needing an unwritten helper comes later. In sections 3 and 4 every `helpers/...` entry is
lane t6's; it stays in the list only to show the order. Helpers lane t5 needs, in the order
of its parts (lane t6: this is the order that unblocks t5 first):

- part 1: project_memory_recall (`ProjectMemoryRecallPrefetch`), project_memory_extraction
  (`ProjectMemoryExtractionScheduler`), project_memory_dream (`ProjectMemoryUpdate`): types
  of fields in internal.rs; runtime_tools (`initializeRuntimeTooling`) and child_client_ports
  (`ChildClientPortsContext`, `ClientFacingPorts`) for agent_runtime.rs.
- part 2: index, project, data, commands.
- part 3: model_errors, model_anomaly, provider_business_error, model_tool_call_validation,
  turn_errors, conversation, conversation_quotes, runtime_provider_request_messages,
  provider_request_messages.
- part 4: tool_result, tool_allowlist, turn_file_changes, permission_broker,
  streaming_tool_ledger, permission_grant_resume.
- part 5: steering. Part 6: child_client_ports (if not done in part 1).
- part 7: attachments and media (all attachment_*, media_*, compact_media, official_cua_media,
  tool_result_media_persistence, gen_ui_output, provider_mid_conversation_system,
  provider_entry_origins, context_usage_breakdown). Part 8: project_memory, project_memory_agent.
  Part 9: persisted_remote_session_path_repair.

## 3. Dependency order of all 163 files (ledger layers; one SCC of 43 files at layer 34)

Rust modules of one crate may import each other in cycles, so inside the SCC the order is
free; the plan in section 4 orders it by the turn path. `L<n>` = ledger layer.

- L0-L25 (leaf helpers): methods/context_usage_log_compact, helpers/attachment_data_url,
  helpers/attachment_pdf, off_peak/lifecycle, methods/model_request_session_type,
  model_selection, helpers/conversation_quotes, helpers/persisted_remote_session_path_repair,
  helpers/attachment_video, helpers/provider_entry_origins, methods/compact_log_context,
  helpers/provider_mid_conversation_system, helpers/provider_request_messages.
- L34 SCC (43): types, deps, internal, internal_methods, internal_turn_methods,
  internal_hook_methods, command_queue, methods/runtime_model, helpers/tool_result,
  helpers/tool_allowlist, helpers/project_memory_agent, helpers/conversation,
  off_peak/model_binding, helpers/media_capability, methods/context_history_entries,
  helpers/project_memory_extraction, methods/dynamic_workflow_activation,
  helpers/provider_business_error, methods/turn_loop_state, methods/bash_shell_snapshot,
  methods/session_shell_environment, helpers/project_memory_dream, helpers/turn_errors,
  helpers/data, helpers/project_memory, helpers/media_budget, helpers/official_cua_media,
  helpers/project_memory_recall, helpers/model_errors, methods/background,
  methods/context_refresh, methods/embedded_search_branch, methods/shell_environment,
  methods/background_stop_types, methods/model_runtime_headers,
  methods/background_stop_dynamic_workflow, helpers/runtime_provider_request_messages.
- L35: off_peak/runtime, helpers/permission_broker, helpers/commands, helpers/steering,
  helpers/compact_media, helpers/model_anomaly, helpers/project, helpers/attachment_artifacts,
  helpers/attachment_image, helpers/streaming_tool_ledger, helpers/media_attachment_path,
  helpers/media_observability, helpers/model_tool_call_validation, helpers/turn_file_changes,
  permission_grant_recovery, methods/interaction_auto_resolution,
  methods/dynamic_workflow_blocked_reminder, methods/dynamic_workflow_run_hole_notification,
  methods/dynamic_workflow_run_track, methods/projection_anchor,
  methods/dynamic_workflow_run_settings_turn, methods/background_notifications,
  methods/runtime_command_generation, methods/mcp, helpers/gen_ui_output,
  methods/plugin_reference, methods/model_token_limits, methods/model_streaming_event_queue,
  methods/reasoning_stream, methods/model_streaming_event, methods/model_status,
  helpers/context_usage_breakdown, helpers/permission_grant_resume,
  methods/goal_state_reminder, methods/hooks, methods/input_intent_persistence,
  methods/turn_tool_visibility, methods/tool_part_metadata,
  helpers/tool_result_media_persistence, methods/turn_nested_model_usage,
  methods/turn_tool_usage, methods/runtime_reminder_persistence, methods/stable_fork_boundary,
  methods/browser_turn_screenshot, methods/background_bash_output.
- L36: helpers/child_client_ports, helpers/attachment_placeholder,
  helpers/attachment_path_reference, execution_state, methods/dynamic_workflow_run_progress,
  methods/runtime_command_active_loop, methods/residency, methods/context.
- L37: helpers/attachment_media_resolver, permission_full_access, methods/turn_model,
  session_mode_port. L38: helpers/attachments, off_peak/turn, helpers/runtime_tools.
  L39: helpers/index.
- L40: methods/usage_observability, methods/steering, methods/streaming_recovery,
  methods/runtime_command_submit, methods/context_usage,
  methods/streaming_tool_synthetic_result, methods/tool_part_persistence,
  methods/turn_step_finish, methods/turn_execution_fallback, methods/synthetic_notice_metadata,
  methods/file_rewind, methods/tools, methods/compact_persistence, methods/timeline_persistence.
- L41: methods/sample_model, methods/title_generation_sidecar,
  methods/target_completion_verification (+ _telemetry), methods/model,
  methods/turn_model_step_usage, methods/turn_guide_drain, methods/turn_tool_warnings,
  methods/tool_result_settlement, methods/cancelled_stream_persistence,
  methods/prompt_admission, methods/microcompact, methods/rewind, methods/session_fork,
  methods/events, methods/message_persistence, methods/workspace_generate_text.
- L42: methods/goal_summary_title, methods/target, methods/resume, methods/turn_tools,
  methods/turn_stop, methods/compact, methods/rewind_message.
- L43: methods/session_title, methods/target_continuation_loop,
  methods/streaming_tool_coordinator, methods/workspace_checkpoints.
- L44: methods/control_only_turn, methods/turn_model_step. L45:
  methods/dynamic_workflow_run_start, methods/runtime_command_queue, methods/turn_loop.
  L46: methods/dynamic_workflow_run_settings, methods/turn. L47 SCC: methods/index,
  agent_runtime. L48: runtime.

## 4. Plan (parts of at most about 4,000 TS lines; parts 1 to 5 make one turn run)

| part | files (TS lines) | pinned by |
|---|---|---|
| 1 foundation (3,507) | types 982, deps 323, execution_state 82, command_queue 249, internal 175, internal_methods 377, internal_turn_methods 445, internal_hook_methods 32, model_selection 9, permission_grant_recovery 14, session_mode_port 36, runtime 40, agent_runtime 743 (struct, constructor; methods/index.rs grows with every part, done in part 10) | tests/runtime-command-queue.test.ts (8 pure cases here, 2 drain cases in part 5); probes `lanes/t5/foundation_probe.ts` (cloneModelSelection, constants, execution-state entry, queue order) |
| 2 events, persistence, context, construction callees (4,100) | methods/events 697, message_persistence 394, timeline_persistence 167, context 368, context_refresh 50, context_history_entries 16, helpers/runtime_tools 291, methods/mcp 242, dynamic_workflow_activation 182, dynamic_workflow_blocked_reminder 166, off_peak/{lifecycle 242, model_binding 156, runtime 283, turn 33} (types only), helpers/{index 26, project 20, data 27, commands 103}, residency 31, projection_anchor 39, input_intent_persistence 73, session_shell_environment 226, shell_environment 55, bash_shell_snapshot 213 | runtime-persistence (event and persistence order), runtime-trace, runtime-external-child-session-events, runtime-session-residency |
| 3 the model step (4,104) | runtime_model 107, model 520, model_status 142, model_streaming_event 14, model_streaming_event_queue 74, reasoning_stream 28, model_token_limits 81, model_runtime_headers 72, model_request_session_type 29, turn_model 218, turn_model_step 884, turn_model_step_usage 201, turn_step_finish 46, helpers/{model_errors 325, model_anomaly 127, provider_business_error 207, model_tool_call_validation 111, turn_errors 267, conversation 138, conversation_quotes 68, runtime_provider_request_messages 78, provider_request_messages 367} | runtime-model-lifecycle, runtime-model-creation-failure, runtime-model-anomaly, runtime-model-admission, runtime-model-session-type, runtime-stream-recovery, runtime-reasoning-history, runtime-model-selection |
| 4 tools in the turn (3,209) | turn_loop 277, turn_loop_state 211, turn_tools 298, tools 306, tool_result_settlement 289, tool_part_persistence 81, tool_part_metadata 40, streaming_tool_synthetic_result 71, turn_tool_usage 82, turn_tool_visibility 34, turn_tool_warnings 82, turn_nested_model_usage 60, turn_stop 237, turn_guide_drain 66, cancelled_stream_persistence 54, synthetic_notice_metadata 95, embedded_search_branch 53, permission_full_access 110, interaction_auto_resolution 29, runtime_reminder_persistence 120, goal_state_reminder 79, helpers/{tool_result 114, tool_allowlist 132, turn_file_changes 95, permission_broker 25, streaming_tool_ledger 136, permission_grant_resume 33} | runtime-tool-loop (tool cases), runtime-tool-result-settlement, runtime-tool-allowlist, runtime-streaming-tool-part-identity, runtime-cancel, permission-full-access, runtime-reminders |
| 5 the turn entry and the queue (3,538): ONE TURN RUNS | turn 1155, runtime_command_queue 497, runtime_command_submit 75, runtime_command_generation 66, runtime_command_active_loop 90, prompt_admission 167, control_only_turn 259, hooks 160, helpers/steering 337, turn_execution_fallback 292, usage_observability 428, background_bash_output 12 | runtime-tool-loop (turn cases), runtime-command-queue (drain cases), runtime-queue-auto-drain, runtime-input-presentation, runtime-hooks, runtime-task-notification-usage; an integration test file under crates/zc-core/tests/ (requested) with a scripted model |
| 6 steering, recovery, background (3,550) | steering 1445, streaming_recovery 370, streaming_tool_coordinator 426, browser_turn_screenshot 209, helpers/child_client_ports 78, background 484, background_stop_types 64, background_stop_dynamic_workflow 73, background_notifications 246, stable_fork_boundary 155 | runtime-tool-loop (steering), runtime-context-finish-recovery, runtime-stream-recovery, background-notifications.test.ts |
| 7 attachments, media, context usage (3,487) | helpers/{attachments 349, attachment_media_resolver 512, attachment_artifacts 110, attachment_data_url 36, attachment_image 66, attachment_pdf 40, attachment_video 43, attachment_placeholder 47, attachment_path_reference 108, media_attachment_path 131, media_budget 281, media_capability 161, media_observability 196, compact_media 120, official_cua_media 28, tool_result_media_persistence 118, gen_ui_output 20, provider_mid_conversation_system 233, provider_entry_origins 82, context_usage_breakdown 128}, methods/{context_usage 421, context_usage_log_compact 107, plugin_reference 150} | runtime-read-pdf, src/runtime/helpers/gen-ui-output.test.ts, attachment cases of runtime-tool-loop |
| 8 compaction calls, memory, titles, side models (3,341) | compact 468, compact_persistence 381, compact_log_context 23, microcompact 116, helpers/{project_memory 27, project_memory_agent 133, project_memory_extraction 173, project_memory_recall 312, project_memory_dream 252}, session_title 419, title_generation_sidecar 341, goal_summary_title 296, sample_model 125, workspace_generate_text 275 | runtime-compact (around lane t2's compact files), runtime-output-token-continuation*, runtime-memory, -memory-recall, -memory-permission, -memory-dream, -memory-extraction, src/runtime/methods/sample-model.test.ts |
| 9 resume, rewind, targets (3,824) | resume 465, rewind 391, rewind_message 740, file_rewind 717, workspace_checkpoints 357, helpers/persisted_remote_session_path_repair 195, target 431, target_continuation_loop 86, target_completion_verification 405, target_completion_verification_telemetry 37 | runtime-unbound-resume, resume and rewind cases of runtime-persistence |
| 10 fork, dynamic workflows, the method table (3,134) | session_fork 1498, dynamic_workflow_run_start 325, dynamic_workflow_run_settings 397, dynamic_workflow_run_settings_turn 123, dynamic_workflow_run_track 45, dynamic_workflow_run_hole_notification 148, dynamic_workflow_run_progress 203, methods/index 395 | src/runtime/methods/session-persistence-concurrency.test.ts, dynamic-workflow-*.test.ts |

Not ported by rule: telemetry (runtime-agent-telemetry, runtime-compact-telemetry tests are
not ported), off-peak behaviour.

## 5. Blockers (the resistance that decides part 1)

The runtime struct cannot exist one to one until these files of lane t3 (t1 earlier) exist;
each is a one-line skeleton today (checked 2026-12-02 with `wc -l`):

| needed item | TS file (lines) | Rust file |
|---|---|---|
| TurnState, TurnAttachment, ToolCall | agent/turn-state.ts (266) | agent/turn_state.rs |
| MessageHistory, MessageHistoryImpl, RuntimeMessageEntry | agent/message-history.ts (731) | agent/message_history.rs |
| SessionHistoryHydrationResult, hydrateMessageHistoryFromSession | agent/session-history-hydrator.ts (598) | agent/session_history_hydrator.rs |
| TurnMachineImpl | agent/turn-machine.ts (344) | agent/turn_machine.rs |
| ToolScheduler, ToolSchedule, ToolDependency | tool/scheduler.ts (245) | tool/scheduler.rs |
| ToolRegistry, createToolRegistry | tool/registry.ts (147) | tool/registry.rs |
| ToolExecutor, createToolExecutor | tool/executor/types.ts (254), impl.ts (191) and the executor tree | tool/executor/*.rs |
| HookRunner, HookRunResult, runners | hooks/types.ts (103), runner.ts (462), configured-runner*.ts | hooks/*.rs |
| WorkspaceHookRuntimeAdmissionPort | hooks/workspace-hook-runtime-admission.ts (330) | hooks/workspace_hook_runtime_admission.rs |
| createDenyPermissionBroker | permission/broker.ts (173) | permission/broker.rs |
| MemoryRecallState, createMemoryRecallState | memory/recall/index.ts (41), types.ts (35) | memory/recall/*.rs |
| WorkflowBlockedReminderClock | runtime-task/workflow-blocked-reminder.ts (211) | runtime_task/workflow_blocked_reminder.rs |
| projectPersistentAgentMemoryTools | subagent/persistent-memory.ts | subagent/persistent_memory.rs |

Blocked by them in part 1: internal.rs, agent_runtime.rs, execution_state.rs,
session_mode_port.rs, permission_grant_recovery.rs (keyed by the runtime), runtime.rs
(re-exports AgentRuntime), the internal_*_methods.rs traits (their signatures name
MessageHistory entries, ToolSchedule, HookRunResult, TurnState), five items of types.rs
(AgentRuntimeDeps, DrainedPendingInputDiagnostics, RunModelTextRequestOptions,
ResumeSessionResult, and `attachments` of the queue's prompt command) and the deps.rs
re-exports of those files. Request R-T5-1 in REQUESTS.md.

### Second-run list (2026-12-02): what each remaining file waits on

R-T5-1 was answered by moving 17 substrate files to lane t5. Of them, 6 are done; the rest
wait on items of other lanes (checked by reading the Rust files, 2026-12-02):

| lane t5 file | missing item (file, owner) |
|---|---|
| agent/message_history.rs | `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES` (system_reminder/source.rs, t3, ported in part without them); `buildPromptAttachmentReminderBodies`, `PromptAttachmentReminderInput` (system_reminder/prompt_attachment.rs, t3, skeleton) |
| agent/loaded_skills.rs, runtime_input_presentation.rs, compact_session.rs, index.rs | agent/message_history.rs (above) |
| agent/session_history_hydrator.rs | message_history.rs (above); `getSystemReminderDescriptor`, `wrapSystemReminderForSource` (system_reminder/source.rs, t3) |
| agent/tool_search_hydration.rs | `compactDiscoveryMetadata` (tool/search/history.rs, t2, skeleton) |
| tool/executor/types.rs | `ToolRegistry` (tool/registry.rs, t3: only `tool_description_for_provider` ported); `BackgroundTaskControlPort`, `ToolBatchEvent`, `ToolEntry` (tool/types.rs, partly ported without them) |
| tool/executor/errors.rs | `getInitialInputValidationModelContent` (tool/executor/validation.rs, t7, skeleton); `projectExecutionErrorPayload` (errors/error_payload.rs, skeleton) |
| tool/executor/events.rs | `summarizeInput` (tool/executor/utils.rs, t7, skeleton); `ToolResultSerialization` (tool/types.rs) |
| hooks/types.rs `ConfiguredHookRunnerOptions` | `WorkspaceHookRuntimeAdmissionPort` (hooks/workspace_hook_runtime_admission.rs, t7); `WorkspaceHookBundleSnapshot` (zc-contracts hooks/workspace_hook_trust.rs, not ported) |
| internal.rs, agent_runtime.rs (struct and constructor) | the above, plus `createToolRegistry` (t3), `createDenyPermissionBroker` (permission/broker.rs, t3), `MemoryRecallState`, `createMemoryRecallState` (memory/recall/*, t3), `WorkflowBlockedReminderClock` (runtime_task/workflow_blocked_reminder.rs, t3), `projectPersistentAgentMemoryTools` (subagent/persistent_memory.rs, t3), `createToolExecutor` (tool/executor/impl_.rs, t7), helpers `runtime_tools`, `child_client_ports`, `project_memory_*` (t6) |

agent/file_part_hydration.rs needs only contracts items: not blocked.

## 6. Decisions recorded

- `ActiveTurnKind` and `ActiveTurnInfo` are items of types.ts; lane t4's methods/config.rs
  declares its own copies. types.rs declares them one to one; request R-T5-2 asks t4 to use
  them.

## 7. Work log

### 2026-12-02, first run (part 1, the unblocked half)

Checks (all through `./x`, lane t5): `ZC_LANE=t5 ./x mine -p zc-core`: 0 diagnostics in
lane t5's files, whole build 0 errors 0 warnings at the time; `./x clippy-mine -p zc-core`:
no findings; `./x fmt-mine` applied; `./x test -p zc-core --lib -- runtime::types
runtime::command_queue runtime::deps runtime::model_selection`: 16 passed, 0 failed.
Probe: `lanes/t5/foundation_probe.ts`, run from `lanes/t5/scratch` with
`../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/foundation_probe.ts`
(the probe path must be absolute; `x` changes directory). Every expected value of the 16
tests matched its printout.

- model_selection.rs: `clone_model_selection`. Test pins the JSON with and without options.
- types.rs: 70 of the 74 items of types.ts in order, plus `RuntimeError` / `ThrownError`
  (the runtime's error enum; `core` boxed to keep `Result` small). Inline object and literal
  types got names (`AgentRuntimeConfigToolSearch`, `RuntimeClientMode`, `ModelStreamingMode`,
  `ModelExecution*`, `BrowserAmbientContext`, `PromptAdmission*`, ...). Intersections:
  `ExecuteTurnOptions { base: ExecuteTurnOptionsBase, automation_id, off_peak_task_id,
  off_peak_run_type }` and `PromptAdmissionOptions { base: ExecuteTurnOptions, .. }`, both
  `Deref`/`DerefMut` to their base, so `options.input_id` reads as in the original.
  `PromptAdmissionReceipt::Started.completion` is a `Deferred<Result<TurnResult,
  RuntimeError>>`. `ActiveForegroundExecutionState.dispose_parent_abort` is
  `Box<dyn FnMut() + Send>`. `RuntimeModelFactory` returns `Result` (the original's factory
  throws). `ContextUsage*` "extends ContextUsageMetric" embed it as a flattened `metric`
  field (key order to be checked against methods/context-usage.ts in part 7).
  `Partial<ModelAnomalyGuardConfig>` is the contracts' `ModelAnomalyGuardConfigPatch`;
  `subagents.builtInModelSelectionOverrides` is zc_shared's `BuiltInModelSelectionOverrides`;
  `mcp.servers` is the contracts' `JsRecord<McpServerConfig>`.
- command_queue.rs: whole file except `PromptRuntimeCommand.attachments`. All six command
  payloads are boxed (clippy: kilobytes of size difference). `mode` is the enum variant.
  resolve/reject are clones of one `Resolver`. The 8 pure cases of
  tests/runtime-command-queue.test.ts are ported plus an off-peak batch case and the id
  sequence; the 2 lease cases go with methods/runtime_command_queue.rs (part 5).
- deps.rs: `basename`, `join`, `resolve_path` (node:path POSIX, pinned), `create_query_id`,
  `create_child_trace_context`, `trace_context_to_log_context`, and every re-export whose
  source exists. Known difference: the log context's `queryId` serializes after `spanId`
  (the contracts' `LogContext` struct order); log output only.

### 2026-12-02, second run (brief 2: the substrate)

Checks per file (lane t5, through `./x`): `ZC_LANE=t5 ./x mine -p zc-core` 0 diagnostics in
lane t5's files (whole build 0 errors 0 warnings at each check); `./x clippy-mine -p zc-core`
no findings; `./x fmt-mine` applied; `./x test -p zc-core --lib -- <module>`: turn_state 2,
scheduler 4, message_history_usage 1, tool_part_order 1, turn_machine 3, command_queue 10
passed, 0 failed. Probe: `lanes/t5/substrate_probe.ts` (run from `lanes/t5/scratch` with
`../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/substrate_probe.ts`); every
expected value of the 11 new tests matched its printout. The run was interrupted by a full
disk (ENOSPC on /path/to/disk); no write was cut short.

- turn_state.rs: whole file. `ToolCall` holds `ModelToolCall` as a flattened `base` with
  `Deref`; `ModelMessage.role` is the contracts' `ModelMessageRole`; dates are epoch ms
  (`new Date()` = `SystemClock::new().wall_ms()`).
- scheduler.rs: whole file. Thrown `CoreError` is `Err(Box<CoreError>)` (clippy
  result_large_err). The JavaScript `Map`s are insertion-ordered vectors with `Map.set`
  semantics (pinned: duplicate call ids keep both items, the remaining map keeps the last).
  `ToolSchedulerOptions` is public (the public constructor takes it); `itemsMap` is behind a
  mutex so `default_tool_scheduler()` (OnceLock) works through `&self`.
- message_history_usage.rs: whole file; `TokenUsageInfo` holds integers, so `isFinite` and
  `floor` are the identity.
- tool_part_order.rs: whole file; returns `Vec<&ToolPart>` (the original returns the same
  objects); identity is "no later part with the same call id".
- turn_machine.rs: whole file. The interface's `state` property is `TurnMachine::state()`;
  inline types named `TurnToolCompletion`, `DrainedTurnPendingInputs`; `crypto.randomUUID()`
  is `zc_shared::uuid::create_uuid`; errors boxed as in scheduler.rs.
- hooks/types.rs: every item but `ConfiguredHookRunnerOptions` (in place, `#[cfg(any())]`).
  The callback union is `HookCallbackReturn`; a rejected callback promise is
  `Err(RuntimeError)`; the inline function types are named `HookAdmission`, `HookEmitEvent`
  (clippy type_complexity); `async` is `async_`.
- command_queue.rs: `PromptRuntimeCommand.attachments: Option<Vec<TurnAttachment>>` added;
  the file is now whole.

After the disk was freed (same run): file_part_hydration.rs done (2 tests, probe
`lanes/t5/file_part_probe.ts`; async read = blocking read with a never-firing cancel token,
failures swallowed; the data-URL pattern through `JsRegex`). Written and left wrapped, each
with a `WAITS ON:` header line: agent/message_history.rs, loaded_skills.rs,
runtime_input_presentation.rs, compact_session.rs, tool_search_hydration.rs, index.rs;
runtime/internal.rs, internal_hook_methods.rs, execution_state.rs, session_mode_port.rs,
permission_grant_recovery.rs, runtime.rs. All of them parse (`./x mine` and `./x fmt-mine`
pass with them in the tree). Decisions in the wrapped files, to be checked when they are
unwrapped:
- message_history.rs: `RuntimeMessageSource` = `SystemReminder(SystemReminderSource)` |
  `Runtime(RuntimeOwnMessageSource)` (untagged); it codes against `SystemReminderSource` as a
  `Copy` enum with variants `ContextPrefix`, `SkillsListing`, `TodoReminder`,
  `PromptAttachment` and `SYSTEM_REMINDER_SOURCES` as an array of it, and against
  `PromptAttachmentReminderInput` with `Option` fields and `Default`,
  `PromptAttachmentReminderKind::{File, InlineText}` and
  `From<&AttachmentPreview> for PromptAttachmentReminderPreview` (to be aligned with what lane
  t3 writes). `buildUserMessageEntries` returns `(first, rest)`.
- internal.rs: the state struct only (the method interfaces are traits implemented by
  `AgentRuntime`); `agentTelemetry` not ported (telemetry).
- session_mode_port.rs: the port holds `Weak<AgentRuntime>` (strong would be a cycle through
  the executor); errors cross as `PortError::failed(message)`; `config.mode` is assumed
  `Option<String>` and `ExecutionPermissionMode: Into<CollaborationMode>` (to be checked).
- permission_grant_recovery.rs: the `WeakMap` is a process-wide map keyed by the runtime's
  address; `AgentRuntime`'s `Drop` must remove the entry (`unpublished_permission_grants_delete`).
- execution_state.rs: `buildExecutionStateEntry` takes the timestamp (the runtime's `now`).

Next for a successor (second run): done or superseded by the third run below.

### 2026-12-02, third run (unwrap pass, executor files, part 1 continued)

Checks per file (lane t5, through `./x`): `ZC_LANE=t5 ./x mine -p zc-core` 0 diagnostics in
lane t5's files at every check (whole build 0 errors / 0 warnings except at the last check,
where 1 error sat in another lane's file); `./x clippy-mine -p zc-core` no findings; `./x
fmt-mine` applied; `./x test -p zc-core --lib -- tool::executor::events tool::executor::errors
agent:: hooks::types` 50 passed, 0 failed; `runtime::types` 3, `runtime::deps` 2 passed. Probe:
`lanes/t5/run3_probe.ts` (run from `lanes/t5/scratch` with `../../../x js
/path/to/polybius-dev/Rust-Port/lanes/t5/run3_probe.ts`); every expected value of
the probe-pinned tests matched its printout.

Unwrapped and checked: hooks/types.rs `ConfiguredHookRunnerOptions`; agent/message_history.rs
(fixes: the token spread copies nothing, `MessageHistoryInput::Entry` boxed, two `Copy`
clones, one collapsed `if`), loaded_skills.rs, runtime_input_presentation.rs,
compact_session.rs (the preserved segment's anchor id is a plain `MessageId`).
Written and checked: tool/executor/types.rs, errors.rs, events.rs; types.rs
`AgentRuntimeDeps`, `DrainedPendingInputDiagnostics`, `RunModelTextRequestOptions`; deps.rs
re-exports; internal_hook_methods.rs; internal_methods.rs; internal_turn_methods.rs. Written
and wrapped:
agent/session_history_hydrator.rs, types.rs `ResumeSessionResult` (in place),
agent_runtime.rs. internal.rs corrected (still wrapped): `registry: Arc<dyn ToolRegistry>`,
`executor: Option<Arc<dyn ToolExecutor>>` (`undefined` until the constructor's tooling step),
`read_file_state: Arc<Mutex<ReadFileStateMap>>` (shared with the executor and tool contexts,
as tool/types.rs's context holds it).

Decisions (one to one could not be kept literally):
- executor/events.rs: `emitToolCallResult` (10 positional parameters) and
  `emitPermissionRequested` (9) take a run of them as one struct in the same order
  (`ToolCallResultArgs`, `PermissionRequestedArgs`), because clippy too_many_arguments may not
  be silenced; payloads are built in the object literal's key order. The `error` object of
  `tool_call_error` serializes in `ToolExecutionError`'s struct order (tool/types.rs, not
  lane t5's), which differs from the original's literal order (type, message, code); the test
  compares that payload by value.
- executor/errors.rs: `isCoreError` also holds for `RuntimeError::Thrown` carrying a
  `CoreError`; a non-core error's `name` is the `RuntimeError`'s name or `"Error"`; no
  `stack` (no field for it in `ToolExecutionError`).
- executor/types.rs: `executeSchedule`'s async generator is the trait `ToolScheduleRun`
  (`next(cancel)`, `finish()`); the optional `authorizeAppTool?` is a trait method whose
  default answers `None`.
- internal_methods.rs: an `ActiveTurnSteeringState` argument is identified by its `turn_id`;
  the method works on `AgentRuntimeInternal.active_turn` (the original passes that object).
- agent_runtime.rs: two-phase construction (header): phase 1 builds the state in the
  constructor's order inside `Arc::new_cyclic`; phase 2 runs `createDefaultSubagentPort`,
  `initializeRuntimeTooling`, `initializeMessageHistoryFromContext`, `startMcpStartup` on the
  finished `Arc`, in order. The fields phase 1 sets after `createDefaultSubagentPort`'s line are
  not read by it (checked in the TS). Off-peak and telemetry not ported (PORTING section 7).

Next for a successor (third run), in this order:
1. internal_turn_methods.rs: done in the third run (five methods wait in place, see section 0).
2. Part 2 (section 4) in bulk, each file wrapped with its WAITS ON line: methods/events.rs,
   message_persistence.rs, timeline_persistence.rs, context.rs, context_refresh.rs,
   context_history_entries.rs, mcp.rs, dynamic_workflow_activation.rs (unblocks internal.rs
   and the constructor), dynamic_workflow_blocked_reminder.rs (`create_workflow_blocked_reminder`
   takes the runtime's `Weak`), residency.rs, projection_anchor.rs, input_intent_persistence.rs,
   session_shell_environment.rs, shell_environment.rs, bash_shell_snapshot.rs; off_peak/* types.
3. Unwrap pass whenever an awaited item lands (look at the tree): tool/search/history.rs
   (lane t8 step 7) unblocks tool_search_hydration.rs, then session_history_hydrator.rs,
   agent/index.rs, `ResumeSessionResult`, `resume_from_store`; memory/recall (t8 step 5),
   workflow_blocked_reminder (t8 step 6), persistent_memory (t8 step 6), helpers
   runtime_tools / project_memory_* (t6), tool/executor/impl_.rs (t7) unblock internal.rs and
   agent_runtime.rs.
4. The construction test (agent_runtime.rs): fake ports (event store, model factory), check the
   state the constructor leaves (turn number 0, budget strategy preflight, working directory
   ".", app version "0.0.0", queue auto-drain on, empty history), pinned by a probe that
   constructs the original `AgentRuntime` over the same fakes.

### 2026-12-02, fourth run (part 2 in bulk, unwrap pass)

Checks (lane t5, through `./x`), at the end of the run: `ZC_LANE=t5 ./x mine -p zc-core` 0
diagnostics in lane t5's files, whole build 0 errors 0 warnings; `./x clippy-mine -p zc-core` no
findings; `./x fmt-mine` applied; `./x test -p zc-core --lib -- runtime:: agent::message_history`
175 passed, 0 failed (lane t5's new tests: dynamic_workflow_activation 1, projection_anchor 1,
input_intent_persistence 1, synthetic_notice_metadata 1, context_history_entries 1, mcp 1,
bash_shell_snapshot 2, shell_environment 1, model_request_session_type 1, turn_loop_state 1,
types 1 more (SharedPromise; 4 in all)). Probe: `lanes/t5/part2_probe.ts`, run from
`lanes/t5/scratch` with `../../../x js
/path/to/polybius-dev/Rust-Port/lanes/t5/part2_probe.ts`; every expected value of
the new tests matched its printout (the bash snapshot selection rows are compared by value: the
original builds the object in another key order than the contracts' struct declares).

Blockers: at the start of the run every lane t8 / t6 / t7 item was a skeleton. Checked again
at the end: lane t8 delivered memory/recall/*, memory/project_root.rs, memory_file_path.rs,
runtime_task/workflow_blocked_reminder.rs, subagent/persistent_memory.rs and
tool/search/history.rs (`compact_discovery_metadata`) during the run. That unblocked the
hydrator chain, unwrapped and checked at the end of the run: agent/tool_search_hydration.rs
(done, 1 test), agent/session_history_hydrator.rs (compiles, clippy clean, tests not ported
yet), agent/index.rs, types.rs `ResumeSessionResult`, internal_methods.rs `resume_from_store`,
deps.rs re-exports (final check: `./x test -p zc-core --lib -- runtime:: agent::` 216 passed, 0
failed; mine / clippy 0). methods/dynamic_workflow_blocked_reminder.rs (wrapped) was adapted to
lane t8's real clock API (`WorkflowBlockedReminderHost`, `new(host, None, clock)`; the
constructor passes a `SystemClock`). Still skeletons at the end: helpers runtime_tools,
project_memory_recall / _extraction / _dream (t6), tool/executor/impl_.rs (t7),
tool/handlers/index.rs, runtime_task/workflow_notification_copy.rs (t3). So internal.rs and
agent_runtime.rs stay wrapped (internal.rs waits only on the three t6 helper types) and the
construction test cannot be written yet.

Additions to done files (compiled and checked in this run):
- types.rs: `impl From<PortError> for RuntimeError` (cancelled stays the abort, a failed port
  keeps name and message, an absent optional method is the `TypeError "<method> is not a
  function"`); [`SharedPromise<T>`]: a stored promise with several waiters (`resolve` first wins,
  `wait(cancel)` clones), used for `mcpStartupPromise` and the pending session persistence (1 test,
  joins its waiter thread).
- deps.rs: `trace_log_context(trace, fields)`, the Rust form of `{ ...traceContextToLogContext(
  traceContext), ...fields }` (every runtime log call uses it).
- agent/message_history.rs: `From<&zc_contracts ModelInputMessage>` for the history's
  `ModelInputMessage` (the context builder's system messages; the two TS interfaces are one
  structural type).
- internal_methods.rs: `initialize_message_history_from_context` returns `Result` (a failed
  `ContextBuilder::build` is the original's throw); `start_mcp_startup` returns
  `Option<SharedPromise<McpConnectionSnapshot>>` (the original's promise never rejects).
- internal_turn_methods.rs: `AssistantMessageUpdate.tokens` is `TokenUsageInfo`; the four
  compaction methods, `MicrocompactContext`, `CompactActiveConversationResult` unwrapped.
- Wrapped files adjusted: internal.rs (`mcp_startup_promise: Option<SharedPromise<..>>`),
  agent_runtime.rs (`new` returns `Result<Arc<AgentRuntime>, RuntimeError>`; `Drop` also calls
  methods/events.rs `session_event_state_delete`).

Decisions (one to one could not be kept literally):
- Method files call other runtime methods through the traits (`runtime.persist_message(..)`), as
  the original calls them through `this` (tests of the original patch methods on the instance).
  A synchronous callee that is a runtime function locks by itself, so the caller releases the lock
  before calling it (rule 4); the stretch is therefore split at such calls.
- events.rs: the sink port cannot fail in Rust (`on_session_event` returns nothing), so the
  original's "Session event sink failed" branch has no input; the two module `WeakMap`s are
  process-wide maps keyed by the runtime's address, emptied in `Drop`.
- residency.rs: `trackResidencyBlockingWork(promise)` has a blocking form (the trait method) and
  a detached form for stored promises that counts in the caller's slice and runs the work on a
  named registry thread.
- mcp.rs: `Promise.all([status(), listTools()])` reads the two in order on the startup thread.
- bash_shell_snapshot.rs: `accessSync(X_OK)` is "exists and an execute bit is set" (no `unsafe`
  in zc-core for access(2)).
- context.rs: the original's `ContextBuilder` interface has two Rust types (R-T5-12).

Next for a successor (fourth run), in this order:
1. Write (wrapped where they need the runtime): methods/session_shell_environment.rs (226 TS
   lines; types `SessionShellConfig`, `SessionShellEnvironmentCandidate`,
   `SessionShellEnvironment` and the pure `getSessionShellSelectionFromConfig`,
   `resolveSessionShellCandidate`, `applySessionShellToEnvInfo` can compile now; events.rs and
   context.rs import `persist_session_shell_environment_snapshot` and
   `get_context_source_shell_display_name` from it), methods/background.rs (484; its pure
   helpers `backgroundInfoFromRuntimeTask`, `commandFromRuntimeTask`,
   `runtimeTaskTypeFromBackgroundInfo`, `toolNameFromRuntimeTaskType`,
   `isTerminalBackgroundTaskInfoStatus`, `toBackgroundTaskInfoStatus` and the stop types can
   compile now; `RuntimeBackgroundStopOptions` / `RuntimeBackgroundStopResult` unblock
   internal_turn_methods.rs `stop_background_task`), off_peak/{lifecycle, model_binding,
   runtime, turn}.rs (types, and behaviour-less functions: `get_off_peak_execution` and
   `get_off_peak_model_binding` answer `None`; residency.rs and runtime_model.rs import them).
2. The rest of part 2 from section 4: helpers are lane t6's; methods/context_history_entries.rs
   is done.
3. Unwrap pass whenever an awaited item lands (`wc -l` the files named in each WAITS ON line);
   then internal.rs, agent_runtime.rs and the construction test (section 7, third run, item 4).
4. A `Model` fake for zc-core tests (part 3 needs it anyway), then a test of
   `with_model_invocation_context` (merge order: the layer's fields win, the call's others stay;
   `bind` keeps the wrapper), pinned by a probe of `withModelInvocationContext`.

### 2026-12-07, fifth run (part 2 rest, cycle step 2, step 3 as far as it goes, part 3 leaves)

Checks at the end (lane t5, through `./x`): `ZC_LANE=t5 ./x mine -p zc-core` 0 diagnostics in
lane t5's files, whole build 0 errors 0 warnings; `./x clippy-mine -p zc-core` no findings;
`./x fmt-mine` applied; `./x test -p zc-core --lib -- runtime:: agent::` 230 passed, 0 failed.
New tests (8): background 1, session_shell_environment 2, off_peak::turn 1, reasoning_stream 1,
model_streaming_event_queue 1 (joins its writer thread), execution_state 1, plus the six of the
first check (6 passed before the unwraps). Probe: `lanes/t5/run5_probe.ts`, run from
`lanes/t5/scratch` with `../../../x js
/path/to/polybius-dev/Rust-Port/lanes/t5/run5_probe.ts`; every expected value of
the new tests matched its printout (payload 6 rows, env 4, reasoning 2, queue 6, exec entry 2,
takeover 3). Lane t9's sweep was in flight during the first compile (errors in
tool/executor/errors.rs and events.rs, not touched by this run); it landed during the run.

Written: methods/session_shell_environment.rs, background.rs, background_stop_types.rs,
background_stop_dynamic_workflow.rs, off_peak/{lifecycle, model_binding, runtime, turn}.rs,
methods/model_streaming_event.rs (wrapped), reasoning_stream.rs, model_streaming_event_queue.rs.
Unwrapped: internal.rs, agent_runtime.rs (cycle step 2: `&AgentRuntime` is a real type, top of
this file), permission_grant_recovery.rs, runtime.rs, execution_state.rs,
internal_turn_methods.rs `stop_background_task`.

THE RESISTANCE OF STEP 3 (not overcome): `AgentRuntime` implements none of the three method
traits. Their `impl` is methods/index.rs (part 10) and can compile only when every one of the
~174 methods has a body. Every method file calls other runtime methods through those traits
(`runtime.create_event(..)`, `runtime.append_event(..)`, `runtime.persist_message(..)`), so
the files that waited "only on AgentRuntime" in fact wait on the trait impls: events.rs,
message_persistence.rs, timeline_persistence.rs, context.rs, context_refresh.rs, residency.rs,
dynamic_workflow_blocked_reminder.rs, model_streaming_event.rs, session_mode_port.rs and the
gated functions of execution_state.rs and background.rs. Only functions that use `lock()` and
free functions alone could be unwrapped (done in this run). Options for the coordinator:
(a) keep it so, and unwrap the method files in part 10 together with methods/index.rs; (b)
change the rule so that a method file calls the callee's free function directly
(`events::append_event(runtime, ..)`) instead of the trait method; then each file unwraps as
soon as its callees' files compile, and methods/index.rs only routes the public surface. (b)
loses the original's late binding through `this` (tests that patch a method on the instance);
(a) keeps it but leaves part 2 unverified until part 10. A decision is needed before more files
are unwrapped (request R-T5-15).

Decisions (one to one could not be kept literally):
- background.rs: `buildBackgroundTaskPayload` is a free function without the runtime (the
  original's `this` method never reads `this`); private helpers are `pub` so that they compile
  and are tested before their gated callers; the stop result union is an enum
  (`RuntimeBackgroundStopResult::{Ok, Failed}` with `ok()`); `RuntimeBackgroundStopInitiator`
  is the registry's `RuntimeTaskStopInitiator`; the dwf `unsupported` callback is a `fn`.
- session_shell_environment.rs: `applySessionShellToEnvInfo<T>` is written for `EnvInfo`;
  `persistSessionShellEnvironmentSnapshot` returns nothing (never rejects).
- reasoning_stream.rs: the map of shared block objects is a list of `(id, index)`.
- model_streaming_event_queue.rs: the promise chain is one named registry thread fed by a
  channel; the queue takes a writer closure (`create_model_streaming_event_queue_with_writer`),
  the runtime form wraps `emit_model_streaming_event`; `events` is `Arc<Mutex<Vec<..>>>`.
- off_peak/*: types kept, behaviour not ported (PORTING section 7); `OffPeakLifecycle`'s
  getters are methods (`terminal()`); residency.rs (wrapped) adjusted.
- agent_runtime.rs: `close_browser_session` corrected to the real port call
  (`implements(CloseSession)`, `BrowserControlListInput`, a never-firing cancel token).
- execution_state.rs: `config.mode` is `Option<CollaborationMode>`; the permission mode is
  converted through its literal (every permission mode is a collaboration mode).

Next for a successor (fifth run), in this order:
1. Read the coordinator's answer to R-T5-15 (above). Under (b), rewrite the trait calls of the
   wrapped method files to free-function calls and unwrap them one by one; under (a), go on with
   part 3 in bulk.
2. Part 3 in bulk, wrapped (section 4): runtime_model rest, model 520, model_status 142,
   model_token_limits 81, model_runtime_headers 72, turn_model 218, turn_model_step 884,
   turn_model_step_usage 201, turn_step_finish 46. Done of part 3: model_request_session_type,
   reasoning_stream, model_streaming_event_queue (queue), model_streaming_event (wrapped).
3. Step 4 when `initialize_runtime_tooling` (lane t6, helpers/runtime_tools.rs) and
   `create_tool_executor` (lane t7, tool/executor/impl_.rs) compile and the field
   `memory_extraction_scheduler` has its type (R-T6-2): unwrap `AgentRuntime::new`, then the
   construction test (section 7, third run, item 4).

### 2026-12-07, sixth run (brief 3, part 1 under the ruling on R-T5-15)

Checks at the end (through `./x`, ZC_LANE=t5): `./x mine -p zc-core` 0 diagnostics in lane t5,
whole build 0 errors 0 warnings; `./x clippy-mine -p zc-core` no findings; `./x fmt-mine`
applied; `./x test -p zc-core --lib -- runtime:: agent::` 230 passed, 0 failed (no new test:
every unwrapped function takes a runtime, and none can be constructed before step 4).
Unwrapped by items gated in place (`#[cfg(any())]` per item with a WAITS ON line, the file's
order kept): methods/events.rs, message_persistence.rs, timeline_persistence.rs; every
`runtime.method(..)` call in them is now the free-function call. The list of what compiles is
at the top of this file.
THE WALL (not overcome): (1) `append_event` needs `record_tool_usage_from_event`
(usage_observability.rs, part 5, skeleton) and lane t2's checkpoint writers (R-T5-11, not
ported); (2) config.rs (lane t4) has no getters over `&AgentRuntime` (new request R-T5-16:
`get_session_model_selection`, `get_plan_enabled`, `get_tools`). Almost every remaining method
file reaches one of the two. Not unwrapped, for that reason (still wrapped): context_refresh.rs
(calls context.rs's gated functions), context.rs (lane t3/t6 items, start_mcp_startup gated),
residency.rs (`has_active_or_queued_turn_work`, not ported), model_streaming_event.rs
(append_event), dynamic_workflow_blocked_reminder.rs (`enqueue_background_task_notification`,
not ported; lane t3 skeleton). Part 2 (model files) not started. Step 4: lane t6 had not yet
exported `ProjectMemoryExtractionScheduler` and lane t7 had not yet `create_tool_executor`.
Coordinator's rule since this run: unwrap in groups, every edit sequence brace-balanced before
a build, `./x fmt-mine` after wrapping.

Next for a successor: (1) port usage_observability.rs `record_tool_usage_from_event` (part 5,
428 TS lines) or get R-T5-11 answered, then un-gate `append_event`; (2) on R-T5-16's answer
un-gate the getters' callers; (3) part 2 in bulk; (4) step 4 when t6 / t7 tops say so.

Older plan (first run): (1) when R-T5-1 items 1 to 5 land (or the files move to
t5/t6), write internal.rs (state struct, fields of internal.ts in order), agent_runtime.rs
(`AgentRuntime { internal: Mutex<AgentRuntimeInternal> }`, `lock()` with the re-entry
self-check, the constructor in the original's order), the three internal_*_methods.rs traits,
execution_state.rs, session_mode_port.rs, permission_grant_recovery.rs (a process-wide map
keyed by the runtime's address, as the original's WeakMap), runtime.rs; add
`PromptRuntimeCommand.attachments` and the four missing types.rs items; then part 2. (2)
Without R-T5-1, nothing else of part 1 can be written one to one.

### 2026-12-07, seventh run (BRIEF-4 items 1 and 2, coordinator's two small asks)

Checks at the end (ZC_LANE=t5): `./x mine -p zc-core` 0 diagnostics in lane t5, whole build 0
errors 0 warnings; `./x clippy-mine -p zc-core` no findings; `./x fmt-mine` applied;
`./x mine -p polybius` 0 errors 0 warnings; `./x test -p zc-core --lib -- runtime:: agent::`
232 passed, 0 failed. append_event COMPILES (list at top). TRAP: the Edit tool drops a trailing
space of `new_string` ("use " became "use", gluing `usecrate::`): never end a replacement in a
space. Next, in the coordinator's order (before item 4): the items lane t6's
`initialize_runtime_tooling` waits on: `resolve_runtime_embedded_search_enabled`,
`is_stale_branch_runtime_task_event`, `steering::steer_turn`,
`background_notifications::enqueue_background_task_notification`,
`background::stop_background_task`, `create_runtime_session_mode_port`,
`deps::get_current_trace_context` (`config::on_runtime::set_working_directory` and
`events::append_event` are done). Then the constructor: rewrite its call to
`crate::tool::executor::{create_tool_executor, ToolExecutorOptions}`; it stays gated WAITS ON
`impl ToolExecutor for ToolExecutorImpl` (tool/executor/impl_.rs) and
`initialize_runtime_tooling`. Then item 3 (owed tests), item 4, item 5.

### 2026-12-07, eighth run (BRIEF-5 items 1 and 2, R-T5-17)

Checks at the end (ZC_LANE=t5): `./x mine -p zc-core` 0 lane t5 diagnostics, whole build 0
errors 0 warnings; `./x clippy-mine -p zc-core` no findings; `./x fmt-mine` applied;
`./x mine -p polybius` 0 errors 0 warnings; `./x test -p zc-core --lib -- runtime:: agent::`
245 passed, 0 failed. Item 1: 5 of 7 compile (list at top); `resolve_runtime_embedded_search_enabled`
gated on R-T5-18 (lane t3), `enqueue_background_task_notification` gated on
runtime_command_queue.rs (turn loop) and residency.rs, `steer_turn` not written. Item 2: the
constructor's trait calls are free-function calls; besides t6's tooling (and t7's executor in
it) it still waits on four lane t5 callees (header of agent_runtime.rs). R-T5-17 applied.
TRAP: `ExecutionPermissionMode` has no `From` into `CollaborationMode`; session_mode_port.rs
converts through the shared string. TRAP: `TaskNotificationRuntimeCommand.origin_meta` is
zc-shared's `workflow_row_meta::BackgroundResultOriginMeta`, not the contracts' type of the same
name. Next: item 3 (`turn_model.rs` `persist_runtime_model_selection`, which also unblocks
`steer_turn`), then items 4 to 7.

### 2026-12-21, run 23 (R-T18-6, R-T18-7, R-T18-8, barrel)

| item | state | test | probe |
|---|---|---|---|
| 1 R-T18-6 Bash entry | done | `tool::handlers::bash::tests::bash_entry_asks_as_the_original_per_mode_and_command` | `lanes/t5/bash_permission_probe.ts` |
| 2 R-T18-7 switch | done but for the call runner | `runtime::methods::embedded_search_branch::tests::the_host_switch_offers_glob_and_grep_as_the_original_with_the_branch_off` | `lanes/t5/embedded_search_off_probe.ts` |
| 3 R-T18-8 resume | no defect found in zc-core; pinned | `runtime::methods::resume::reopen_tests::the_request_after_a_reopen_carries_turn_ones_listing_as_the_original` | `lanes/t5/reopen_fixture_probe.ts`, `lanes/t5/resume_probe.ts` |
| 4 barrel | 4 gates opened, 10 -> 6 | build | - |
| 5 other gates | not done | - | - |

- Item 1: `create_bash_tool_entry` sets `resolve_bash_permission_capability` and
  `resolve_bash_permission_rule_policy` (bash.ts lines 509, 510). Probe rows (15): build and edit
  ask 1 for `rm -f x.txt`, 0 for `echo hi`, `ls`, `cat notes.txt`, `git status`; guarded 0 for
  all. Port equal. Deviation: the test runs `resolve_tool_permission` on the entry (executor
  permission flow, PermissionService default, counting broker), not a whole runtime turn; the
  working directory is a real directory under `lanes/t5/scratch/` (a missing directory makes
  `git status` git-unsafe: asked 1, measured). `chat_runtime.rs` `complete_bash_entry` is now a
  no-op.
- Item 2: `AgentRuntimeConfig::embedded_search_branch_enabled: Option<bool>`; read in
  `resolve_runtime_embedded_search_enabled`; a child runtime (subagent.rs) inherits the parent's
  value; bootstrap passes it through unchanged by `..requested` in `resolve_app_runtime_config`
  (`ZCodeAppOptions::runtime_config`), no bootstrap edit needed. The other literals named in the
  brief already end in `..config` / `..Default::default()`. Probe and port equal: `None` 31 tools
  without Glob/Grep, Explore `(Tools: Read, Bash, WebFetch, WebSearch, TodoWrite)`; `Some(false)`
  33 tools with Glob, Grep, Explore `(Tools: Glob, Grep, Read, Bash, ...)`.
- Item 3: on the shared fixture (recording store, `resumeFromStore` on a second runtime) the
  original and the port send the same request 2: listing, `First prompt.`, `First answer.` x3
  (recording store keeps every savePart), `Second prompt.`. resume.rs is unchanged. Lane t18's
  scenario (run with --nocapture this run) prints B's request 2 without the listing, but its
  `conversation_of` filter drops system messages and the screen's model rule declares
  `supportsMidConversationSystem: true`, under which B sends the listing as `system:` (lane t18
  STATUS, compaction notes). Unverified: whether B's request 2 holds a `system: Available agent
  types` message. Request R-T5-REQ-23b below.
- Item 4: opened `submit_result`, `workflow_drafts`, `workflow_script_analysis`,
  `plugin_reference::index` (ported, names exist). Left: browser_client/index, repl/node_repl_session,
  workflow/definition, workflow/expert/expert, workflow/lifecycle, workflow/scheduler/scheduler
  (1-line skeletons).
- Rule slip: one in-place `perl -0pi` edit of bash.rs's new test (shell, not the Edit tool).

Requests
- R-T5-REQ-23a (owners of `tool/executor/impl_.rs`, `permission_rules_persistence.rs`,
  `runtime/helpers/runtime_tools.rs`, `runtime/helpers/project_memory_agent.rs`): a field
  `embedded_search_branch_enabled: Option<bool>` on `ToolExecutorOptions` and `ToolExecutorDeps`
  (types.rs is lane t5's; the literals are not), filled from `state.config` in runtime_tools.rs,
  so the call runner (call_runner.rs, the `None` near line 904) reads the host switch.
- R-T5-REQ-23b (lane t18): print the system messages of B's request 2 in
  `a_reopened_session_continues_on_the_runtime_as_on_path_a`; if the listing is there as
  `system:`, R-T18-8 is the model rule's mid-conversation system rendering, not resume.

### 2026-12-21, run 24 (R-T5-REQ-23a, turn_loop header, gates, bash test directory)

1. R-T5-REQ-23a: DONE. In the original, `nativeSearchEnhancementsEnabled` (a per-runtime value)
   sits on both executor options and deps and impl.ts copies it; `embedded_search_branch_enabled:
   Option<bool>` follows it (types.rs both structs; impl_.rs copies; runtime_tools.rs and
   project_memory_agent.rs fill it from the config; test literals None). call_runner.rs reads
   `deps.embedded_search_branch_enabled`. The decision only sets
   `context.embedded_search.enabled`, read by Bash's find/grep prelude; Glob and Grep do not read
   it. Probe `lanes/t5/embedded_search_off_probe.ts` (extended): capability with `false` =
   disabled_by_global_flag/false; the original's executor takes no switch, so the same `false`
   is reached by a registry without Bash (bash_unavailable), and a registry with Bash (true) is
   run too: Glob `src/a.rs\nsrc/b.rs` (numFiles 2) and Grep `Found 2 files\nnotes.txt\nsrc/a.rs`
   (numMatches 2) are identical in both. Test
   `tool::executor::impl_::tests::glob_and_grep_with_the_embedded_search_switch_off_equal_the_original`
   (Bash registered, `Some(false)`, fake port replaying the probe's searchFiles/searchText
   results): equal outputs and model contents; a recording entry sees `enabled == Some(false)`.
2. turn_loop.rs header: DONE (comment only; the four calls described as live).
3. Gates (lines with `cfg(any())`, doc mentions included): before agent_runtime.rs 5,
   off_peak/turn.rs 7, methods/config.rs 1, index.rs 6, helpers/runtime_tools.rs 1 (20); after
   agent_runtime.rs 5, index.rs 6 (11). Opened: runtime_tools.rs enqueue callback (the
   `originMeta` crosses zc-contracts -> zc-shared through its JSON form, same wire shape);
   off_peak/turn.rs `refresh_off_peak_turn_after_takeover` (now `Result<bool, RuntimeError>`
   because `create_turn_model` returns Result; no caller, R-T5-21); config.rs test
   `get_tools_fills_the_cache_and_invalidate_clears_it` (now passes). Left:
   agent_runtime.rs `close_browser_session` + 3 imports (WAITS ON dispose_node_repl_session,
   itself gated in node_repl.rs on the skeleton repl/node_repl_session.rs); index.rs 6 re-exports
   of 1-line skeletons (browser_client/index.rs, repl/node_repl_session.rs, workflow/{definition,
   expert/expert,lifecycle,scheduler/scheduler}.rs).
4. bash.rs test directory: DONE, `$CARGO_TARGET_DIR/zc-core-test-scratch/bash-permission/project`
   (fallback `<workspace>/target`); 15 rows unchanged, test passes.

Checks: zc-core 879 passed 0 failed; clippy-mine clean; fmt-mine clean; zc-bootstrap builds.
polybius runtime_loop: 21 passed, 1 failed (`always_allow_grants_the_whole_bash_tool_on_both_paths`,
path B asks twice); not investigated (lane t18's tree).
