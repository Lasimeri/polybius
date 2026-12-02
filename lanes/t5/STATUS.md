# Lane t5 status: the original's runtime object, ported one to one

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
| hooks/types.rs | done (types only, no test in the original) except `ConfiguredHookRunnerOptions`, kept in place inside `#[cfg(any())]`: waits on `WorkspaceHookRuntimeAdmissionPort` (hooks/workspace_hook_runtime_admission.rs, lane t7) and `WorkspaceHookBundleSnapshot` (zc-contracts hooks/workspace_hook_trust.rs, not ported) |
| model_selection.rs | done (1 test) |
| types.rs | done for every item whose types exist (3 tests); `unverified: 4 items wait on lane t3` (AgentRuntimeDeps, DrainedPendingInputDiagnostics, RunModelTextRequestOptions, ResumeSessionResult; section 5) |
| command_queue.rs | done (10 tests), whole file (`attachments` added 2026-12-02, second run) |
| deps.rs | done for every re-export whose source exists (2 tests); `unverified: re-exports of lane t3's unported files wait` (listed in its header) |
| internal.rs, internal_hook_methods.rs, execution_state.rs, session_mode_port.rs, permission_grant_recovery.rs, runtime.rs | written, not compiled (wrapped); each header names what it waits on (section 5, second-run list) |
| internal_methods.rs, internal_turn_methods.rs, agent_runtime.rs; the 4 missing items of types.rs; the missing re-exports of deps.rs | not written (next for a successor, section 7) |
| agent/file_part_hydration.rs | done (2 tests; probe `lanes/t5/file_part_probe.ts`) |
| agent/message_history.rs, loaded_skills.rs, runtime_input_presentation.rs, compact_session.rs, tool_search_hydration.rs, index.rs | written, not compiled (wrapped); each header names what it waits on (section 5, second-run list) |
| agent/session_history_hydrator.rs; tool/executor/types.rs, errors.rs, events.rs | not written (section 5, second-run list) |
| permission_full_access.rs, methods/*, off_peak/* | skeleton (parts 2 to 10) |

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

Next for a successor (second run), in this order: (1) write and leave wrapped:
internal_methods.rs (377 TS lines) and internal_turn_methods.rs (445) as traits,
agent_runtime.rs (743: `AgentRuntime { internal: Mutex<AgentRuntimeInternal> }`, `lock()` with
the re-entry self-check, the constructor in the order of section 1, `Drop` clearing
permission_grant_recovery), agent/session_history_hydrator.rs (598), tool/executor/types.rs
(254), errors.rs (117), events.rs (228), the 4 missing types.rs items and deps.rs re-exports.
(2) Whenever an item named in a `WAITS ON:` header lands, unwrap that file alone, bring it to
zero, pin its tests with a probe. (3) The construction test needs every item of section 5's
second-run table.

Older plan (first run): (1) when R-T5-1 items 1 to 5 land (or the files move to
t5/t6), write internal.rs (state struct, fields of internal.ts in order), agent_runtime.rs
(`AgentRuntime { internal: Mutex<AgentRuntimeInternal> }`, `lock()` with the re-entry
self-check, the constructor in the original's order), the three internal_*_methods.rs traits,
execution_state.rs, session_mode_port.rs, permission_grant_recovery.rs (a process-wide map
keyed by the runtime's address, as the original's WeakMap), runtime.rs; add
`PromptRuntimeCommand.attachments` and the four missing types.rs items; then part 2. (2)
Without R-T5-1, nothing else of part 1 can be written one to one.
