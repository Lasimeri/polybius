# Lane t5 requests (files lane t5 does not own)

## 2026-12-02 (first brief)

### R-T5-1 (coordinator; lane t3 owns the files) the substrate under the runtime struct

The runtime object of the original (agent-runtime.ts constructor, internal.ts fields) holds
values of types that live in files of lane t3 that are still one-line skeletons. Without them
`internal.rs`, `agent_runtime.rs`, `execution_state.rs`, `session_mode_port.rs`,
`permission_grant_recovery.rs`, `runtime.rs` and the three `internal_*_methods.rs` cannot be
written one to one (Rust needs the types to exist; writing them in lane t5 would duplicate
lane t3's files). Needed, in this order (TS lines in brackets), each ported one to one:

1. `agent/turn-state.ts` (266) -> `agent/turn_state.rs`: TurnState, TurnAttachment, ToolCall.
2. `tool/scheduler.ts` (245) -> `tool/scheduler.rs`: ToolScheduler, ToolSchedule, ToolDependency.
3. `tool/registry.ts` (147) -> `tool/registry.rs`: ToolRegistry, createToolRegistry.
4. `hooks/types.ts` (103) -> `hooks/types.rs`: HookRunner, HookRunResult.
5. `agent/message-history.ts` (731) -> `agent/message_history.rs`: MessageHistory,
   MessageHistoryImpl, RuntimeMessageEntry, countContextPrefixMessages.
6. `tool/executor/types.ts` (254) -> `tool/executor/types.rs`: ToolExecutor, ToolExecutorOptions;
   then `tool/executor/impl.ts` (191) with createToolExecutor and the executor files it calls.
7. `permission/broker.ts` (173), `memory/recall/index.ts` (41) + `types.ts` (35),
   `runtime-task/workflow-blocked-reminder.ts` (211), `hooks/workspace-hook-runtime-admission.ts`
   (330), `agent/session-history-hydrator.ts` (598), `agent/turn-machine.ts` (344),
   `subagent/persistent-memory.ts`, `hooks/index.ts` with its runners.

Items 1 to 5 (1,492 lines) unblock the struct's type; item 6 unblocks its construction.
Alternative that keeps three agents busy: move these files to lane t5 or t6.

### R-T5-2 (lane t4: `crates/zc-core/src/runtime/methods/config.rs`) one ActiveTurnKind

`ActiveTurnKind` and `ActiveTurnInfo` are items of `runtime/types.ts`; `methods/config.rs`
declares its own copies (lines 151 and 163). `runtime/types.rs` now declares them one to one
(same names, same fields, same serde). Please replace the copies in config.rs with
`use crate::runtime::types::{ActiveTurnInfo, ActiveTurnKind};` so that the crate has one of
each.

## 2026-12-02 (second brief)

R-T5-1 is answered (17 files moved to lane t5). What the remaining files need from other lanes
(full table in STATUS.md section 5, second-run list):

### R-T5-4 (lane t3) system reminders and the tool registry

1. `system_reminder/source.rs`: `SystemReminderSource` (the union of the prefix, persisted
   and per-request source lists), `SYSTEM_REMINDER_SOURCES`, `getSystemReminderDescriptor`,
   `wrapSystemReminderForSource`. agent/message_history.rs and
   agent/session_history_hydrator.rs need them.
2. `system_reminder/prompt_attachment.rs`: `buildPromptAttachmentReminderBodies`,
   `PromptAttachmentReminderInput` (agent/message_history.rs).
   The wrapped agent/message_history.rs codes against: `SystemReminderSource` as a `Copy`
   serde enum (variants `ContextPrefix`, `SkillsListing`, `TodoReminder`, `PromptAttachment`,
   ...), `SYSTEM_REMINDER_SOURCES` as an array of it, `PromptAttachmentReminderInput` with
   `Option` fields and `Default`, `PromptAttachmentReminderKind::{File, InlineText}`, and a
   conversion from the contracts' `AttachmentPreview` to its preview type. Lane t5 adapts to
   whatever lane t3 writes; these are the names PORTING.md predicts.
3. `tool/registry.rs`: `ToolRegistry`, `createToolRegistry` (tool/executor/types.rs and the
   runtime constructor).
4. `tool/types.rs`: `BackgroundTaskControlPort`, `ToolBatchEvent`, `ToolEntry`,
   `ToolResultSerialization` (tool/executor/types.rs, events.rs).
5. For the runtime constructor: `permission/broker.rs` (`createDenyPermissionBroker`),
   `memory/recall/*` (`MemoryRecallState`, `createMemoryRecallState`),
   `runtime_task/workflow_blocked_reminder.rs` (`WorkflowBlockedReminderClock`),
   `subagent/persistent_memory.rs` (`projectPersistentAgentMemoryTools`).

### R-T5-5 (lane t7) executor helpers first

`tool/executor/validation.rs` (`getInitialInputValidationModelContent`, for errors.rs),
`tool/executor/utils.rs` (`summarizeInput`, for events.rs),
`hooks/workspace_hook_runtime_admission.rs` (`WorkspaceHookRuntimeAdmissionPort`, for
hooks/types.rs), then `tool/executor/impl_.rs` (`createToolExecutor`, for the constructor).

### R-T5-6 (lane t2) tool search history

`tool/search/history.rs`: `compactDiscoveryMetadata` (agent/tool_search_hydration.rs).

### R-T5-7 (coordinator) unported contracts item

`zc-contracts` `hooks/workspace_hook_trust.rs`: `WorkspaceHookBundleSnapshot`
(hooks/types.rs `ConfiguredHookRunnerOptions`). Also `errors/error_payload.rs`
(`projectExecutionErrorPayload`, for tool/executor/errors.rs) is a skeleton; its owner is not
lane t5.

### R-T5-3 (coordinator, for part 5) an integration test file

Part 5 (one turn running end to end) needs `crates/zc-core/tests/runtime_turn.rs` (a scripted
model through the contracts' model port, scratch stores). Please create it empty when part 5
starts.

## 2026-12-02 (third run)

### R-T5-8 (owner of `crates/zc-core/src/tool/types.rs`, lane t8) `ToolExecutionError` key order

`createErrorResult` (tool/executor/errors.ts) builds the error as `{ type, message, code?,
detail?, reasonSource?, stack }`; the Rust struct declares `code, detail, type, message,
reason_source`, so a serialized `tool_call_error` payload (and any persisted tool error)
prints its keys in another order than the original. Please declare the fields in the
original's order (`type_`, `message`, `code`, `detail`, `reason_source`). The test in
tool/executor/events.rs compares that payload by value until then.

### R-T5-9 (lanes t6, t7, t8) what the runtime constructor calls (agent_runtime.rs, wrapped)

The constructor is written against these signatures; please keep them or tell lane t5:
- lane t6 `runtime/helpers/runtime_tools.rs`: `initialize_runtime_tooling(runtime:
  &Arc<AgentRuntime>, deps: &AgentRuntimeDeps, session_id: &SessionId) -> RuntimeTooling` with
  `hook_runner: Option<Arc<dyn HookRunner>>`, `executor: Arc<dyn ToolExecutor>` (the original
  reads `config`, `logger`, `registry`, `rootTraceContext`, `skillPort`, `subagentPort`,
  `workingDirectory` and calls `appendEvent`; lock per stretch).
- lane t8 `memory/recall/index.rs`: `create_memory_recall_state() -> MemoryRecallState`;
  `subagent/persistent_memory.rs`: `project_persistent_agent_memory_tools(snapshot:
  AgentDefinitionsSnapshot, memory: Option<&MemoryRuntimeConfig>) -> AgentDefinitionsSnapshot`;
  `runtime_task/workflow_blocked_reminder.rs`: `WorkflowBlockedReminderClock` with `stop(&self)`.
- `BrowserControlPort::close_session` answering `Option<Result<..>>` (`None`: the optional
  method is absent), and `tool/handlers/node_repl.rs` `dispose_node_repl_session(&str)`.

## 2026-12-02 (fourth run, part 2)

### R-T5-10 (lane t3: `runtime/helpers/runtime_reminders.rs`) the synthetic source metadata

`runtimeMetadataForSyntheticUserMessageSource(source)` (runtime-reminders.ts line 109) is not
ported; its header says nothing had a synthetic user message yet. agent/message_history.rs now
exists with `system_reminder_runtime_metadata`, `legacy_synthetic_runtime_metadata`,
`todo_reminder_runtime_metadata`. Please add
`runtime_metadata_for_synthetic_user_message_source(SyntheticUserMessageSource) ->
RuntimeMessageMetadata`. Its 14 expected values (one per source) are printed by
`lanes/t5/part2_probe.ts` (rows `notice part <source>`). Lane t5's
methods/synthetic_notice_metadata.rs `build_synthetic_user_notice_part_metadata` and
methods/message_persistence.rs wait on it.

### R-T5-11 (lane t2: `runtime/methods/workspace_checkpoint_persistence.rs`) the two writers

`persistWorkspaceCheckpointEntry(runtime, event, traceContext)` and
`persistWorkspaceFileRewindEntry(runtime, event, traceContext)` are not ported (the header says
the screen's store builds the entry itself). The runtime's `appendEvent` (methods/events.rs,
wrapped) calls both for every `checkpoint_created` / `rewind_triggered` event. Lane t5 codes
against `persist_workspace_checkpoint_entry(runtime: &AgentRuntime, event: &SessionEvent,
trace_context: &TraceContext) -> Result<(), RuntimeError>` and the same for
`persist_workspace_file_rewind_entry`; they can be written once `AgentRuntime` compiles (or
over a narrow host trait, as lane t2's other files do).

### R-T5-12 CLOSED (eleventh run, 2026-12-08): the three builder files moved to lane t5, the four pieces compile (STATUS.md, ELEVENTH RUN); point 4 landed with lane t8. Original text kept below.

### R-T5-12 (lane t3: `context/builder.rs`, `context/types.rs`, `subagent/context_builder.rs`, `memory/directory.rs`) what `createContextBuilderFromSnapshot` needs

1. One type for the original's `ContextBuilder` interface: `createContextBuilderFromSnapshot`
   returns either `createSubagentContextBuilder(..)` or `createContextBuilder(..)`, and the
   runtime keeps the result in `contextBuilder` (internal.rs: `Option<ContextBuilder>`). Today
   these are two structs. A `From<SubagentContextBuilder> for ContextBuilder`, an enum, or a
   trait would do; lane t5 writes `.into()` at that call.
2. `ContextBuilder::set_tool_registry(&mut self, Arc<dyn ToolRegistry>)` (`setToolRegistry`).
3. `ContextBuilderConfig` fields `agent_profiles` (`config.subagents?.profiles`) and `compact`.
4. `memory/directory.rs` `ensure_memory_directory_exists(fs: &dyn FileSystemPort, root: &str,
   trace: &TraceContext, logger: Option<&dyn Logger>) -> Result<(), RuntimeError-compatible>`
   (skeleton today).
Also `tool/handlers/index.rs` `is_dynamic_workflow_tool_name(&str) -> bool` (skeleton today;
methods/dynamic_workflow_activation.rs waits on it) and
`runtime_task/workflow_notification_copy.rs` `format_workflow_blocked_notification`
(methods/dynamic_workflow_blocked_reminder.rs waits on it).

### R-T5-13 (lane t2: `mcp/index.rs`) `registerMcpTools` with the registry

The runtime registers MCP tools into its `ToolRegistry` (tool/registry.rs, lane t8, done):
`registerMcpTools(registry, mcpPort, descriptors, { allowedTools, disallowedTools,
officialCuaServerNames, pluginIdByServerName })` returning the registered names. mcp/index.rs
has `mcp_tool_entries` without the registry and without the two last options. Lane t5's
methods/mcp.rs (wrapped) codes against `register_mcp_tools(registry: &dyn ToolRegistry, port:
&Arc<dyn McpPort>, descriptors: &[McpToolDescriptor], options: RegisterMcpToolsOptions) ->
Vec<String>` with `official_cua_server_names: BTreeSet<String>` and `plugin_id_by_server_name:
BTreeMap<String, String>` in the options.

### R-T5-14 (lane t8: `runtime_task/workflow_blocked_reminder.rs`) the clock's constructor

OBSOLETE (same run): lane t8 delivered the clock; lane t5's wrapped
methods/dynamic_workflow_blocked_reminder.rs now uses `WorkflowBlockedReminderHost` and
`WorkflowBlockedReminderClock::new(host, None, clock)`. The text below is kept as written.

methods/dynamic_workflow_blocked_reminder.rs (wrapped) codes against
`WorkflowBlockedReminderClock::new(WorkflowBlockedReminderClockOptions { is_idle, live_run_ids,
on_read_error, read_open, remind })` with boxed closures (`is_idle: Box<dyn Fn() -> bool>`,
`live_run_ids: Box<dyn Fn() -> Vec<String>>`, `on_read_error: Box<dyn Fn(&str, &RuntimeError)>`,
`read_open: Box<dyn Fn(&str) -> Result<Option<WorkflowOpenDecisions>, RuntimeError>>`, `remind:
Box<dyn Fn(WorkflowBlockedReminder)>`, all `Send + Sync`), `WorkflowBlockedReminder { run_id,
open, now, ordinal, total }`, `WorkflowOpenDecisions { questions, holes, draft_path }`, and the
methods `session_busy`, `user_spoke`, `open_set_changed(&str)`, `stop` on `&self`. Lane t5 adapts
to whatever lane t8 writes; these are the shapes the call sites need.

## 2026-12-07 (fifth run)

### R-T5-15 (coordinator) how a method file calls another runtime method

`&AgentRuntime` is a real type since this run, but `AgentRuntime` implements none of the three
method traits (internal_methods.rs, internal_turn_methods.rs, internal_hook_methods.rs): their
`impl` (methods/index.rs, part 10) compiles only once all ~174 methods have bodies. Every method
file calls other runtime methods through those traits, so step 3 of
lanes/RUNTIME-CYCLE-2026-12-07.md stops at the functions that use `lock()` only (lanes t6 and t7
meet the same wall in any helper that calls `runtime.append_event(..)` etc.). Decide one:
(a) keep trait calls; the method files unwrap in part 10 together with methods/index.rs (part 2
stays unverified until then); (b) a method file calls the callee file's free function directly
(`crate::runtime::methods::events::append_event(runtime, ..)`); files unwrap as soon as their
callees compile; methods/index.rs only routes the public surface. (b) loses the original's late
binding through `this` (the original's tests patch methods on the instance); no test of lane t5
depends on that so far. Lane t5 recommends (b). Details: lanes/t5/STATUS.md section 7, fifth
run.

### R-T5-16 (coordinator / lane t4: `runtime/methods/config.rs`) the getters over `&AgentRuntime`

Under the ruling on R-T5-15 a runtime method file calls the callee's free function with
`runtime: &AgentRuntime`. methods/config.rs (lane t4) is written over its own host traits and
types (`RuntimeConfigFields`, `RuntimeToolsHost`, `ConfigUpdateHost`), not over the runtime:
`get_plan_enabled(config: &RuntimeConfigFields)` takes a type that is not
`AgentRuntimeInternal::config` (`AgentRuntimeConfig`); `get_tools<H: RuntimeToolsHost>` needs a
host impl for `AgentRuntime` that nobody writes; `getSessionModelSelection` /
`setSessionModelSelection` (config.ts lines 96 to 110) are not in config.rs at all. Needed, in
config.rs or by a decision that moves these functions to lane t5: `get_session_model_selection(
runtime: &AgentRuntime) -> Option<ModelSelection>`, `get_plan_enabled(runtime: &AgentRuntime) ->
bool`, `get_tools(runtime: &AgentRuntime, model: Option<&Arc<dyn Model>>) ->
Vec<ModelToolContract>` (signatures of the trait `AgentRuntimeCoreMethods`). Gated in place on
this (WAITS ON lines): events.rs `persist_session`; message_persistence.rs `persist_user_prompt`,
`persist_synthetic_user_notice_for_session`, `persist_assistant_message`.
ANSWERED by ownership (BRIEF-4); the getters exist since the seventh run in
`methods::config::on_runtime` (same names as the screen's cores, hence the inner module).

## R-T5-17 (2026-12-07, seventh run): reach the usage store from the session store (contracts)

`usageStoreFor(runtime)` (methods/usage-observability.ts) duck-types `runtime.sessionStore` as a
`UsageStorePort` (`recordModelUsage && upsertTurnUsage && upsertToolUsage && pruneUsage`). In
`zc-contracts::interfaces::session_store_port` the two are separate traits and a
`dyn SessionStorePort` cannot reach the second one, so the runtime writes no usage fact today
(`usage_store_for` answers "absent" for every store). Asked of the contracts owner: a default
method on `SessionStorePort`, `fn as_usage_store(&self) -> Option<&dyn UsageStorePort> { None }`,
overridden by `SqliteSessionStore` (zc-adapters) to `Some(self)`. Then lane t5 changes one line of
`usage_store_for`. Nothing else is gated on it.

ANSWERED (coordinator, commit ce85771; applied in the eighth run): `usage_store_for` asks
`SessionStorePort::as_usage_store`. Test `a_tool_usage_record_reaches_only_a_usage_store`
(both cases, pinned by `lanes/t5/usage_store_probe.ts`) is written beside the code, gated,
WAITS ON `AgentRuntime::new`.

## R-T5-18 (2026-12-07, eighth run): `embedded_search/capability.rs` (lane t3; also listed for t1)

`resolveRuntimeEmbeddedSearchEnabled` (methods/embedded-search-branch.ts), one of the seven
functions lane t6's `initialize_runtime_tooling` calls, needs
`crate::embedded_search::capability::{resolve_embedded_search_branch_capability,
ResolveEmbeddedSearchBranchCapabilityInput { bash_available: bool,
embedded_search_branch_enabled: Option<bool> }}` returning a decision with
`use_embedded_search_branch: bool` (port of `embedded-search/capability.ts`, 54 lines). The
file is a one-line skeleton. Lane t5's three functions of embedded_search_branch.rs are written
and gated in place on it.

DONE (lane t7, commit 02b4049); all three functions compile since lane t5's ninth run.

## R-T5-19 (2026-12-08, ninth run): `tool/search/exposure.rs` (lane t8; also listed for t1)

`getTools` (methods/config.ts) calls `resolveToolSearchMode(model, this.config.toolSearch?.mode)`
of `tool/search/exposure.ts` (lines 23-40). The Rust file is a one-line skeleton. Asked:
`crate::tool::search::exposure::resolve_tool_search_mode(model: &dyn Model, mode:
Option<ToolSearchMode>) -> Result<ResolvedToolSearchMode, E>` with `ResolvedToolSearchMode`
having `as_str()` (`"off" | "local" | "native"`) and `E: Display` carrying the thrown message.
Lane t5's `config::on_runtime::get_tools` is written and gated in place on it; through it
`persist_user_prompt`, `persist_synthetic_user_notice(_for_session)` (message_persistence.rs)
and, through those, every caller of the user prompt path wait too.

## R-T5-20 (2026-12-08, ninth run): `runtime_task/workflow_notification_copy.rs` (lane t8)

The constructor's callee `create_workflow_blocked_reminder` (methods/dynamic_workflow_blocked_
reminder.rs) needs `crate::runtime_task::workflow_notification_copy::{
format_workflow_blocked_notification(input: FormatWorkflowBlockedNotificationInput) -> String,
FormatWorkflowBlockedNotificationInput { run_label: String, run_id: String, ordinal, total,
now: f64, questions, holes, draft_path }}` (port of `formatWorkflowBlockedNotification`,
workflow-notification-copy.ts line 291; field types as `WorkflowBlockedReminder` /
`WorkflowOpenDecisions` of runtime_task/workflow_blocked_reminder.rs carry them). The file is a
one-line skeleton (first asked in R-T5-12 of lane t3, before the file moved to lane t8). Also
asked of lane t8 in R-T5-12 point 4: `crate::memory::directory::ensure_memory_directory_exists`
(memory/directory.rs, skeleton), for `context::load_project_memory_root`.

## R-T5-21 (2026-12-08, thirteenth run): ruling wanted, off-peak `createBinding` (coordinator)

BRIEF-10 item 2 asks for `OffPeakRuntimeExecution.authority` "as the original has it" so that
`retain_title_model_context` un-gates. PORTING section 7 rules off-peak (a Z.ai account
feature) "no behaviour; types kept as plain data", and lifecycle.rs / runtime.rs /
model_binding.rs follow it: no lifecycle transition is ported and nothing ever constructs an
`OffPeakRuntimeExecution` (`get_off_peak_execution` always answers `None`). Done: the field
exists, typed `off_peak::model_binding::OffPeakTicketAuthority` (plain data: ticket id,
provider id, provider error code). Not done: `createBinding` (and `replaceTicket`): every line
runs a lifecycle transition (`retainIdleModelRound`, `waitForTicket`, `ticketExpired`) or a
dynamic credential, and the binding wraps the model in a ticket-retrying `generateText` /
`streamText`. Writing it means porting lifecycle.ts (242 lines) and model-binding.ts behaviour,
against section 7; a body without them is a stand-in. Ruling wanted: (a) port the off-peak
behaviour (lifecycle.ts + createBinding) after all, or (b) allow `retain_title_model_context`
to drop the off-peak branch as unreachable under section 7 (it is dead: the execution is always
`None`), which un-gates it, `generate_title_candidate`, the three `maybe_start_*` and
`maybe_start_goal_summary_title_generation` at once.
