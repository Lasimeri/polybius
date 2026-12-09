# Lane t6 status: the runtime's helpers, ported one to one

## RUN 7 (BRIEF-6, 2026-12-08): COMPILE NOW (lanes t5, t11: un-gate from this list)

Last checks: `ZC_LANE=t6 ./x mine -p zc-core` 0 diagnostics in lane t6's files (whole build 45 errors, all in other lanes' files: turn.rs, subagent.rs, types.rs, goal_state_reminder.rs, tool/search/exposure.rs); clippy-mine 0; fmt-mine applied. The lane test run could not build (the shared lib-test target fails in those files); `plugin_reference::` 5 passed, 0 failed, 714 filtered out earlier in this run when the tree built. FOR THE CALLER OF `turn_errors::create_turn_failure_error` (a lib-test diagnostic points at it): its second parameter is `Option<&CancelToken>`, the caller passes `&CancelToken`.

- ITEM 4: `turn_errors::error_record` carries `context` of a non-core thrown error (`ThrownError.context`) as the original reads `error.context`; the core path already did. Test `records_the_context_of_a_thrown_value_like_the_original`, probe `lanes/t6/run7_error_record_probe.ts` (with / without / CoreError with its own context). Not run (tree did not build).
- ITEM 5: R-T10-9 DONE: `conversation::ConversationMessageView` (trait: `message_role()`, `message_content()`), implemented for `zc_contracts::model::index::ModelInputMessage` and `crate::agent::message_history::ModelInputMessage`; `is_meta_user_context_message<M: ConversationMessageView>(&M) -> bool` and `steering::find_latest_user_message_from_end<M: ConversationMessageView>(&[M]) -> Option<usize>`. FOR LANE t11/t5: `methods/context_usage.rs`'s private `contract_message` copy can go. NOT DONE: the gated tests of `gen_ui_output` and `permission_grant_resume` (context budget).

- ITEM 1: `crate::plugin_reference` WHOLE MODULE compiles, no gate (barrel `index.rs` = the original's index.ts; reachable as `crate::plugin_reference::..`):
  - `extract_plugin_references(input: &str) -> ExtractPluginReferencesResult { references: Vec<String>, truncated_count: usize, invalid_count: usize }`
  - `is_valid_plugin_stable_id(candidate: &str) -> bool`, `MAX_PLUGIN_REFERENCES_PER_TURN: usize = 8`
  - `build_plugin_reference_reminder_body(input: BuildPluginReferenceReminderInput<'_>) -> BuildPluginReferenceReminderResult { body: Option<String>, diagnostics: PluginReferenceReminderDiagnostics }`
  - `BuildPluginReferenceReminderInput<'a> { references: &'a [String], catalog: Option<&'a PluginReferenceCatalog>, live_skills: &'a [LivePluginSkill], live_mcp_servers: &'a [LivePluginMcpServer], live_subagents: Option<&'a [LivePluginSubagent]> }`
  - FOR LANE t5 (methods/plugin_reference.rs, gated `mod waiting`): the struct is named as the original, `BuildPluginReferenceReminderInput` (not `...BodyInput`), and `live_subagents` is `Option<..>` (the original's `liveSubagents?`): pass `Some(&live_subagents)`. Field names and `LivePlugin{Skill,McpServer,Subagent}` field names/types match your literals (`provider_visible_tool_count: i64`). `diagnostics.skipped` is `Vec<PluginReferenceSkipped { plugin_id, reason }>` and Serialize (camelCase, reasons snake_case) so `json!` takes it as the original logs it.
  - `build_plugin_reference_catalog(plugins: &[PluginMetadata]) -> PluginReferenceCatalog`, `find_plugin_reference_catalog_entry<'a>(catalog: Option<&'a PluginReferenceCatalog>, plugin_id: &str) -> Option<&'a PluginReferenceCatalogEntry>`
  - Tests: 5 (references 2, reminder 2, catalog 1), probe `lanes/t6/run7_plugin_reference_probe.ts`. Not exercised: the 8 KiB tail-pop path (the probe's byte case stays at 4519 bytes under the 32-skill budget).
- ITEM 2: `crate::runtime::helpers::runtime_tools::initialize_runtime_tooling(runtime: &Arc<AgentRuntime>, deps: &AgentRuntimeDeps, session_id: &SessionId) -> RuntimeTooling` COMPILES (the whole file, no function gate; FOR LANE t5: `AgentRuntime::new` line ~462 calls it as it stands). Private helpers compile with it: `register_runtime_built_in_tools`, `create_runtime_hook_runner`, `create_runtime_tool_executor`, `resolve_runtime_browser_use_enabled`, `should_enqueue_runtime_background_task_notification(runtime, &BackgroundTaskNotificationPolicyInput)`, the adapter `RuntimeBackgroundTaskControl` (impl `tool::types::BackgroundTaskControlPort` over `methods::background::stop_background_task`).
  - STATEMENT GATES left between it and the original (R-T10-12): ONE. `create_runtime_tool_executor`: `enqueue_background_task_notification` WAITS ON `crate::runtime::methods::background_notifications::enqueue_background_task_notification` (gated in lane t5 on `residency::track_residency_blocking_work`); while absent the option is `None` (no notification queued for a finished background task). Expected `enqueue_runtime_command` is NOT reached by this file.
- ITEM 3: `crate::runtime::helpers::project_memory_dream` WHOLE FILE compiles, the four R-T8-11 corrections applied (`read_dream_last_consolidated_at` -> `i64`, `AcquireDreamLockInput { now_ms: Some(now_ms), pid: None }`, `abort_signal: None`, `collect_dream_touched_paths` gets a `&ModelToolCall`). FOR LANE t11 (turn loop statement gate): `project_memory_dream::consume_pending_project_memory_update(runtime: &AgentRuntime) -> Option<RuntimeAttachmentEntry>` compiles: un-gate. Also `run_project_memory_dream(runtime: &AgentRuntime, trace_context: &TraceContext) -> Result<(), RuntimeError>` (no caller: the product does not trigger it). Telemetry wrapper not ported (PORTING.md section 7).
  - ITEM 2 deviations: `include_send_message = subagent_port.is_some()` (REQUEST R-T6-30 to the contracts owner: `SubagentPort::supports_send_message(&self) -> bool`, default false, so `runtime.subagentPort?.sendMessage !== undefined` is observable); mailbox hooks are registered only on the in-memory runner this file creates, not on a configured runner (REQUEST R-T6-31 to the hooks owner: `create_configured_hook_runner` returning `Option<Arc<InMemoryHookRunner>>`, or `HookRunner::register` with a default no-op); `agent_telemetry*: None` (PORTING.md section 7).

## RUN 6 (BRIEF-5, 2026-12-08): COMPILE NOW (lanes t5, t13, t11: un-gate from this list)

Last checks: `ZC_LANE=t6 ./x test -p zc-core --lib -- runtime:: mcp:: plugin_reference::` 248 passed, 0 failed, 463 filtered out; zc-core and polybius 0 errors 0 warnings; clippy-mine 0; fmt-mine applied.

- ITEM 1: `crate::runtime::helpers::runtime_provider_request_messages::prepare_runtime_provider_request(runtime: &RuntimeProviderRequestHost, input: PrepareRuntimeProviderRequestInput<'_>) -> Result<PreparedRuntimeProviderRequest, RuntimeError>`
  - `PrepareRuntimeProviderRequestInput<'a> { model: &'a dyn Model, tools: &'a [ModelToolContract], registry: Option<&'a dyn ToolRegistry>, entries: &'a [RuntimeMessageEntry], prompt: Option<String>, apply_cache_control: Option<bool>, skip_cache_write: Option<bool> }` (no Default: name every field)
  - `PreparedRuntimeProviderRequest { request: PreparedRuntimeProviderRequestBody { messages: Vec<ModelInputMessage>, tools: Vec<ModelToolContract>, tool_search_enabled: bool }, projection: ProviderRequestMessageProjectionResult, entries: Vec<RuntimeMessageEntry>, loaded_tool_call_ids: BTreeSet<String>, tool_search: ToolSearchExecutionContext, reason: ToolExposureReason }`
  - The first argument is the host struct (`RuntimeProviderRequestHost { mid_conversation_system, tool_search }`), as `build_runtime_provider_request_messages` already takes: FOR LANE t5, compact_active.rs line ~1063 passes `runtime`; build the host as compact.rs does (`&provider_request_host(runtime)`). turn_loop.rs (lane t11) passes `apply_cache_control: true` (it is `Option<bool>`) and omits `prompt`/`skip_cache_write`.
  - `loadedToolCallIds` is a `BTreeSet` (the projection and both callers take `&BTreeSet`); the exposure's `ToolSearchModeError` maps to `RuntimeError::new(message)`.
  - Test `prepares_one_tool_search_decision_like_the_original`, probe `lanes/t6/run6_probe.ts`.
- ITEM 2: `crate::runtime::helpers::project_memory_recall` WHOLE FILE compiles (no gate left):
  - `reset_project_memory_recall(runtime: &AgentRuntime)`, `dispose_project_memory_recall_prefetch(runtime: &AgentRuntime)`, `invalidate_project_memory_recall_paths(runtime: &AgentRuntime, paths: &[String])`
  - `start_project_memory_recall_prefetch(runtime: &AgentRuntime, input: StartProjectMemoryRecallPrefetchInput, retrieval_branch: ProjectMemoryRetrievalBranch)` with `StartProjectMemoryRecallPrefetchInput { model: Arc<dyn Model>, trace_context: TraceContext, turn_abort_signal: CancelToken }` (FOR LANE t11: turn.rs line ~1531 passes `Some(..)`; the original's signal is required: pass the token)
  - `consume_settled_project_memory_recall(runtime: &AgentRuntime, retrieval_branch: ProjectMemoryRetrievalBranch) -> Option<RuntimeMessageEntry>`
- ITEM 2: `crate::runtime::helpers::project_memory_extraction` WHOLE FILE compiles:
  - `schedule_project_memory_extraction(runtime: &AgentRuntime, input: ScheduleProjectMemoryExtractionInput { model: Arc<dyn Model>, trace_context: TraceContext }) -> Result<(), RuntimeError>` (FOR LANE t11: turn.rs ~1759 must take the `Result`: the original throws out of the capture synchronously)
  - `is_project_memory_enabled(runtime: &AgentRuntime) -> bool`, `drain_memory_extractions(runtime: &AgentRuntime, timeout_ms: Option<u64>)` (`None` = the original's `null`; default `EXTRACTION_DRAIN_TIMEOUT_MS`)
- ITEM 2: `crate::runtime::helpers::project_memory_agent` WHOLE FILE compiles:
  - `capture_project_memory_agent_context(runtime: &AgentRuntime, input: CaptureProjectMemoryAgentContextInput { memory_root: String, model: Option<Arc<dyn Model>>, operation: ModelApiOperation, trace_context: TraceContext }) -> Result<ProjectMemoryAgentContext, RuntimeError>`
  - `prepare_project_memory_agent_request(context: &ProjectMemoryAgentContext, prompt: &str) -> Result<ModelRequest, RuntimeError>`
  - `create_project_memory_agent_tool_executor(runtime: &AgentRuntime, context: &ProjectMemoryAgentContext) -> Arc<dyn ToolExecutor>`
- ITEM 3: `crate::mcp::index::register_mcp_tools(registry: &dyn ToolRegistry, mcp_port: &Arc<dyn McpPort>, descriptors: &[McpToolDescriptor], options: crate::mcp::index::on_registry::RegisterMcpToolsOptions) -> Vec<String>`
  - `on_registry::RegisterMcpToolsOptions { allowed_tools: Option<Vec<String>>, disallowed_tools: Option<Vec<String>>, official_cua_server_names: Option<BTreeSet<String>>, plugin_id_by_server_name: Option<BTreeMap<String, String>> }` (Default). FOR LANE t5: methods/mcp.rs imports `crate::mcp::index::RegisterMcpToolsOptions`, which is the SCREEN's two-field struct (kept unchanged by rule); import `crate::mcp::index::on_registry::RegisterMcpToolsOptions` and wrap the two computed values in `Some(..)`. The inner module is `on_registry`, not `on_runtime`: the crate barrel globs `mcp::index::*` beside `subagent::index::*`, which holds an `on_runtime` (an ambiguous-glob error).
  - also `on_registry::{to_registered_mcp_tool_name, create_mcp_tool_entry(name, descriptor, port, clock, official_cua_authority_verified, plugin_id), official_cua_provider_spelling_aliases}`.
  - ITEM 3: `crate::mcp::app_tools` WHOLE FILE compiles: `create_mcp_app_provided_tool_entry(definition: McpAppProvidedToolDefinition, execute: McpAppProvidedToolExecutor) -> ToolEntry`, `MCP_APP_PROVIDED_TOOL_ENTRY_TIMEOUT_MS: u64 = 40000`, `McpAppProvidedToolExecutor = Arc<dyn Fn(McpAppProvidedToolCall<'_>, &CancelToken) -> Result<McpToolCallResult, ToolError> + Send + Sync>`; test `builds_the_entry_like_the_original`, probe `lanes/t6/run6_app_tools_probe.ts`. (The original's index.ts re-exports it; mod.rs is generated and globs only index.rs: reach it as `crate::mcp::app_tools::..`.)
  - Test `registers_like_the_original_register_mcp_tools`, probe `lanes/t6/run6_mcp_probe.ts`.
- NOT DONE THIS RUN (context budget): item 4 (`crate::plugin_reference`, four skeletons, 497 original lines), item 5 (`error_record` context), item 6 (`initialize_runtime_tooling`), item 7 (`project_memory_dream` with R-T8-11's four corrections, tests for gen_ui_output / permission_grant_resume, R-T10-9). The screen's `mcp_tool_entries` now calls the shared filter loop; its behaviour and its tests are unchanged (polybius 0 errors).

## RUN 5 (2026-12-07): file table (overrides every table below)

Probe: `lanes/t6/run5_probe.ts` (from `lanes/t6/scratch`).

| file | state |
|---|---|
| conversation.rs | done (3 tests, probe rows `conv`) |
| media_budget.rs | done (2 tests, probe rows `budget`) |
| media_observability.rs | done (2 tests, probe rows `obs`; module-private functions cut from the original as in run3_probe.ts) |
| provider_entry_origins.rs | done (no test of its own: exercised by provider_request_messages' 2 tests) |
| provider_mid_conversation_system.rs | done (no test of its own: exercised by provider_request_messages' 2 tests) |
| provider_request_messages.rs | done (2 tests, probe rows `provider`: 4 option sets x messages, sources, diagnostics) |
| runtime_provider_request_messages.rs | done except gated items: `prepare_runtime_provider_request` WAITS ON `crate::tool::search::exposure::build_tool_exposure` (R-T6-4); `build_runtime_provider_request_messages` compiles (no test: one-line pass-through needing a `Model`) |
| turn_errors.rs | done (3 tests, rows `te`); `CancelReason::Fault` and `ThrownError.turn_fault` both landed, nothing gated; `append_turn_outcome_event` compiles (calls `events::append_event`) |
| gen_ui_output.rs | done (unwrapped; takes `&AgentRuntime`, state read under the lock, I/O after release; no test: no runtime constructible before step 4) |
| permission_grant_resume.rs | done (unwrapped; same pattern; no test, same reason) |
| streaming_tool_ledger.rs | done: emitters and `get_ledger_tool_metadata` un-gated (`entry.permission` = `entry.declaration.permission`) |
| index.rs | done: every barrel entry of the original (added conversation, media_budget, media_observability, permission_broker, provider_request_messages, runtime_provider_request_messages, turn_errors) |
| runtime_tools.rs, project_memory_agent.rs | imports corrected to `crate::tool::executor::{ToolExecutorOptions, create_tool_executor}` (still gated: the remaining item is lane t7's `impl ToolExecutor for ToolExecutorImpl`) |

Last checks (end of run 5): `./x mine -p zc-core` 0 lane t6 diagnostics, whole build 0 errors
0 warnings; `./x clippy-mine -p zc-core` 0; `./x test -p zc-core --lib runtime::helpers::` 135
passed, 0 failed, 484 filtered out.

Not done this run (step 4 remainder): the other callees of `initialize_runtime_tooling` and the
gated project memory functions were not re-examined.

Design decisions this run:
- Entry identity in the provider projection: `ProviderEntryOrigins` hands out an `EntryKey` per
  projected entry (`ProjectedRuntimeMessageEntry { key, entry, mid_system_projection }`), in
  place of the original's WeakMap on object identity.
- The provider messages are the contracts' `ModelInputMessage` (render turns the history's
  `modelCallWrapper` back into the tool name, exactly that type's shape).
- turn_errors: the private `error_record` projects `RuntimeError` / `CoreError` to the JSON
  record the original reads by property access (R-T6-3 point 3: move to runtime/types.rs when a
  second user appears). A non-Fault cancel reason reads as the default AbortError
  (`name AbortError`, `message "The operation was aborted."`, `code 20`, pinned by the probe).
  No `stack` in the TurnError payload.

Facts found this run: `tool/search/exposure.rs` is still a one-line skeleton (the brief said
it compiles), so `prepare_runtime_provider_request` is gated in place WAITING ON
`crate::tool::search::exposure::build_tool_exposure`.

## RUN 4 TOP (2026-12-07): `ProjectMemoryExtractionScheduler` COMPILES

- `crate::runtime::helpers::project_memory_extraction::ProjectMemoryExtractionScheduler`
  = `crate::memory::extraction::MemoryExtractionScheduler<ProjectMemoryExtractionSnapshot>`
  (lane t5: the field `memory_extraction_scheduler: Option<ProjectMemoryExtractionScheduler>`
  can be un-gated).
- `crate::runtime::helpers::project_memory_extraction::ProjectMemoryExtractionSnapshot
  { extraction: MemoryExtractionSnapshot, context: ProjectMemoryAgentContext }` (`Clone`),
  `ProjectMemoryExtractionSnapshot::new(context, boundary_message_id, durable_messages)` fills
  the three paths of `extraction` from `context` (lane t8's point 1);
  `impl MemoryExtractionSnapshotSource` (point 2); the gated execute takes
  `MemoryExtractionExecutionInput<ProjectMemoryExtractionSnapshot>` (point 3).
- Check: `./x mine -p zc-core` 0 lane t6 diagnostics, whole build 0 errors 0 warnings;
  clippy-mine 0; fmt applied.

## RUN 4: `initialize_runtime_tooling` does NOT compile yet (step 2)

`crate::runtime::helpers::runtime_tools::initialize_runtime_tooling(runtime: &Arc<AgentRuntime>,
deps: &AgentRuntimeDeps, session_id: &SessionId) -> RuntimeTooling` stays gated in place. Its
trait calls are rewritten to free-function calls (ruling). What stands between it and
compiling, item by item (grep of crates/zc-core/src, 2026-12-07):
1. `crate::tool::executor::create_tool_executor` + `CreateToolExecutorOptions`: lane t7, absent.
2. `register_built_in_tools` + `RegisterBuiltInToolsOptions`: lane t7, absent.
3. `methods::embedded_search_branch::resolve_runtime_embedded_search_enabled`: t5, absent.
4. `methods::runtime_command_generation::is_stale_branch_runtime_task_event`: t5, absent.
5. `methods::events::append_event`: t5, gated (WAITS ON usage_observability, R-T5-11).
6. `methods::steering::steer_turn` + `SteerTurnInput`: t5, absent.
7. `methods::background_notifications::enqueue_background_task_notification`: t5, absent.
8. `methods::background::stop_background_task`: t5, gated.
9. `methods::config::set_working_directory`: absent.
10. `runtime::session_mode_port::create_runtime_session_mode_port`: t5, wrapped.
11. `runtime::deps::get_current_trace_context`: absent; `create_in_memory_hook_runner` exists
    in hooks/runner.rs as `(Option<HookRunnerOptions>) -> InMemoryHookRunner`: the call's options
    struct must be adjusted on unwrap.
## RUN 4: file table (overrides the tables below)

Last checks (end of run 4): `./x mine -p zc-core` 0 lane t6 diagnostics (the whole build had
2 errors in other lanes' files at that moment, lane t7's tool/executor/hook_flow.rs in flight);
`./x clippy-mine -p zc-core` 0; `./x test -p zc-core --lib runtime::helpers::` 123 passed,
0 failed, 472 filtered out.

Probe: `lanes/t6/run4_probe.ts` (from `lanes/t6/scratch`: `../../../x js <absolute path>`).

| file | state |
|---|---|
| project_memory_extraction.rs | done except gated items: snapshot type, its `MemoryExtractionSnapshotSource` impl and the alias compile; `is_project_memory_enabled`, `schedule_project_memory_extraction`, `drain_memory_extractions`, `execute_project_memory_extraction`, `is_abort_error` WAIT ON `AgentRuntime` method free functions (agent telemetry, `is_remote_workspace`), `memory/memory_agent_loop.rs::run_memory_agent_loop`, `project_memory_agent.rs` runtime functions (gated); no test (the type has no behaviour beyond the copy of three paths) |
| runtime_tools.rs | done except gated items (list above); 1 test |
| streaming_tool_ledger.rs | done except gated items: the two id builders compile (1 test, 4 probe rows `ledger`); `emit_streaming_tool_ledger_update`, `emit_stream_recovery_anchor`, `get_ledger_tool_metadata` WAIT ON `crate::runtime::methods::events::append_event`; re-exported by index.rs |
| turn_errors.rs | not written: needs request R-T6-3 (REQUESTS.md) before a one to one port is possible |
| conversation, media_budget, media_observability, provider_entry_origins, provider_mid_conversation_system, provider_request_messages, runtime_provider_request_messages | not written this run (the former blockers agent/message_history.rs, errors/error_payload.rs, tool/search/exposure.rs, system_reminder/prompt_attachment.rs now compile ungated: the next run can start them) |

Compilable but kept gated: `resolve_runtime_browser_use_enabled`,
`should_enqueue_runtime_background_task_notification` (private, callers gated; un-gating alone
is dead code, which PORTING section 8 forbids silencing).

## Runtime cycle (lanes/RUNTIME-CYCLE-2026-12-07.md): step 1, run 3 (2026-12-07)

Exported and compiling (zero lane t6 diagnostics; the crate as a whole was broken by lane t9's
field sweep in flight at the time, so clippy and tests ran after it landed, see the table):
- `runtime::helpers::project_memory_recall`: `ProjectMemoryRecallPrefetch { abort_controller:
  CancelToken, consumed: bool, detach_turn_abort: DetachTurnAbort, memories:
  Arc<Mutex<Vec<PrefetchedMemory>>>, settled: Arc<AtomicBool> }` (`Clone`, `Debug`),
  `PrefetchedMemory { entry, memory }`, `DetachTurnAbort = Arc<dyn Fn() + Send + Sync>`,
  `has_recalled_every_manifest_entry`, `match_prefetched_memories`, `forward_turn_abort`.
- `runtime::helpers::project_memory_dream`: `ProjectMemoryUpdate { in_context_paths, paths,
  source: ProjectMemoryUpdateSource::Dream, summary }` (`Clone`, `Debug`, `PartialEq`),
  `select_project_dream_sessions(SelectProjectDreamSessionsInput)`, `DREAM_*` constants.
- `runtime::helpers::project_memory_agent`: `ProjectMemoryAgentContext` (`Clone`).
- `runtime::helpers::project_memory`: `resolve_enabled_project_memory_root`,
  `is_main_memory_task_type` (unwrapped).
- NOT exportable: `project_memory_extraction::ProjectMemoryExtractionScheduler` is
  `MemoryExtractionScheduler<ProjectMemoryExtractionSnapshot>`, and `memory/extraction.rs`
  (lanes t1/t3) is a one-line skeleton: request R-T6-2. Until it lands, `runtime/internal.rs`'s
  `memory_extraction_scheduler` field has no type; lane t5 decides whether to gate that one
  field in place.

Legend: `done` = zero diagnostics of lane t6 in the file (check + clippy), fmt applied, its
tests pass; `written, not compiled (wrapped)` = body inside `#[cfg(any())] mod unverified { }`
(coordinator rule 2026-12-02; unwrap = delete the two wrapper lines after the `//!` text and the
last line `} // mod unverified`, then `./x fmt-mine` re-indents); `blocked: <item>` = needs an
item of another lane that does not exist yet.

Probes (expected values of every test that is not a ported test of the original):
`./x js lanes/t6/batch1_probe.ts`, `./x js lanes/t6/batch2_probe.ts`; from run 2 on, probes run
with the working directory `lanes/t6/scratch`: `cd lanes/t6/scratch && ../../../x js
<absolute path of lanes/t6/batch3_probe.ts>` (likewise batch4_probe.ts).

## Run 3 (2026-12-07): files changed (overrides the table below)

Probe: `lanes/t6/run3_probe.ts` (cuts module-private functions out of the original file,
type-strips them with Bun's transpiler and runs them). All files below: zero lane t6 check and
clippy diagnostics, fmt applied. Tests: `./x test -p zc-core --lib runtime::helpers::` 122
passed, 0 failed (after lane t5 fixed its internal.rs import; 7 of them new this run).

| file | state |
|---|---|
| project_memory.rs | done (unwrapped; no test of its own: covered through dream's selection test) |
| permission_broker.rs | done (unwrapped; 1 test, probe rows `broker`) |
| project_memory_recall.rs | done except gated items (WAITS ON AgentRuntime, R-T8-5 `run_memory_selector`, methods/model_runtime_headers.rs); 3 tests, probe rows `match`, `every`, `forward` |
| project_memory_dream.rs | done except gated items (WAITS ON AgentRuntime, memory/dream.rs + memory/memory_agent_loop.rs of lanes t1/t3, R-T6-2); 2 tests (ported: Dream session selection; fixture memory-update.md) |
| project_memory_agent.rs | done except gated items (WAITS ON AgentRuntime, create_runtime_model, model_runtime_headers, session_shell_environment, lane t7 create_tool_executor, runtime_provider_request_messages.rs); type only, no test |
| project_memory_extraction.rs | constants only compile; everything else gated: WAITS ON memory/extraction.rs (R-T6-2), AgentRuntime |
| runtime_tools.rs | done except gated items (`initialize_runtime_tooling` and helpers WAIT ON AgentRuntime, lane t7 create_tool_executor/register_built_in_tools, t5 methods embedded_search_branch, session_shell_environment, runtime_command_generation, session_mode_port, runtime_task/notification_policy); `RuntimeTooling` exported; 1 test, probe rows `normalize` |

Not started this run: turn_errors, streaming_tool_ledger, conversation, media_budget,
media_observability, provider_entry_origins, provider_mid_conversation_system,
provider_request_messages, runtime_provider_request_messages; gen_ui_output and
permission_grant_resume still wrapped (runtime); index.rs re-exports not extended.

## Files (state at the end of run 1, 2026-12-02)

| file | state |
|---|---|
| data.rs | done (3 tests) |
| project.rs | done (3 tests) |
| attachment_data_url.rs | done (3 tests) |
| attachment_pdf.rs | done (2 tests) |
| attachment_video.rs | done (2 tests) |
| conversation_quotes.rs | done (9 tests, 6 ported from tests/conversation-quotes.test.ts) |
| official_cua_media.rs | done (2 tests) |
| model_anomaly.rs | done (4 tests) |
| provider_business_error.rs | done (2 tests) |
| media_capability.rs | done (6 tests, ported from tests/media-capability.test.ts) |
| tool_result_media_persistence.rs | done (4 tests, 3 ported) |
| model_tool_call_validation.rs | done (4 tests, ported) |
| persisted_remote_session_path_repair.rs | done (7 tests, ported) |
| commands.rs | done (2 tests) |
| context_usage_breakdown.rs | done (2 tests) |
| turn_file_changes.rs | done (1 test) |
| attachment_image.rs | done (2 tests) |
| compact_media.rs | done (1 test) |
| tool_allowlist.rs | done (3 tests) |
| model_errors.rs | done (7 tests) |
| media_attachment_path.rs | done (4 tests, ported from tests/media-capability.test.ts) |
| index.rs | partial (compiles): one `pub use` per ported barrel entry; the missing entries are named in its header and are added when their files are ported |
| attachment_artifacts.rs | done (3 tests, probe batch3) |
| attachment_placeholder.rs | done (1 test, 8 probe rows) |
| attachment_path_reference.rs | done (3 tests, probe batch3) |
| tool_result.rs | done (6 tests: 2 ported from tests/tool-result-error.test.ts with its 6 assertions, 4 from probe batch3; the `stringifyToolResultOutput` cases of tests/tool-executor-error.test.ts need lane t7's tool/executor/errors.rs and are left to the integration lanes) |
| steering.rs | done (3 tests, probe batch3) |
| permission_broker.rs | written, not compiled (wrapped); WAITS ON lane t8 part 4: `PermissionBrokerOptionalMethod` + `PermissionBrokerPort::implements` (R-T6-1); no test yet (pin with a probe on unwrap) |
| attachment_media_resolver.rs | done (2 tests, 20 rows of probe batch4; the probe row "pdf too large read" is not pinned: the probe's `createFileSystemError` came from a second copy of the contracts module, which the original's `isFileSystemPortError` did not recognise, so the original printed the read-failure placeholder) |
| attachments.rs | done (2 tests: 9 summary rows, 15 resolve rows, 2 thrown messages, the 2 binary writes; probe batch4; the local text-file read through `readTextFileForModel` is not pinned, its fake would re-test lane t3's read_text) |
| conversation.rs | blocked: agent/message_history.rs (RuntimeMessageEntry, buildUserMessageEntries, ...), system_reminder/prompt_attachment.rs, `RunModelTextRequestOptions` (types.rs, not ported by t5 yet) |
| media_budget.rs | blocked: conversation.rs (`findLatestRealUserMessageIndex`) |
| media_observability.rs | blocked: media_budget.rs (`MediaBudgetProjection`) |
| provider_entry_origins.rs | blocked: agent/message_history.rs |
| provider_mid_conversation_system.rs | blocked: agent/message_history.rs |
| provider_request_messages.rs | blocked: agent/message_history.rs |
| runtime_provider_request_messages.rs | blocked: agent/message_history.rs, tool/search/exposure.rs, provider_request_messages.rs |
| project_memory.rs | written, not compiled (wrapped); WAITS ON lane t8 part 5: `memory/project_root.rs` `resolve_project_memory_root(&ProjectMemoryRootInput { cli_storage_root, workspace_identity, workspace_path })` (predicted names; adjust on unwrap); no test yet |
| gen_ui_output.rs | written, not compiled (wrapped); WAITS ON lane t5: `AgentRuntimeInternal` (runtime/internal.rs is wrapped) fields `config`, `workspace_root`, `session_id`, `file_system_port`, `root_trace_context`; no test yet |
| permission_grant_resume.rs | written, not compiled (wrapped); WAITS ON lane t5: `AgentRuntimeInternal` fields `last_permission_grant_id`, `session_store`, `session_id`, `logger`; no test yet |
| turn_errors.rs | blocked: runtime/internal.rs, errors/error_payload.rs |
| streaming_tool_ledger.rs | blocked: runtime/internal.rs |
| child_client_ports.rs | done (2 tests, probe batch3) |
| runtime_tools.rs | blocked: runtime/internal.rs, methods files, project_memory.rs |
| project_memory_agent.rs | blocked: runtime/internal.rs, agent/message_history.rs, runtime_provider_request_messages.rs |
| project_memory_dream.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_extraction.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_recall.rs | blocked: runtime/internal.rs, memory/*, agent/message_history.rs |

Totals (end of run 2): 29 of 48 done (95 tests), index.rs partial (now also re-exports
attachments, child_client_ports, steering, tool_result), 4 written and wrapped (permission_broker,
project_memory, gen_ui_output, permission_grant_resume), 14 skeletons.

State of the blockers at the end of run 2 (2026-12-02): runtime/internal.rs and
agent/message_history.rs exist but are wrapped (lane t5, `WAITS ON` in their headers);
memory/project_root.rs, errors/error_payload.rs, tool/search/exposure.rs and the permission port
change are lane t8's parts 3 to 7, not written; system_reminder/prompt_attachment.rs is t8's part
1 ("written, not compiled"). Still skeletons and blocked: conversation, media_budget,
media_observability, provider_entry_origins, provider_mid_conversation_system,
provider_request_messages, runtime_provider_request_messages (all through
agent/message_history.rs), turn_errors (internal.rs, errors/error_payload.rs),
streaming_tool_ledger, runtime_tools, project_memory_agent, project_memory_dream,
project_memory_extraction, project_memory_recall (internal.rs, memory/*).

## Decisions (binding for the rest of the lane)

- `unknown` thrown values and records are `serde_json::Value` (PORTING section 4), in the JSON
  form of contracts `ModelStreamEvent::Error`: an `Error` is an object with string `name` and
  `message`; `isCoreError` is such an object that also has `type` and `code`.
  `normalize_stream_error` returns the runtime's `RuntimeError` (types.rs).
- A plain thrown `Error` without a cause, where the function's other failures are port
  failures, is `PortError::failed(message)`; with a cause it is `RuntimeError` with `cause`.
- Functions that only throw a `CoreError` return `Result<_, Box<CoreError>>` (clippy
  `result_large_err`, the crate's convention); functions that build the error the original
  throws return it (`throw_invalid_runtime_tool_name`, `finalize_suspicious_empty_model_result`).
- A structural TS interface that runtime state satisfies is a trait of accessors
  (`RepeatedToolCallWarningState`); a `Pick<Port, ...>` with an optional method is a narrow
  trait with a blanket impl for the full port (`RemoteSessionPathRepairStore`).
- `Partial<ModelAnomalyGuardConfig>` is `ModelAnomalyGuardConfigPatch` (the type of
  `AgentRuntimeConfig.model_anomaly_guard` in types.rs).
- JS `Set<number>` of indexes is `BTreeSet<usize>`; JS `Map` keyed by a block object is keyed by
  the block's index.

## Deviations from one to one (each also in the file's `//!` text)

- tool_result: `ToolExecutionResult.output` is a `Value` (lane t7) without `undefined`, so the
  original's `output === undefined` -> `""` branch has no Rust input (`null` prints `"null"` as in
  the original); `stringifyForEstimation`'s `catch` / `String(value)` fallbacks have no Rust input;
  `findParallelGroupIndex` keeps the `-1` (returns `i64`).
- steering: `previewInput` cutting an astral character keeps U+FFFD where the original keeps a
  lone surrogate (a Rust `String` cannot hold one; zc_json::utf16::slice).
- attachment_media_resolver, attachments: `attachment.path!` is the path or `""` (no panic).
- attachment_path_reference: `video_mime_text` (the string of a `ReadVideoMimeType`, which has
  no string accessor) is an added private helper, `pub(crate)` for attachment_media_resolver.
- gen_ui_output (wrapped): a thrown `SharedError` or file system error becomes
  `RuntimeError::new(message)`, so its JS error name is not kept.

- model_tool_call_validation: a tool call name is a `String`, so the original's rows for a name
  that is `undefined`, `null`, a number or an object have no Rust input (test rows 3 to 6 of
  `rejects non-recoverable model tool identity` not ported); `requireRuntimeToolCallName` takes
  the id and name as two strings.
- media_attachment_path: the store calls run one after the other instead of `Promise.all`; with
  several failures the first in message order is returned.
- tool_allowlist: `resolveRuntimeDynamicWorkflowToolsIncluded({config, activated})` takes the
  two values as two parameters.
- turn_file_changes: `localeCompare` on paths is the ICU root order of ASCII (same approximation
  as `zc_shared::plugin_store_ordering`), via a private `locale_compare`.
- official_cua_media: `zc_cua`'s credential check finds nothing in this edition, so the CUA
  image-reference path never fires (control flow kept).
- index.rs: rustfmt sorts the `pub use` lines; entries of skeleton modules are left out until
  ported (a glob re-export of an empty module is an unused-import error).
- Duplication to resolve later: lane t2's `methods/compact_summary_model_request.rs` keeps its
  own `is_model_context_exceeded_marker` / `_message` / `_error` because model-errors.ts was not
  ported; model_errors.rs now has the original ones.
