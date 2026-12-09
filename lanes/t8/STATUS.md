# Lane t8 status: the items the runtime object waits on

## TOP (2026-12-08, sixth run): `compact/microcompact.rs` COMPILES (lanes t5, t11: un-gate)

`crate::compact::microcompact` (0 diagnostics, clippy 0, fmt, 3 tests; probe
`lanes/t8/step21_probe.ts`). Not re-exported by `compact/index.rs` (lane t2's file); import
from `crate::compact::microcompact::...`. Public items:
- consts `MICROCOMPACT_CLEARED_TOOL_RESULT_PREFIX`, `MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE:
  &str`; `DEFAULT_MICROCOMPACT_KEEP_RECENT_TOOL_RESULTS` (5), `..._IDLE_THRESHOLD_MINUTES`
  (60), `..._MIN_TOKEN_SAVINGS` (256), `..._THRESHOLD_BUFFER_TOKENS` (2000): `i64`;
  `DEFAULT_MICROCOMPACT_THRESHOLD_RATIO: f64`; `DEFAULT_MICROCOMPACT_COMPACTABLE_TOOLS:
  [&str; 9]`.
- `pub struct LocalMicrocompactPolicyConfig { enabled: Option<bool>, threshold_tokens:
  Option<i64>, idle_threshold_minutes: Option<i64>, keep_recent_tool_results: Option<i64>,
  compactable_tool_names: Option<Vec<String>>, clear_error_results: Option<bool>,
  min_token_savings: Option<i64> }` (Clone, Default, PartialEq, serde camelCase).
- `pub trait LocalMicrocompactMessage: Clone { role(&self) -> &str; content(&self) ->
  &ModelMessageContent; set_content(&mut self, ModelMessageContent); has_tool_calls(&self) ->
  bool; tool_call_id(&self) -> Option<&str>; tool_name(&self) -> Option<&str>; is_error(&self)
  -> bool; to_compact_model_message(&self) -> CompactModelMessage }`, implemented for
  `zc_contracts::model::index::ModelInputMessage`.
- `pub struct LocalMicrocompactBoundaryPayload { cleared_message_count: i64,
  cleared_tool_call_ids, kept_tool_call_ids: Vec<ToolCallId>, post_microcompact_token_count,
  pre_microcompact_token_count: i64, strategy: MicrocompactStrategy, tokens_saved: i64,
  trigger: MicrocompactTrigger }` (Serialize camelCase; add `traceId`/`turnId` yourself).
- `pub enum LocalMicrocompactDecisionReason { Disabled, NotTriggered, NoCandidates,
  NothingToClear, BelowMinSavings, Applied }` (Copy, serde snake_case, `as_str()`).
- `pub struct LocalMicrocompactDecision { estimated_token_count: i64, reason:
  LocalMicrocompactDecisionReason, threshold_tokens: Option<i64>, trigger:
  Option<MicrocompactTrigger> }` (Copy, Serialize camelCase).
- `pub struct LocalMicrocompactResult<T> { decision, messages: Vec<T>, payload:
  Option<LocalMicrocompactBoundaryPayload> }`.
- `pub type ResolveToolResultName<'a, T> = &'a dyn Fn(&T, usize) -> Option<String>;`
- `pub struct MaybeLocalMicrocompactMessagesInput<'a, T> { config:
  Option<&'a LocalMicrocompactPolicyConfig>, last_assistant_completed_at_ms: Option<i64>,
  messages: &'a [T], resolve_tool_result_name: Option<ResolveToolResultName<'a, T>>, now_ms:
  Option<i64> }` (now_ms None = system clock).
- `pub fn build_default_microcompact_threshold(auto_compact_threshold: i64) -> i64`.
- `pub fn maybe_local_microcompact_messages<T: LocalMicrocompactMessage>(input:
  MaybeLocalMicrocompactMessagesInput<'_, T>) -> LocalMicrocompactResult<T>`.
### Item 2 (lane t6: un-gate `project_memory_extraction.rs`, `project_memory_dream.rs`)

`crate::memory::memory_agent_loop` COMPILES (0 diagnostics, clippy 0, fmt, 1 test of 31
policy cases; probe `lanes/t8/step22_probe.ts`):
- `pub struct RunMemoryAgentLoopInput<'a> { abort_signal: Option<CancelToken>, execute_tool:
  MemoryAgentExecuteTool<'a>, max_turns: i64, request: ModelRequest, model: Arc<dyn Model>,
  root_dir, working_directory, workspace_root: &'a str }` (no Default: lane t6's dream call
  must write `abort_signal: None`).
- `pub type MemoryAgentExecuteTool<'a> = &'a mut dyn FnMut(&ExecutableToolCall,
  MemoryAgentExecuteToolOptions) -> Result<ToolExecutionResult, RuntimeError>;`
  `pub struct MemoryAgentExecuteToolOptions { pub cancel: Option<CancelToken> }`.
- `pub fn run_memory_agent_loop(RunMemoryAgentLoopInput<'_>) -> Result<MemoryAgentLoopResult,
  RuntimeError>`; `MemoryAgentLoopResult { messages: Vec<ModelInputMessage>, turns: i64 }`;
  `pub type MemoryAgentModelRequest = ModelRequest`.
- `pub fn evaluate_memory_agent_tool_policy(MemoryAgentToolPolicyInput<'_> { root_dir,
  tool_call: &ModelToolCall, tools: &[ModelToolContract], working_directory, workspace_root })
  -> MemoryAgentToolPolicyDecision { Allowed, Denied { reason: String } }`.

`crate::memory::dream` COMPILES (0 diagnostics, clippy 0, fmt, 4 tests; probe
`lanes/t8/step23_probe.ts`; prompt emitted by `lanes/t8/scratch/tpl2rs.c`):
- `evaluate_auto_dream_timing(EvaluateAutoDreamTimingInput { last_consolidated_at_ms,
  last_scan_at_ms, now_ms: i64 }) -> AutoDreamTimingDecision { Scan, Skip { reason:
  AutoDreamSkipReason { MinimumInterval, ScanThrottled } } }`.
- `read_dream_last_consolidated_at(&str) -> i64` (NO Result: the original never throws; lane
  t6 drops its `?`).
- `acquire_dream_lock(AcquireDreamLockInput { memory_root: &str, now_ms: Option<i64>, pid:
  Option<i64> }) -> Result<Option<i64>, RuntimeError>` (lane t6 writes `now_ms: Some(..)`,
  `pid: None`).
- `restore_dream_lock_after_failure(RestoreDreamLockAfterFailureInput { memory_root,
  prior_mtime_ms: i64 }) -> Result<(), RuntimeError>`.
- `build_memory_dream_prompt(BuildMemoryDreamPromptInput { memory_root, session_ids:
  &[String], transcript_root }) -> String`.
- `collect_dream_touched_paths(&mut HashSet<String>, CollectDreamTouchedPathsInput {
  root_dir, tool_call: &ModelToolCall, working_directory, workspace_root })` (lane t6's
  closure holds an `&ExecutableToolCall`: build a `ModelToolCall { id, name, input,
  provider_executed: None }` from it).

### Item 3 (the ReadSessionContext handler's topic strategy can call these now)

- `crate::session_context::parts` COMPILES (2 tests, 24 cases; probe
  `lanes/t8/step24_probe.ts`): `format_part_for_context(&MessagePart) -> Option<String>`,
  `dedupe_parts(Vec<MessagePart>) -> Vec<MessagePart>`.
- `crate::session_context::topic_archive` COMPILES (1 test, 8 cases; probe
  `lanes/t8/step25_probe.ts`): `read_topic_archive(&[MessageWithParts],
  &ReadSessionContextInput) -> Result<ReadSessionContextOutput, ToolError>`.
- `crate::session_context::topic_resource` COMPILES (1 test, 12 cases of the paths before the
  ports; probe `lanes/t8/step26_probe.ts`): `read_topic_resource_from_session(
  &[MessageWithParts], &ReadSessionContextInput, &ToolExecutionContext) ->
  Result<ReadSessionContextOutput, ToolError>`. The port path (read, artifact read, binary
  write) has no test: no fake topic port exists in the crate.

### Item 4: zc-contracts `hooks/workspace_hook_trust.rs`: no change needed

All 23 exported names of the 324-line original are present (enums through `string_enum!`, the
entry and snapshot types re-exported from `zc_shared::workspace_hook_digest`, the admission map
as `workspace_hook_state_admission`); its 5 tests pass. No public type changed.

### Item 5: `crate::index` (the top-level barrel) COMPILES

Every name checked against its target file (spec `lanes/t8/scratch/index_spec.txt`, 116 named
re-exports: 78 live, 38 gated). Gated in place with `WAITS ON:` (skeleton targets):
`tool/handlers/{saved_workflows/index,submit_result,workflow_drafts,workflow_script_analysis}.rs`,
`repl/node_repl_session.rs`, `browser_client/index.rs`, `plugin_reference/index.rs`,
`workflow/{definition,lifecycle}.rs`, `workflow/expert/expert.rs`,
`workflow/scheduler/scheduler.rs`, and the five runtime names re-exported under `#[cfg(any())]`
in `runtime/runtime.rs`. Whole workspace (`-p zc-contracts -p zc-core -p zc-adapters -p
polybius`): 0 errors, 0 warnings after the barrel.

Last `ZC_LANE=t8 ./x test -p zc-core --lib`: 704 passed, 0 failed, 0 ignored. Skeletons left
in the lane: 0.

Note for lane t11: its gated `resolve_local_microcompact_config` reads
`AutoCompactPolicyConfig.microcompact`, which `compact/policy.rs` (lane t2) does not have
(its header says the key is not ported); that is a request to lane t2, not to t8.

## TOP (2026-12-08, fifth run): the subagent blockers of lane t12 (un-gate from this list)

1. `crate::subagent::completion_notification` COMPILES (0 diagnostics, clippy 0, fmt, 2 tests;
   probe `lanes/t8/step12_probe.ts`). Answers R-T12-1, shape as requested:
   `pub enum LocalAgentTaskNotificationStatus { Completed, Failed, Stopped }` (Copy, `as_str()`);
   `pub struct LocalAgentTaskNotificationInput { agent_id, agent_type, description: String,
   error: Option<String>, output_file, parent_tool_call_id: String, result: Option<String>,
   status, total_duration_ms, total_tokens, total_tool_use_count: Option<i64>, usage:
   Option<ModelUsage> }`; `pub fn format_local_agent_task_notification(input:
   &LocalAgentTaskNotificationInput) -> String`.
2. `crate::subagent::computer_use_policy` COMPILES (0 diagnostics, clippy 0, fmt, 2 tests;
   probe `lanes/t8/step13_probe.ts`). Answers R-T12-2, shape as requested (written before
   borrowed_mcp_port because that file imports its message): `pub struct OfficialCuaPolicy {
   pub server_names: BTreeSet<String>, .. }` with `is_official_skill(&SkillMetadata)`,
   `is_official_skill_request(&str)`, `is_official_tool_request(&str)`,
   `is_official_server_selector(&str)` (all `-> bool`); `create_official_cua_policy(
   &BTreeSet<String>, &[McpToolDescriptor], Option<&PluginReferenceCatalog>) ->
   OfficialCuaPolicy`; `SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE`, `..._MESSAGE: &str`.
3. `crate::subagent::borrowed_mcp_port` COMPILES (probe `lanes/t8/step14_probe.ts`, 1 test).
   Answers R-T12-2: `create_borrowed_subagent_mcp_access(parent_port: Arc<dyn McpPort>,
   parent_startup_snapshot: &McpConnectionSnapshot, scoped_server_names: Option<&[String]>,
   denied_server_names: Option<&BTreeSet<String>>) -> BorrowedSubagentMcpAccess { port:
   Arc<dyn McpPort>, snapshot: McpConnectionSnapshot }`. DIFFERS from the request: the 4th
   argument is `Option<&BTreeSet<String>>` (the original's optional `deniedServerNames`), so
   the caller passes `Some(&official_cua_server_names)`.
4. `crate::subagent::mcp_config` COMPILES (probe `lanes/t8/step15_probe.ts`, 2 tests).
   Answers R-T12-2: `extract_required_mcp_server_names(&[String]) -> Vec<String>`,
   `matches_required_mcp_server(&str, &JsRecord<McpServerStatus>) -> bool`; also
   `matches_scoped_mcp_server(&str, &JsRecord<McpServerConfig>) -> bool`,
   `parse_agent_mcp_servers(Option<&[Value]>, &JsRecord<McpServerConfig>) ->
   ParsedAgentMcpServers { invalid_server_names, missing_server_names: Vec<String>,
   scoped_servers: JsRecord<McpServerConfig> }`.
5. `crate::subagent::tool_event_mirror` COMPILES (probe `lanes/t8/step16_probe.ts`, 2 tests).
   Answers R-T12-2 with the exact shape lane t12's gated call writes:
   `mirror_subagent_tool_event(&SessionEvent, &mut MirrorSubagentToolEventContext<'_>) ->
   Option<SessionEvent>`; `MirrorSubagentToolEventContext<'a> { agent_id, agent_type: String,
   background: bool, child_session_id, description, parent_session_id: String,
   parent_tool_call_id: Option<String>, parent_turn_id: Option<TurnId>,
   tool_name_by_child_tool_call_id: &'a mut Vec<(String, String)> }` (the original's optional
   Map); also `mirror_subagent_interaction_event(&SessionEvent,
   &SubagentInteractionOriginContext) -> Option<SessionEvent>` (lane t11's config host).
   The event's clock is `SystemClock` (the original's `Date.now()`).
6. `crate::subagent::persistent_memory_prompt` COMPILES (probe `lanes/t8/step17_probe.ts`, 1
   test; template emitted from the original by `lanes/t8/scratch/jslines2rs.c`):
   `build_persistent_agent_memory_prompt(BuildPersistentAgentMemoryPromptInput { index_content:
   &str, root_dir: &str, scope: AgentMemoryScope }) -> String`. With it
   `crate::subagent::persistent_memory::{load_persistent_agent_memory,
   LoadPersistentAgentMemoryInput}` is UN-GATED (R-T8-7 closed).
7. Addendum correction done. The two hand-written matchers sat in `tool/search/search.rs`
   (not `exposure.rs`): `split_mcp_name` is now the `zc_regex` pattern `^mcp__(.+?)__(.+)$`,
   and the keyword test is `keyword_pattern(term)` = `\b<escaped>\b` with the original's
   escape pattern `[.*+?^${}()|[\]\\]` / `\$&` through `JsRegex::replace_all`, compiled once
   per keyword like the original's Map. The splits of `tokenize` (`/\s+/`, `/[\s_.]+/`,
   `/([a-z])([A-Z])/g`, `/_/g`) are still hand-written loops (noted in the file).
   `exposure::locale_compare` was WRONG on punctuation (`-` before `_` by code point; ICU puts
   `_` first): it now ranks ASCII punctuation by a compile-time table pinned by
   `lanes/t8/step18_probe.ts` (`_-,;:!?.'"()[]{}@*/\&#%`^+<=>|~$`), new test
   `locale_compare_matches_the_original`; its doc comment names the pinned inputs.
8. Bulk step, done so far (each 0 diagnostics, clippy 0, fmt; written and checked one by one,
   so none needed wrapping):
   - barrels `runtime_task/index.rs`, `context/index.rs`, `subagent/index.rs`,
     `subagent/runtime_task_registry.rs` (glob `pub use super::x::*` per PORTING.md);
   - `environment.rs`: `get_runtime_info() -> RuntimeInfo` (1 test). Not one to one: no Node,
     so `node` = `v<zc-core version>`, `versions` = `{zc-core}`, `sea` = true (see the file);
   - `output.rs`: `format_json(&JsonValue)`, `supports_color(&impl IsTerminal, bool)`,
     module `color::{bold,cyan,dim,green,red}` (1 test, probe `lanes/t8/step19_probe.ts`);
   - `memory/origin_session.rs`: `stamp_memory_origin_session_id(
     StampMemoryOriginSessionIdInput { content, file_path, memory_root: Option<&str>,
     session_id })` (1 test of 14 cases, probe `lanes/t8/step20_probe.ts`); the front-matter
     pattern's lookahead is unsupported by zc_regex, so it is matched by hand (see the file).
9. NOT DONE (next run, in this order): `session_context/parts.rs` (104 lines of TS),
   `session_context/topic_archive.rs` (105), `session_context/topic_resource.rs` (150),
   `memory/dream.rs` (239), `memory/memory_agent_loop.rs` (298), `compact/microcompact.rs`
   (291; `compact/index.rs` notes it is unported on purpose: microcompaction is off in the
   original), the top-level barrel `index.rs` (196) last, and zc-contracts
   `hooks/workspace_hook_trust.rs` (748 lines already there: check the table below before
   touching it). Also left: the `tokenize` splits of `tool/search/search.rs` as zc_regex.

## TOP (2026-12-08, fourth run): what compiles now (un-gate from this list)

1. `crate::tool::search::exposure` COMPILES (0 diagnostics, clippy 0, fmt, 4 tests; probe
   `lanes/t8/step8_probe.ts`). Answers R-T5-19 and R-T6-4.
   - `resolve_tool_search_mode(model: &dyn Model, mode: Option<ToolSearchMode>) ->
     Result<ResolvedToolSearchMode, ToolSearchModeError>`; `ToolSearchModeError { message }`
     implements `Display` (the thrown text) and `Error`. `ResolvedToolSearchMode` is the
     contracts' enum; its `as_str()` comes from the trait
     `crate::tool::search::exposure::ResolvedToolSearchModeName` (import it).
   - `build_tool_exposure(input: BuildToolExposureInput<'_>) -> Result<ToolExposure,
     ToolSearchModeError>` (the original throws through `resolveToolSearchMode`, so it is a
     `Result`, unlike the R-T6-4 sketch). `BuildToolExposureInput { model: &dyn Model, mode:
     Option<ToolSearchMode>, tools: &[ModelToolContract], registry: Option<&dyn ToolRegistry>,
     entries: &[RuntimeMessageEntry] }` (alias `ToolExposureInput`). `ToolExposure { tools,
     entries, loaded_tool_call_ids: HashSet<String> (not BTreeSet: project_tool_references holds
     a HashSet), enabled, context: ToolSearchExecutionContext, reason: ToolExposureReason }`;
     `reason.as_str()`. Compare `context.mode` with `ResolvedToolSearchMode::Native` (lane t6's
     gated code writes `exposure::ToolSearchMode::Native`, which is the unresolved enum).
   - also `is_deferred_tool`, `build_tool_search_announcement(input, Option<&HashSet<String>>)
     -> Result<Option<RuntimeMessageEntry>, ToolSearchModeError>`, `locale_compare`.
2. `crate::tool::search::description::{NATIVE_TOOL_SEARCH_DESCRIPTION,
   LOCAL_TOOL_SEARCH_DESCRIPTION}: &str` COMPILE (1 test).
3. `crate::tool::search::local_projection::{create_local_tool_definition_renderer() -> impl
   Fn(&ModelToolContract) -> String, local_tools_loaded_reminder(&[String]) -> String,
   local_tools_already_loaded_reminder(&[String]) -> String}` COMPILE (2 tests).
4. `crate::tool::search::history::{project_tool_references(entries, mode, tools, deferred:
   Option<&HashSet<String>>) -> ProjectedToolReferences}` UN-GATED (R-T8-8 closed).
5. `crate::runtime_task::workflow_notification_copy` COMPILES (0 diagnostics, clippy 0, fmt, 4
   tests; probe `lanes/t8/step9_probe.ts`). Answers R-T5-20 (and R-T5-12 point 1).
   `format_workflow_blocked_notification(input: FormatWorkflowBlockedNotificationInput) ->
   String`; `FormatWorkflowBlockedNotificationInput { run_label: String, run_id: String,
   ordinal: usize, total: usize, now: i64, questions: Vec<DynamicWorkflowRunPendingQuestion>,
   holes: Vec<DynamicWorkflowRunHole>, draft_path: Option<String> }` (alias
   `WorkflowBlockedNotificationInput`). R-T5-20 sketched `now: f64`; it is `i64`, the type of
   `WorkflowBlockedReminder.now` that lane t5's gated call passes, so that call compiles as
   written. Also: `format_workflow_provider_stop_error(&DynamicWorkflowRunError, &str)`,
   `format_workflow_stall_notification(&WorkflowStallNotificationInput)` (`since_ms: f64`,
   `cap: Option<i64>`), `format_workflow_escalation_notification(&...Input)`,
   `format_workflow_hole_notification(&...Input)` (`type_`, `line: Option<i64>`).
6. `crate::memory::directory::ensure_memory_directory_exists(file_system_port: &dyn
   FileSystemPort, root_dir: &str, trace_context: Option<&TraceContext>, logger: Option<&dyn
   Logger>)` COMPILES (returns `()`: the original catches every error; 1 test, probe
   `lanes/t8/step10_probe.ts`). Answers R-T5-12 point 4 / R-T5-20. Lane t5's gated
   `load_project_memory_root` (context.rs:331) writes `...)?;`: drop the `?`.
7. `crate::tool::search::search::search_tools(query: &str, catalog: &[ToolSearchCandidate],
   max_results: Option<usize>) -> Vec<String>` COMPILES (1 test, 27 queries; probe
   `lanes/t8/step11_probe.ts`); re-exported as `crate::tool::search::search_tools`.

Step 1 of BRIEF-4 is complete (all four blockers). Order note: description.rs and
local_projection.rs were done before exposure.rs because exposure.rs imports them (through
history.rs). Next for a successor: BRIEF-4 step 2 (the ~20 skeletons, wrapped, small files
first: runtime_task/index.rs, context/index.rs, environment.rs, output.rs, ...), then step 3.
`subagent/persistent_memory.rs::load_persistent_agent_memory` stays gated only on
`subagent/persistent_memory_prompt.rs` now (its `ensure_memory_directory_exists` call was
changed to the 4-argument form).

| BRIEF-4 file | state |
|---|---|
| tool/search/description.rs | done (1 test) |
| tool/search/local_projection.rs | done (2 tests) |
| tool/search/history.rs | done, gates removed (4 tests total in the file) |
| tool/search/exposure.rs | done (4 tests) |
| tool/search/search.rs | done (1 test) |
| runtime_task/workflow_notification_copy.rs | done (4 tests) |
| memory/directory.rs | done (1 test; only the failure path is tested: the shared test file system refuses `create_directory`) |
| step 2 files (20) and zc-contracts hooks/workspace_hook_trust.rs | not written |

## TOP (2026-12-07, third run): `MemoryExtractionScheduler` COMPILES

`crate::memory::extraction::MemoryExtractionScheduler<T = MemoryExtractionSnapshot>` (no bound
on the struct; `Clone` handle) is exported and done (0 diagnostics, clippy 0, 9 tests). Full
signatures in section 0b. Lane t6: the snapshot has the original's five fields; implement
`MemoryExtractionSnapshotSource` for `ProjectMemoryExtractionSnapshot`.

Brief: `lanes/t8/BRIEF.md`. Files: `guard-manifest/lanes/t8.files` (22). Read this file top to
bottom before the first edit; it is the only record of this lane.

Legend: `done` = zero diagnostics of mine (check + clippy), fmt, its tests pass;
`written, not compiled` = whole body inside `#[cfg(any())] mod unverified { ... }`;
`not written` = still the one-line skeleton (or, for a file that held code, unchanged).

## 0. State of the files (updated after every file)

| step | file | state |
|---|---|---|
| 1 | system_reminder/source.rs | done (4 tests; probe `lanes/t8/step1_probe.ts`) |
| 1 | system_reminder/prompt_attachment.rs | done (3 tests; probe `lanes/t8/step1_probe.ts`) |
| 2 | tool/types.rs | done for every ITEM of types.ts (types only, no logic to test); the missing FIELDS of 7 existing structs are request R-T8-1 |
| 2 | tool/registry.rs | done (4 tests: 2 of tests/tool-registry-alias.test.ts, 2 pinned by `lanes/t8/step2_probe.ts`) |
| 3 | errors/error_payload.rs | done (3 tests: 13 projection cases, a CoreError chain, the role; probe `lanes/t8/step3_probe.ts`) |
| 3 | tool/input_normalization.rs | done (2 tests: 7 inputs through both functions, the warnings, no schema; probe `lanes/t8/step3_probe.ts`) |
| B2-1 | tool/tool_input_validation_issues.rs | done (2 tests: 22 builder cases + union round trip; probe `lanes/t8/step5_probe.ts`) |
| B2-1 | tool/json_schema.rs | done (7 tests: 6 of tests/json-schema.test.ts, 23 probe cases) |
| B2-1 | tool/input_validation_model_content.rs | done (16 tests: 15 of tests/tool-input-validation-error.test.ts at the content level, 18 probe cases) |
| 4 | zc-contracts interfaces/permission_port.rs | done (R-T6-1: `PermissionBrokerOptionalMethod`, `implements`, `resolve_permission`, `list_pending_requests` with defaults; build of zc-contracts, zc-core, zc-adapters, polybius 0 errors; its 2 existing tests pass) |
| 4 | permission/broker.rs | done (5 tests: 3 of tests/permission-broker.test.ts, 2 pinned by `lanes/t8/step4_probe.ts`; stable over 3 runs) |
| B2-2 | memory/project_root.rs | done (1 test: 9 roots pinned by `lanes/t8/step6_probe.ts`) |
| B2-2 | memory/memory_file_path.rs | done (2 tests: 10 contained/safe, 5 relative, 12 sensitive cases; probe step6) |
| B2-2 | memory/recall/types.rs | done (types only) |
| B2-2 | memory/recall/manifest.rs | done (2 tests: scan + state; probe step6; holds the test file system `tests::MemoryTestFileSystem`) |
| B2-2 | memory/recall/content.rs | done (1 test: 6 entries incl. byte/line truncation, stale headers; probe step6) |
| B2-2 | memory/recall/selector.rs | done except `run_memory_selector` and its 4 exclusive helpers, written in place under `#[cfg(any())]`: they call `auxiliary_model_options` (lanes t1/t3, skeleton; R-T8-5). 4 tests (probe step6) |
| B2-2 | memory/recall/index.rs | done (1 test; the `run_memory_selector` re-export waits under `#[cfg(any())]`) |
| B2-3 | runtime_task/workflow_blocked_reminder.rs | done (17 tests: all 16 of tests/workflow-blocked-reminder-clock.test.ts + the default timer through a FakeClock) |
| B2-3 | subagent/persistent_memory.rs | done except `load_persistent_agent_memory` + its input, written in place under `#[cfg(any())]` (needs memory/directory.rs and subagent/persistent_memory_prompt.rs, lanes t1/t3 skeletons; R-T8-7). 2 tests of tests/persistent-agent-memory.test.ts |
| B2-4 | tool/search/history.rs | done except `project_tool_references`, `ProjectedToolReferences`, `local_definitions_block`: written in place under `#[cfg(any())]`, NOT compiled (they call tool/search/local_projection.rs, lanes t1/t2 skeleton; R-T8-8). 2 tests (probe `lanes/t8/step7_probe.ts`) |
| B2-4 | tool/search/exposure.rs | not written: needs `LOCAL_TOOL_SEARCH_DESCRIPTION` (tool/search/description.rs, lanes t1/t2 skeleton), `project_tool_references` (above) and `ToolMetadata.mcp_presentation` (R-T8-1) |
| B2-5 | zc-contracts hooks/workspace_hook_trust.rs | not started this run (unchanged, 748 lines) |
| B3-1 | memory/extraction.rs | done (9 tests: every case of tests/memory-extraction.test.ts incl. the frozen prompt fixture inlined) |
| B3-2 | model/auxiliary_model_options.rs | done (no test of its own; no test in the original) |
| B3-2 | memory/recall/selector.rs + index.rs | gates REMOVED: `run_memory_selector`, `RunMemorySelectorInput` (re-exported by index) compile; 0 diagnostics, clippy 0; `memory::` 26 tests pass. The runMemorySelector cases of tests/memory-recall.test.ts (lines 221-350) are NOT ported yet (need a test `Model`) |
| B3-3.. | directory.rs, persistent_memory_prompt.rs, description.rs, local_projection.rs, exposure.rs, dream.rs, memory_agent_loop.rs, origin_session.rs, workspace_hook_trust.rs | not written (skeletons untouched); next in BRIEF-3 order: step 3 |

Coordinator ruling (2026-12-07, RUNTIME-CYCLE last section): a call to a runtime method is a
call to the callee file's free function (`crate::runtime::methods::...::f(runtime, ..)`); if
that function is gated, the caller stays gated with `WAITS ON: <path>`.

`crate::model::auxiliary_model_options::auxiliary_model_options(&dyn Model) -> ModelOptions`
(both fields set, `reasoning_level` = first level or `None`, `max_output_tokens` = min(5000,
spec max)). `crate::memory::recall::{RunMemorySelectorInput, run_memory_selector}` now compile
(shapes in section 1).

## 0b. Third brief (2026-12-07): new public signatures

`crate::memory::extraction` (R-T6-2):
- `MemoryExtractionExecutionStatus::{Success, NoOp, Error, Aborted}` (`Copy`, `PartialEq`).
- `MemoryExtractionSnapshot { boundary_message_id: MessageId, durable_messages:
  Vec<MessageWithParts>, memory_root: String, working_directory: String, workspace_root:
  String }` (`Clone`). NOTE for lane t6: the original's snapshot has all five fields (the gate
  needs the three paths); R-T6-2 named two. `ProjectMemoryExtractionSnapshot` must fill the
  three paths (from its `ProjectMemoryAgentContext`) and implement the trait below.
- trait `MemoryExtractionSnapshotSource: Send + 'static { fn memory_extraction_snapshot(&self)
  -> &MemoryExtractionSnapshot; }` (= `TSnapshot extends MemoryExtractionSnapshot`;
  implemented for `MemoryExtractionSnapshot`).
- `MemoryExtractionSkipReason::{DirectMemoryWrite, NoUserProse}`,
  `MemoryExtractionDecision::{Run { message_count }, Skip { message_count, reason }}`.
- `MemoryExtractionExecutionInput<T = MemoryExtractionSnapshot> { abort_signal: CancelToken,
  message_count: usize, snapshot: T }`.
- `MemoryExtractionScheduler<T = MemoryExtractionSnapshot>` (`Clone` handle, no bound on the
  struct, so `type ProjectMemoryExtractionScheduler = MemoryExtractionScheduler<_>` compiles);
  methods (bound `T: MemoryExtractionSnapshotSource`): `drain(&self, Option<Duration>) -> bool`
  (true = settled), `get_cursor(&self) -> Option<MessageId>`, `has_pending_work(&self) -> bool`,
  `schedule<E: 'static>(&self, MemoryExtractionSnapshotThunk<T, E>)` where
  `MemoryExtractionSnapshotThunk<T, E> = Box<dyn FnOnce() -> Result<T, E> + Send>` (lane t6's
  `scheduler.schedule(Box::new(snapshot))` compiles as written), `shutdown(&self)`.
- `create_memory_extraction_scheduler(execute: impl Fn(MemoryExtractionExecutionInput<T>) ->
  MemoryExtractionExecutionStatus + Send + Sync + 'static) -> MemoryExtractionScheduler<T>`.
- `BuildMemoryExtractionPromptInput<'a> { manifest: &'a [MemoryManifestEntry], message_count:
  usize }`, `build_memory_extraction_prompt(input) -> String`.
- `evaluate_memory_extraction(&MemoryExtractionSnapshot, cursor: Option<&str>) ->
  Result<MemoryExtractionDecision, ToolError>`.

## 1. What the waiting lanes can use now

`crate::system_reminder::source`:
- `SystemReminderSource`: `Copy` serde enum of the 32 sources, discriminant = index in
  `SYSTEM_REMINDER_SOURCES`, `as_str()`; `SystemReminderPrefixSource`,
  `SystemReminderPersistedSource`, `SystemReminderPerRequestSource` are aliases of it.
- `SYSTEM_REMINDER_PREFIX_SOURCES` `[_; 2]`, `SYSTEM_REMINDER_PERSISTED_SOURCES` `[_; 18]`,
  `SYSTEM_REMINDER_PER_REQUEST_SOURCES` `[_; 12]`, `SYSTEM_REMINDER_SOURCES` `[_; 32]`.
- `SystemReminderDeliveryChannel`, `SystemReminderLifecycle`,
  `SystemReminderProviderVisibility`, `SystemReminderSourceDescriptor` (`Copy`, `Serialize`,
  `evidence_label: &'static str`).
- `get_system_reminder_descriptor(source)`, `is_system_reminder_meta_source(source)`,
  `is_mid_conversation_system_source(source)`.
- `wrap_system_reminder_for_source(source, body: &str) -> Result<String, String>` (a caller with
  lines joins them with `"\n"`, as the original does), `wrap_system_reminder(body: &str) ->
  Result<String, &'static str>` and `sanitize_system_reminder_body(body: &str) -> String`
  (both unchanged).

`crate::system_reminder::prompt_attachment`: `PromptAttachmentReminderInput` (`Option` fields,
`Default`), `PromptAttachmentReminderKind::{File, InlineText, Attachment}`,
`PromptAttachmentReminderPreview` with `From<&AttachmentPreview>` (contracts),
`build_prompt_attachment_reminder_bodies(&input) -> Vec<String>`,
`build_prompt_attachment_blocks(&input) -> Vec<ModelMessageContentBlock>`. These are the names
and shapes lane t5's wrapped agent/message_history.rs codes against.

`crate::tool::types` (new items): `BackgroundTaskControlStopOptions`,
`BackgroundTaskControlStopFailure`, `BackgroundTaskControlStopResult`,
`BackgroundTaskControlPort` (same shapes as task_stop.rs, R-T8-2), `ToolEmbeddedSearchContext`,
`ToolInputResolutionContext` (+ `LoadedSkillProbe`), `ToolInputResolutionResult::{Resolved {
input }, Failed(_)}`, `ToolInputAdjustmentResult::{Adjusted { input, applied }, Failed(_)}`,
`ToolApprovalGate::{Proceed, Ask { display: Option<Box<_>> }}` (serde tag `gate`),
`ToolPersistedModelContentInput`, `ToolResultSerialization` (serde camelCase, byte counts
`usize`; R-T8-3), `ToolBatchResult`, `ToolBatchEvent::{BatchStart, BatchComplete, ToolStart,
ToolComplete { result: Box<_> }, Error { error: ToolError, tool_call_id }}`.

`crate::tool::registry`: trait `ToolRegistry` (`&self` methods: `register(entry,
ToolRegistryRegisterOptions)`, `unregister`, `get -> Option<Arc<ToolEntry>>`, `has`, `list`,
`get_metadata -> Option<ToolMetadata>`, `to_contracts -> Vec<ModelToolContract>`),
`ToolRegistryRegisterOptions { silent_duplicate_warning: Option<bool> }` (`Default`),
`ToolRegistryImpl` (`Default`), `create_tool_registry() -> Arc<dyn ToolRegistry>`,
`tool_description_for_provider` (unchanged). Lane t5's wrapped runtime/internal.rs writes
`Arc<ToolRegistry>`; with the trait it is `Arc<dyn ToolRegistry>`.

`crate::errors::error_payload`: `ExecutionErrorPayloadProjection` (serde camelCase, fields in
the order the original builds them), `ErrorPayloadRole::{Primary, Wrapper}` + `as_str`,
`with_error_payload_role(Option<&Map>, role) -> Map`, `select_execution_error_message(&Value,
Option<&str>) -> String`, `project_execution_error_payload(&Value, Option<&str>) ->
ExecutionErrorPayloadProjection` (the error is its record view as a JSON value),
`error_payload_record(&(dyn Error + 'static)) -> Value` (that view of a Rust error chain,
`CoreError` fields included).

`crate::tool::input_normalization`: `NormalizeToolExecutionInputSource::{Initial, Hook,
Permission}`, `NormalizeToolExecutionInputOptions<'a> { entry, input: Value, logger:
Option<&dyn Logger>, source }`, `PrepareInitialToolExecutionInputOptions<'a> { entry, input,
logger }`, `RuntimeInputValidationIssue = Map<String, Value>`,
`PreparedInitialToolExecutionInput { input, runtime_validation_issues }` (Serialize),
`normalize_tool_execution_input(options) -> Value`,
`prepare_initial_tool_execution_input(options) -> PreparedInitialToolExecutionInput`.

`zc_contracts::interfaces::permission_port`: `PermissionBrokerOptionalMethod::{ResolvePermission,
ListPendingRequests}`; `PermissionBrokerPort::implements(method) -> bool` (default false),
`resolve_permission(&str, &PermissionBrokerResult) -> bool` (default false),
`list_pending_requests() -> Vec<PermissionBrokerRequest>` (default empty). Lane t6's
`is_resolvable_permission_broker` / `is_inspectable_permission_broker` are
`broker.implements(..)`.

`crate::permission::broker`: `DenyPermissionBroker` (unit struct), `ManualPermissionBroker`
(`new(ManualPermissionBrokerOptions)`, inherent `reject_permission(&str, PortError) -> bool`,
`get_pending_request(&str) -> Option<PermissionBrokerRequest>`; implements both optional
methods), `ManualPermissionBrokerOptions { on_request:
Option<ManualPermissionBrokerRequestListener>, clock: Option<Arc<dyn Clock>> }`,
`create_deny_permission_broker() -> Arc<dyn PermissionBrokerPort>`,
`create_manual_permission_broker(Option<ManualPermissionBrokerOptions>) ->
Arc<ManualPermissionBroker>`. Errors: abort `PortError::Cancelled(reason)`; every thrown
CoreError `PortError::Failed { name: <CoreErrorType string>, message }`.

`crate::tool::tool_input_validation_issues` (second brief, step 1):
- `ToolInputValidationPathSegment::{Index(usize), Key(String)}` (serde untagged),
  `ToolInputValidationPath = Vec<ToolInputValidationPathSegment>`.
- `ToolInputValidationIssue` (serde untagged, Serialize + Deserialize) with variants `Custom`,
  `InvalidFormat`, `InvalidType`, `InvalidValue`, `UnrecognizedKeys`, `TooSmall`, `TooBig`,
  `InvalidUnion`, each holding the struct `ToolInput<Variant>Issue` (fields in the original's
  key order; literal `code` = one-variant enum `ToolInput<Variant>IssueCode`); `From<each
  struct>`; accessors `code() -> &'static str`, `path() -> &[ToolInputValidationPathSegment]`,
  `message() -> &str`. `ToolInputTooSmallIssueOrigin::{Array, Number, String}` (alias
  `ToolInputTooBigIssueOrigin`), `ToolInputInvalidFormatIssueOrigin::String`.
- `create_invalid_type_issue(value: Option<&Value>, schema_type: &Value, path: &[Seg])`,
  `create_invalid_value_issue(&[Value], path)`, `create_unrecognized_keys_issue(&[String],
  path)`, `create_too_small_issue(origin, minimum: f64, path,
  Option<CreateTooSmallIssueOptions { exact, inclusive }>)`, `create_too_big_issue` (same,
  `CreateTooBigIssueOptions` alias), `create_invalid_union_issue(Vec<Vec<Issue>>, path)`,
  `create_custom_issue(message: &str, path)`, `create_invalid_format_issue(format: &str,
  message: &str, path, Option<CreateInvalidFormatIssueOptions { origin, pattern }>)`; each
  returns its own struct (`.into()` widens).

`crate::tool::json_schema`: `JsonSchemaValidationResult { valid, errors: Vec<String>, issues:
Vec<ToolInputValidationIssue> }`; `validate_json_schema_value(value: &Value, schema:
Option<&JsonSchema>) -> JsonSchemaValidationResult` (lane t7's wrapped validation.rs passes
`&Value::Object(clone)`: it becomes `Some(&entry.declaration.input_schema)`, no clone); re-exports
`ToolInputValidationIssue`, `ToolInputValidationPath`.

`crate::tool::input_validation_model_content`:
`create_initial_input_validation_model_content(entry: &ToolEntry, json_issues:
&[ToolInputValidationIssue], runtime_issues: Option<&[RuntimeInputValidationIssue]>) -> String`
(exactly lane t7's call), `format_tool_input_validation_error(tool_name: &str, issues:
&[ToolInputValidationIssue]) -> String`.

`crate::memory::project_root`: `ProjectMemoryRootInput { cli_storage_root: String,
workspace_identity: Option<String>, workspace_path: String }`,
`resolve_project_memory_root(&ProjectMemoryRootInput) -> String` (exactly lane t6's wrapped
project_memory.rs).

`crate::memory::memory_file_path`: `ResolveContainedMemoryFilePathInput<'a> { file_path,
root_dir, working_directory, workspace_root: &'a str }` (alias
`ResolveSafeMemoryFilePathInput`), `resolve_contained_memory_file_path(input) ->
Result<Option<String>, ToolError>`, `resolve_safe_memory_file_path(input) -> same`,
`memory_file_relative_path(root_dir: &str, file_path: &str) -> Option<String>`,
`contains_sensitive_memory_path_segment(&str) -> bool`.

`crate::memory::recall` (index re-exports the types and functions):
- types: `MEMORY_RECALL_TYPES`, `MemoryRecallType::{User, Feedback, Project, Reference}`,
  `MemoryManifestEntry { description: Option<String>, file_path, filename, mtime_ms: f64,
  type_: Option<MemoryRecallType> }`, `MemorySelectorResult { selected_knowledge_ids,
  selected_memories }`, `RecalledMemory { content, file_path, header, limit: Option<usize>,
  mtime_ms: f64, revision_id: Option<String>, size_bytes: i64 }`, `MemoryRecallState {
  manifest: Option<Vec<_>>, recalled_content_characters: usize, recalled_paths:
  HashSet<String>, selector_messages: Option<Vec<ModelInputMessage>> }` (`Default`).
- index: `MEMORY_RECALL_SESSION_CHARACTER_LIMIT: usize`, `create_memory_recall_state() ->
  MemoryRecallState` (lane t5's call), `can_start_memory_recall(&state)`,
  `record_recalled_memories(&mut state, &[RecalledMemory])`.
- manifest: `scan_memory_manifest(ScanMemoryManifestInput { file_system: &dyn FileSystemPort,
  root_dir: &str, cancel: &CancelToken })`, `get_memory_recall_manifest(
  GetMemoryRecallManifestInput { file_system, root_dir, cancel, state: &mut MemoryRecallState })
  -> Vec<MemoryManifestEntry>`, `format_memory_manifest(&[MemoryManifestEntry]) -> String`.
- content: `read_recalled_memories(ReadRecalledMemoriesInput { entries, file_system, now_ms:
  i64, cancel }) -> Vec<RecalledMemory>`, `format_relevant_memory_attachment(&[RecalledMemory])
  -> String`.
- selector: `find_latest_memory_recall_query(&[RuntimeMessageEntry]) -> Option<String>`,
  `is_memory_recall_query_eligible(Option<&str>) -> bool`,
  `build_memory_selector_request(BuildMemorySelectorRequestInput { query, state }) ->
  ModelRequest`, `filter_memory_selections(FilterMemorySelectionsInput { manifest,
  read_file_state: Option<&ReadFileStateMap>, recalled_paths: &HashSet<String>,
  selected_filenames: &[String] }) -> Vec<MemoryManifestEntry>`; waiting (R-T8-5):
  `run_memory_selector(RunMemorySelectorInput { model: &dyn Model, query, state: &mut _,
  cancel, invocation: &ModelInvocationContext }) -> MemorySelectorResult`.

`crate::runtime_task::workflow_blocked_reminder`: `WORKFLOW_BLOCKED_REMINDER_DELAYS_MS: [u64;
2]`, `WorkflowOpenDecisions { questions, holes, draft_path }`, `WorkflowBlockedReminder {
run_id, open, ordinal: usize, total: usize, now: i64 }`, `WorkflowBlockedReminderHost` (struct
of boxed closures: `live_run_ids`, `is_idle`, `read_open: WorkflowBlockedReminderReadOpen`
(`Fn(&str) -> Result<Option<WorkflowOpenDecisions>, WorkflowBlockedReminderReadError>`),
`remind`, `on_read_error: Option<_>`, `now: Option<_>`, `set_timer: Option<_>`),
`WorkflowBlockedReminderClock::new(host, delays: Option<Vec<u64>>, clock: Arc<dyn Clock>) ->
Self` (by value; lane t5 wraps it in `Arc`), `&self` methods `session_busy`, `session_idle`,
`user_spoke`, `open_set_changed(&str)`, `stop` (R-T5-9).

`crate::subagent::persistent_memory`: `sanitize_persistent_agent_memory_key(&str) -> String`,
`ResolvePersistentAgentMemoryRootInput<'a> { agent_name, scope: AgentMemoryScope,
storage_root, workspace_root }`, `resolve_persistent_agent_memory_root(input) -> String`,
`project_persistent_agent_memory_tools(AgentDefinitionsSnapshot, Option<&MemoryRuntimeConfig>)
-> AgentDefinitionsSnapshot` (R-T5-9), `PersistentAgentMemory { root_dir, prompt }`; waiting
(R-T8-7): `load_persistent_agent_memory(LoadPersistentAgentMemoryInput) ->
Option<PersistentAgentMemory>`.

`crate::tool::search::history`: `CompactDiscoveryMetadataInput<'a> { boundary_id: &'a str,
pre_compact_discovered_tools: Option<&'a [String]> }` (`From<&CompactBoundaryPayload>`),
`compact_discovery_metadata(impl Into<CompactDiscoveryMetadataInput>) ->
RuntimeMessageCompactBoundary` (lane t5's `compact_discovery_metadata(&parsed)` compiles as
written), `ToolSearchHistory { discovered: HashSet<String>, pre_compact_discovered_tools:
HashSet<String> }`, `collect_tool_search_history(&[RuntimeMessageEntry]) -> ToolSearchHistory`,
`collect_discovered_tools(&[RuntimeMessageEntry]) -> HashSet<String>`; waiting (R-T8-8):
`project_tool_references(entries, mode: ResolvedToolSearchMode, tools: &[ModelToolContract],
deferred: Option<&HashSet<String>>) -> ProjectedToolReferences { entries, loaded_tool_call_ids }`.

## 2. Deviations from one to one (each also in the file's header)

- history.rs: the `Pick<>` input is a borrowed struct; the Sets are `HashSet`s (as the contracts'
  `discovered`), so a caller that spreads one into a list (compact-active.ts does) gets no
  insertion order; `project_tool_references` waits (R-T8-8) and is not compiled yet.

- workflow_blocked_reminder.rs: the host is a struct of closures (optional members `Option`);
  the defaults of `now`/`setTimer` come from the `Arc<dyn Clock>` given to `new`, and the
  default timer runs its callback on a registry thread; `&self` methods over one mutex never
  held during a host call; the timer callback holds a `Weak`.
- persistent_memory.rs: identity is `Cow::Borrowed`; `load_persistent_agent_memory` waits
  (R-T8-7).

- project_root.rs: `createHash("sha256")` is a private FIPS 180-4 SHA-256 (zc-core has no
  hashing dependency; the copy in tool_perf.rs is private to its lane); node:path via
  `runtime::deps`.
- memory_file_path.rs: the resolvers return `Result<Option<String>, ToolError>` (the path
  policy throws); the separator split keeps empty segments (never sensitive, same answer).
- recall: `signal` is a `cancel` token in each input struct; `Promise.allSettled` is `par_map`
  (manifest reads at most 16 at once); one file's `stat` and preview run one after the other;
  the mtime sort uses `total_cmp`; `getMemoryRecallManifest` returns a copy; the selector's
  invocation context is an input field; `run_memory_selector` waits (R-T8-5).

- tool_input_validation_issues.rs: the issue union is an untagged enum of the 8 structs with
  one-variant code enums; `minimum`/`maximum` are `f64` printed as JavaScript numbers; `value:
  unknown` is `Option<&Value>`; bigint / NaN / class-instance branches of the formatters keep
  only their JSON cases; `js_string` (JavaScript `String(value)`) is crate-visible.
- json_schema.rs: `Object.is` between an input and a schema value (objects never identical,
  numbers as f64 with -0 apart); `key in value` is `contains_key` (no prototype chain);
  `Object.entries`/`Object.keys` in JavaScript key order via `js_entries`.
- input_validation_model_content.rs: a runtime path number that is not a non-negative integer
  makes the path unreadable (zod paths only hold indices); no bigint replacer (JSON values);
  the `/received (\w+)/` match is a scan (`received_word`); the bigint test of the original is
  not portable (no bigint in a JSON value) and its `it.each` row for `jsToolEntry` is left out
  (`tool/handlers/node_repl.rs` has no `js_tool_entry` yet).

- source.rs: the three narrowed source types are aliases (Rust has no literal-subset types);
  the original's `Set`s are 32-bit sets built at compile time from the same member lists; the
  descriptor `Record` is the original's table in its order plus a compile-time index whose
  totality a constant assertion proves; `string | string[]` bodies are taken as the joined text.
- prompt_attachment.rs: the anonymous preview type is `PromptAttachmentReminderPreview`; the
  anonymous inputs of the private builders are one private struct.
- tool/types.rs: fields of existing structs cannot be added without breaking other lanes'
  literals (R-T8-1); two large enum payloads are boxed (clippy `large_enum_variant`).
- tool/registry.rs: trait + `Arc`; entries stored as `Arc<ToolEntry>`; `console.warn` is
  `eprintln!` after the lock is released (the warning texts are not covered by a test: the
  probe shows them, the Rust test cannot capture stderr); `toolDescriptionForProvider` public.
- error_payload.rs: `error: unknown` is a JSON value (record view); no `WeakSet` (a JSON tree
  has no cycles); `error_payload_record` added as the bridge from Rust error chains.
- input_normalization.rs: `safeParse` is `zc_schema::zod3::parse` (the contracts' schemas are
  zod 3; a core-local zod 4 schema would get zod 3 issue texts); `serde_json::from_str` for
  `JSON.parse` (differs only on a lone surrogate escape, which serde refuses).
- permission_port.rs: the optional methods are not in the original's port interface; the core
  duck-types them on the concrete broker (R-T6-1).
- broker.rs: blocking calls on threads, first settlement wins under the pending lock; a
  CoreError's `context` is lost in `PortError` (type kept as `name`); `onRequest` returns
  `Result`; the options carry a clock; `onRegistered` is called after registration.

## 3. Work log

### 2026-12-02, first run

- step 1: source.rs completed (existing items kept with their signatures), checked:
  `./x mine -p zc-core` 0 diagnostics in lane t8 files and 0 errors / 0 warnings in the whole
  build; `./x clippy-mine -p zc-core` 0 findings; `./x fmt-mine`; `./x test -p zc-core --lib
  system_reminder::source` 4 passed.
- step 1: prompt_attachment.rs unwrapped and checked: 0 diagnostics, 0 clippy, `system_reminder::`
  8 passed (3 of them this file's).
- step 2: types.rs items added in place (0 diagnostics, clippy fixed to 0: alias
  `LoadedSkillProbe`, two boxed payloads); registry.rs whole (0 diagnostics, 0 clippy,
  `tool::registry` 4 passed). Requests R-T8-1 to R-T8-3 written.
- step 3: error_payload.rs and input_normalization.rs written wrapped, unwrapped one at a time:
  each 0 diagnostics, 0 clippy, tests 3 and 2 passed; whole build 0 errors after each.
  json_schema.rs and input_validation_model_content.rs not started (R-T8-4).
- step 4: permission_port.rs (4-crate build 0 errors, clippy 0, 2 tests) and broker.rs
  (0 diagnostics, clippy 0, 5 tests) done. Run stopped here for context size, at a finished
  file: every file of lane t8 is either done or untouched; nothing is wrapped.

### 2026-12-02, second run (BRIEF-2)

- step 1: tool_input_validation_issues.rs, json_schema.rs, input_validation_model_content.rs
  written in one batch (wrapped), unwrapped one at a time: each 0 diagnostics, 0 clippy, tests
  2 + 7 + 16 passed; whole zc-core build 0 errors / 0 warnings after each. Probe
  `lanes/t8/step5_probe.ts` (63 rows).
- step 2: the 7 memory files written in one batch (wrapped), unwrapped leaves first (types,
  project_root, memory_file_path, manifest, content, selector, index): each 0 diagnostics,
  0 clippy (one `as_chunks` fix), tests 1 + 2 + 2 + 1 + 4 + 1 (+ types none) passed. Probe
  `lanes/t8/step6_probe.ts`. Requests R-T8-5, R-T8-6.
- step 3: workflow_blocked_reminder.rs (17 tests, 3 repeated runs green; `type_complexity`
  allows replaced by type aliases) and persistent_memory.rs (2 tests, one redundant struct
  update fixed). Request R-T8-7.
- step 4: history.rs (2 tests, probe `lanes/t8/step7_probe.ts`); exposure.rs not written.
  Request R-T8-8. Run stopped here for context size at a finished file: no file of lane t8 is
  wrapped as a whole; the held items are single items under `#[cfg(any())]` in selector.rs,
  recall/index.rs, persistent_memory.rs, history.rs.

## 4. Next for a successor (in the brief's order)

Second brief, what is left:
1. tool/search/exposure.rs (220 TS lines): blocked on R-T8-8 (description.rs,
   local_projection.rs) and on R-T8-1 (`ToolMetadata.mcp_presentation`); it can be written
   wrapped now. Then compile `project_tool_references` of history.rs once R-T8-8 lands.
2. zc-contracts hooks/workspace_hook_trust.rs: compare with the 324-line original and add what
   is missing; then `./x mine -p zc-contracts -p zc-core -p zc-adapters -p polybius` at 0
   errors.
3. When R-T8-5 / R-T8-7 land: remove the `#[cfg(any())]` attributes in recall/selector.rs (5:
   `use` lines, `EMPTY_SELECTOR_RESULT`, `RunMemorySelectorInput`, `run_memory_selector`,
   `parse_selector_response`, `is_string_array`, `empty_selector_result`), recall/index.rs (1),
   subagent/persistent_memory.rs (`use` lines, `LoadPersistentAgentMemoryInput`,
   `load_persistent_agent_memory`), check, and add tests (`runMemorySelector` and the load
   cases of tests/persistent-agent-memory.test.ts).

First brief (kept for reference):

1. Step 5: memory/project_root.rs (33 TS lines), memory/memory_file_path.rs (84),
   memory/recall/{types 35, index 41, content 99, manifest 169, selector 191}.rs
   (`MemoryRecallState`, `createMemoryRecallState` are what lane t5's constructor waits on).
2. Step 6: runtime_task/workflow_blocked_reminder.rs (211; `WorkflowBlockedReminderClock`),
   subagent/persistent_memory.rs (110; `projectPersistentAgentMemoryTools`).
3. Step 7: tool/search/history.rs (143; `compactDiscoveryMetadata`, lane t5's
   agent/tool_search_hydration.rs), tool/search/exposure.rs (220).
4. Step 8: zc-contracts hooks/workspace_hook_trust.rs (324 TS lines, 748 Rust lines already):
   `WorkspaceHookBundleSnapshot` and whatever else is missing (lane t5's hooks/types.rs
   `ConfiguredHookRunnerOptions` waits on it). After it, check zc-contracts, zc-core,
   zc-adapters and polybius together.
5. Step 3 rest, once R-T8-4 is answered: tool/json_schema.rs (337), then
   tool/input_validation_model_content.rs (376; imports `RuntimeInputValidationIssue` from
   tool/input_normalization.rs, done).
Probes run as: `cd lanes/t8/scratch && ../../../x js <absolute path of lanes/t8/<probe>.ts>`;
shell output redirection is refused by the guard (read probe output directly).
