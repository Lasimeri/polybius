# Lane t7 status: the tool executor and the hooks, ported one to one

Source: `apps/zcode-cli/packages/core/src/tool/executor/` and `.../hooks/` (42 skeleton files,
6,393 TS lines; `guard-manifest/lanes/t7.files`). Rust: `crates/zc-core/src/tool/executor/`,
`crates/zc-core/src/hooks/`. Read this file top to bottom before the first edit.

FOR LANES t5 AND t6 (2026-12-08, run 10): `impl ToolExecutor for ToolExecutorImpl` COMPILES.
`crate::tool::executor::impl_::create_tool_executor(options: ToolExecutorOptions) ->
Arc<ToolExecutorImpl>` coerces to `Arc<dyn ToolExecutor>`
(`crate::tool::executor::types::ToolExecutor`). `execute`, `execute_batch`, `execute_schedule`,
`authorize_app_tool` are un-gated.

## 00000000000. Run 16 (2026-12-21): four type-level differences closed in tool/types.rs

- 1 CLOSED (thrown input resolution): `ToolInputResolutionResult::Rejected(RuntimeError)` (new
  variant, additive: every other lane's use is a `let ... else`; `PartialEq` now by hand,
  rejections equal by name and message). call_runner.rs returns it as `Err` from `execute`
  before any event, as the original (its `resolveInput` await sits in a try with only a
  finally). `resolve_fill_workflow_hole_input` maps the port error to `Rejected` (Failed ->
  `RuntimeError::named(name, message)`, Cancelled -> `RuntimeError::Cancelled`). Probe
  lanes/t7/fill_resolve_execute_probe.ts: `execute rejected {"isError":true,"name":"Error",
  "message":"port down","keys":[]}`, `events []`. Test impl_.rs
  `a_rejected_input_resolution_rejects_execute`. Rust before: a success:false run_not_found.
- 2 CLOSED (R-T7-17, foreign thrown value): types.rs `ForeignThrownError`,
  `foreign_thrown_tool_error(RuntimeError) -> ToolError` (a CoreError whose cause is the marker),
  `foreign_thrown_of(&CoreError)`, `port_error_thrown(&PortError)`. call_runner.rs rethrows the
  inner RuntimeError from a handler error, so createErrorResult gives `type` = the name. Used by
  `port_failure` (Failed arm) in cron.rs, escalate.rs, submit_result.rs, resolve_workflow_question.rs
  and list_workflow_runs.rs (shared: get/resume_workflow_run, and the t14 files that call it).
  Probe lanes/t7/port_error_probe.ts: `{"type":"Error","message":"port down","stack":"Error: port
  down\n at ..."}`; Rust now `{"type":"Error","message":"port down"}` (test impl_.rs
  `a_foreign_thrown_port_error_keeps_its_name`). DEVIATION: no `stack` (a JavaScript stack cannot
  exist in Rust).
- 3 CLOSED (R-T7-12): `ToolModelPort::model(&self) -> Option<Arc<dyn Model>>`, default `None`
  (additive: polybius chat_agent.rs and the webfetch test doubles compile unchanged);
  `ToolModelAdapter` returns its model. Gates removed (6): cron.rs `session_model_reference`;
  websearch.rs `PROVIDER_WEBSEARCH_TOOL_NAME`, `DEFAULT_MAX_USES`, the supported branch of
  `web_search_handler`, `stream_web_search`, `create_provider_native_web_search_contract`,
  `normalize_stream_error` (the gated bodies never compiled; fixed: ModelApiCallObservation from
  zc_contracts::telemetry, `operation: Some(ModelApiOperation::WebSearch)`, full struct literals
  for ModelInputMessage and ModelToolContract, args as a Map). `supports_native_web_search`
  EXISTS on zc_shared ModelPropertiesData (line 301): no WAITS ON, no request. Probes:
  cron_probe.ts `seen` (`{"model":"p/m","sessionId":"s"}`), websearch_probe.ts `noModel`/`noNative`;
  tests cron.rs `the_handlers_match_the_original`, websearch.rs
  `a_model_without_native_search_is_refused`. The streamed native path itself has no test (needs
  a scripted streaming model with native search; not probed).
- 4 CLOSED: read_pdf.rs `supports_images_for_execution` reads
  `context.model?.model()?.properties().input_format.supports_image` (the original's
  `context.model?.properties...`); gate removed. Probe lanes/t7/read_pdf_model_probe.ts
  (imageFalse code 10, imageTrue and noModel code 11); test `pages_follow_the_session_model_image_input`.
- Test helper: types.rs `#[cfg(test)] test_model::SessionModelPort` (TestRuntimeModel `p`/`m`,
  `with_properties`). list_workflow_runs.rs `ScriptedPort.get_task` now honours `throws`.
- Also: cron.rs `parse_as` uses `zc_schema::zod3::parse` (R-SCHEMA-1).
- GATES LEFT in lane t7 files: 9, all node_repl.rs. WAITS ON crates/zc-core/src/repl/node_repl_session.rs
  (`NodeReplSession`, `new`, `run`, `dispose`, `NodeReplRunResult`): the session map (line 38),
  `is_browser_surface_side_effect`, `is_auto_screenshot_trigger_command`, `get_session`,
  `dispose_node_repl_session`, `persist_browser_screenshot_paths`,
  `extension_for_image_mime_type`, `js_handler`; WAITS ON crates/zc-core/src/browser_client/index.rs
  (`setup_browser_runtime`): `build_injected_globals`.
- REQUESTS: owners of plan_mode.rs and skill.rs: their local `port_failure` Failed arm should use
  `crate::tool::types::foreign_thrown_tool_error(RuntimeError::named(name, message))` (same
  probe) if the original lets the port error through there.
- DIFFERENCE FOUND (not fixed): websearch.rs `web_search_handler` parses its input itself (min
  2 characters), the original's handler does not; the probe's query "q" therefore fails the
  Rust handler with tool_execution_failed. The test asks "qq".
- NOT DONE: the `formatStaleReadFileStateHint` probe (bash_read_file_state.rs).

## 0000000000. Run 15 (2026-12-21): all 19 skeletons written, 42 of 44 entries registered

- REGISTERED: 42 of the original's 44 built-in entries (the complete set; OffPeakCreate and
  OffPeakList stay out, R-T7-13). Un-gated in `handlers/index.rs`: ListWorkflowRuns,
  ResumeWorkflowRun, GetWorkflowRun, ListSavedWorkflows, SaveWorkflow, EvalWorkflowSnippet,
  FillWorkflowHole. Index test: count 42, `GATED` now empty.
- FILES (19 of 19 written whole and compiling): list_workflow_runs, resume_workflow_run,
  get_workflow_run (+ _format, _format_roster, _summary, _roster_output), list_saved_workflows,
  save_workflow (+ _description), eval_workflow_snippet (+ _description), fill_workflow_hole
  (+ _resolve, _splice, _description), bash_read_file_sources, bash_read_file_state, read_pdf.
- SHARED HELPERS in list_workflow_runs.rs (pub(crate)): `failed`, `port_failure` (bare port
  message, as cron.rs), `to_value`, `to_ordered_value` (serializes a contract struct with the
  original's object-literal key order), `convert` (serde re-read into a sibling type),
  `wire`, `RunToolSpec` + `run_tool_entry` (the shared entry shape of the four read/resume
  tools), and `#[cfg(test)] test_port::ScriptedPort` (a scripted DynamicWorkflowRunPort).
- PROBES (run on the original, every expected value of the new tests comes from them):
  lanes/t7/workflow_runs_probe.ts (lwr*, rwr*, gwr* with Date.now pinned to 100000),
  lanes/t7/saved_workflows_probe.ts (lsw*, swValidate*, ews* with durationMs pinned to 0,
  fwh*), lanes/t7/bash_read_probe.ts (src*, sel*, pdfSize*, pdfB64). Not probed (private in
  the original): `formatStaleReadFileStateHint` (test written from the source).
- WAITS ON gates (3):
  1. eval_workflow_snippet.rs `prepare_eval_workflow_snippet_approval`: needs a zc-dwf surface
     for `collectWorldRunCommands(createWorkflowProgram(code, SNIPPET_FACADE_DTS))` (lane t14).
     While absent the entry has no prepareApproval, so every call asks (never fewer asks).
  2. fill_workflow_hole_splice.rs `splice_hole_body_preview` and the body of
     fill_workflow_hole_resolve.rs `remember_fill_preview`: need a zc-dwf surface for
     `spliceHoleBody(script, collectSites(createWorkflowProgram(script)), holeId, body)?.text`
     (lane t14). While absent no preview is recorded and the approval asks without a display.
  3. read_pdf.rs `supports_images_for_execution`: needs the model's input-format properties
     on ToolExecutionContext (types.rs, lanes t1/t8). While absent it answers None (the
     original's answer without a model).
- REQUESTS: lane t14: the two zc-dwf compiler surfaces above. Owner of handlers/bash.rs: call
  `bash_read_file_state::apply_bash_read_file_state_effects` after the output is built (the
  original's bash.ts line 252); bash.rs is not a t7 file. Lane t1 (read.rs): route the PDF
  path through `read_pdf::read_pdf_file` and the format functions; read.rs carries its own
  PDF description line, which differs from the original's read-pdf.ts line.
- DEVIATIONS (each in its file's header): analyzer absent in SaveWorkflow is a CoreError
  "workflow execution is not available here" (the original has no such case); port
  stats/renders run sequentially instead of Promise.all; FillWorkflowHole resolve maps a
  throwing getTask to run_not_found; GetWorkflowRun/SaveWorkflow/EvalWorkflowSnippet/
  FillWorkflowHole outputs reordered to the original key order with `to_ordered_value`.

## 000000000. Run 14 (2026-12-21): R-T7-16 done, port-error deviation pinned

- R-T7-16 DONE (zc-contracts `interfaces/workflow_submit_port.rs`, now this lane's):
  `SubmitResultRequest.result` is `zc_json::Maybe<Value>` with `default` and
  `skip_serializing_if = "Maybe::is_absent"`. `submit_result.rs` reads the key from the parsed
  object (`SubmitResultInput.result` is an `Option`, which folds `null` into `None`): absent stays
  absent, `null` stays `null`. Probe lines `srSeen[2]` (no key) and new `srNullResult` /
  `srSeen[3]` (`"result":null`) are compared byte for byte in the test.
- Port errors pinned (lanes/t7/port_error_probe.ts): the original's handler rethrows the plain
  `Error` ("port down", no `type`); `execute` returns `success:false`,
  `error:{type:"Error",message:"port down",stack:"..."}`, no modelContent. Rust before: message
  "Error: port down" (PortError Display). Now `cron.rs`, `escalate.rs`, `submit_result.rs` map
  `PortError::Failed` to its bare message (`port_failure`, same as resolve_workflow_question.rs).
  Bytes that still differ: `type` is "tool_execution_failed" (ToolError = Box<CoreError>, tool/types.rs,
  lane t1/t8, has no plain-Error form) and there is no `stack`. Test
  `a_failed_port_call_keeps_the_port_message`.
- NOT STARTED: the 3 readers and the 15 workflow files (19 skeletons left, unchanged).

## 00000000. Run 13 (2026-12-09): stopped early by the coordinator (usage limit)

- `handlers/index.rs`: CreateWorkflow and AmendWorkflow un-gated (lane t14's entries);
  35 of 44 built-in entries registered; GATED list 7 names; index test expects 35.
- `submit_result.rs`: the test now passes the probe's own input `{}` (`srRejectEmpty`) and gets
  the probe's bytes. R-T7-14 is answered (R-SCHEMA-1, commit e3e8300). One deviation stays:
  `srSeen[2]` has no `result` key, but `SubmitResultRequest.result` (zc-contracts
  `interfaces/workflow_submit_port.rs`, not this lane) is a required `Value`, so the port sees
  JSON null. REQUEST R-T7-16 (owner of that file): make it `Option<Value>` with
  `skip_serializing_if = "Option::is_none"` to keep one to one.
- NOT DONE: item 3 (port-error probe), the 3 readers, all 15 workflow files (19 skeletons left).

## 0000000. Run 12 (2026-12-09): off_peak ruling, cron, submit_result, escalate, js, two readers

- `handlers/index.rs`: 33 of 44 built-in entries registered (was 26); the complete set is 42
  (OffPeakCreate and OffPeakList absent on purpose, ruling R-T7-13; test list `NEVER`;
  `include_off_peak: Some(true)` adds nothing). GATED list: 9 names, all workflow tools.
- DONE: `cron.rs` (CronCreate, CronList, CronUpdate, CronDelete; 2 tests, cron_probe.ts),
  `submit_result.rs` (1 test; `create_submit_result_tool_entry(Option<JsonSchema>)` is un-gated
  in the index branch), `escalate.rs` (1 test; both submit_escalate_probe.ts),
  `node_repl_model_content.rs` (1 test, node_repl_probe.ts), `read_video.rs`, `read_image.rs`
  (1 test each, readers_probe.ts).
- DONE EXCEPT GATED: `node_repl.rs` (2 tests). WAITS ON crates/zc-core/src/repl/node_repl_session.rs
  (`NodeReplSession` new/run/merge_response_meta/record_browser_screenshot/dispose,
  `NodeReplRunResult`, `NodeReplRunOptions`) and crates/zc-core/src/browser_client/index.rs
  (`setup_browser_runtime`, `BrowserRuntimeTransport`): the session maps, `get_session`,
  `build_injected_globals`, `dispose_node_repl_session`, `persist_browser_screenshot_paths`,
  `js_handler` and their three callees are written whole and gated in place. While absent the js
  entry is registered (off by default) and `js_handler_unavailable` checks the input, then fails
  with `configuration_error`.
- GATED in `cron.rs`: `session_model_reference` WAITS ON crates/zc-core/src/tool/types.rs
  (R-T7-12: `ToolModelPort` has no provider id / model id). While absent `create` gets no `model`.
- REQUEST R-T7-14 (owner of zc-contracts `tools/submit_result.rs` / zc_schema `unknown()`):
  `submit_result_input_schema().parse({})` fails "expected nonoptional" where zod's `unknown()`
  key accepts an absent `result` (probe line `srRejectEmpty`). The test passes `result: null`.
- REQUEST R-T7-15 (owner of `tool/handlers/read.rs`, lane t1): `read_image::read_image_file`,
  `read_image::infer_image_mime_from_path` and `read_video::read_video_file` now compile; Read's
  image and video branches can call them (read.rs still says "not ported yet").
- Port-error passthrough: every handler of this run maps a failed port call to
  `tool_execution_failed` with the port error's message (the original rethrows the value).
- NOT STARTED this run: read_pdf, bash_read_file_sources, bash_read_file_state and all 15
  workflow files (stopped at a finished file for context size).
- `./x test -p zc-core --lib tool::handlers::`: 132 passed 0 failed.

## 000000. Run 11 (2026-12-09, BRIEF-7 lean prompt): item 1 DONE

- `handlers/index.rs`: 25 of 44 built-in entries registered (was 22): ToolSearch, WebSearch,
  ListModels un-gated; GATED list 19 names; index tests pass.
- `tool_search.rs`: DONE (1 test, websearch_probe.ts `ts*`).
- `websearch.rs`: DONE EXCEPT GATED (2 tests). `stream_web_search`,
  `create_provider_native_web_search_contract`, `normalize_stream_error` and the supported
  branch of the handler are written whole and gated: WAITS ON crates/zc-core/src/tool/types.rs.
  REQUEST R-T7-12 (to the owner of tool/types.rs, lane t8/t1): `ToolModelPort` must expose the
  session `Model` (e.g. `fn model(&self) -> Arc<dyn Model>`; call_runner's ToolModelAdapter
  holds it), and zc-contracts `ModelProperties` needs `supports_native_web_search` (the field
  exists in zc-shared/zc-provider configs only). Until then every model takes the original's
  "Current model does not support native WebSearch" branch.
- `websearch_results.rs`, `websearch_support.rs`: DONE (tested through websearch.rs).
- `list_models.rs`, `model_reference.rs`: DONE (2 tests, list_models_probe.ts).
- `./x test -p zc-core --lib tool::handlers`: 95 passed 0 failed.
- `resolve_workflow_question.rs`: DONE, un-gated (26 of 44 entries; GATED 18). 1 test pinned by
  resolve_question_probe.ts (scripted fake port), compiled under `./x mine` but NOT RUN: the
  shared tree's test build broke mid-run in lane t5 files (runtime/methods/subagent.rs,
  background_notifications.rs; 64 errors), none in lane t7 files.
- NEXT: the other nine workflow tools, largest first (create-workflow.ts read to line 140, nothing
  written); their shared files (workflow-script-analysis etc.) first where a tool imports them.
  list-saved-workflows needs `saved-workflows/index.js`; list-workflow-runs and
  resume-workflow-run need `workflow-run-introspection.ts`.

## 00000. Run 10 (2026-12-08, BRIEF-6): steps 1-4 DONE

- `call_runner.rs`: DONE (1,367 lines, written whole then unwrapped; items in private module
  `runner`, `pub use runner::execute_tool_call`). `execute_tool_call(&deps,
  &Arc<BackgroundTaskTracker>, &call, Option<&ToolExecuteOptions>) -> Result<ToolExecutionResult,
  RuntimeError>`. Exercised by impl_.rs's end-to-end test (success path + registry miss).
- `impl_.rs`: DONE, no gates left; +1 test `one_call_runs_end_to_end_through_the_trait`
  (execute_e2e_probe.ts: events, order, result, not-found).
- Run 10 end: `./x test -p zc-core --lib tool::` 234 passed 0 failed; zc-core and polybius builds
  0 errors 0 warnings; clippy-mine clean; fmt-mine run.
- call_runner.rs deviations (also in its header): emit-event and working-directory adapters drop
  the deps' `Result`; `SessionStoreAdapter` narrows SessionStorePort; RuntimeClientMode ->
  ToolExecutionDeliveryKind by name; `ToolModelAdapter` newtype; ToolExecutionModelContext is
  `{supports_pdf}` from model.properties.inputFormat; a `retainExecution` throw is a caught
  panic; `AbortSignal.any` = fresh token linked to both; try/catch/finally = closure + drop
  guards; telemetry `finishFailed` gets `None` for `result.error` (no span is ever started);
  hooks get a default token when the options carry no signal.
- `result_serialization.rs`: `on_executor::{serialize_output (reaches the screen's core; no
  artifact write), append_hook_additional_contexts (string + structured-block paths, CUA
  credential filter; CUA image branch and tool_reference projection not ported)}`; +1 test
  (hook_append_probe.ts, 5 cases).
- NEXT: R-T7-5 (background-task waiter), not started.
- `tool/handlers/deferred_tool_call.rs`: DONE (`deferred_tool_call_entry()`); DeferredToolCall
  un-gated in `handlers/index.rs` (22 of 44 entries; index tests updated, 4 pass).
- `tool/deferred_call.rs`: DONE, un-gated, 1 test (deferred_probe.ts, 8 resolutions). R-T7-11 closed.
- `result_display.rs`: `pub mod on_executor` added (`create_mcp_tool_display`,
  `create_mcp_tool_display_for`, `create_tool_result_display_with(name, output,
  CreateToolResultDisplayOptions{official_cua, mcp})`, every branch); +1 test (callees_probe.ts).
- `mcp/image_normalization.rs`: `pub mod on_executor::has_official_cua_frame_authority`; +1 test
  (structural refusals; zc_cua's `is_official_cua_image_ref_text` is a stub returning false).
- NEXT: `result_serialization::on_executor::{serialize_output, append_hook_additional_contexts}`,
  then unwrap call_runner.rs, then impl_.rs.

## 0000. Run 9 (2026-12-07, BRIEF-5)

Step 1 (compiled, clippy and fmt clean, tests pinned by `small_callees_probe.ts`):
- `embedded_search/shell.rs`: DONE (1 test). `should_inject_embedded_search_bash_prelude() ->
  bool`, `supports_embedded_search_shell_selection(Option<&ExecutionShellSelection>) -> bool`.
- `embedded_search/capability.rs`: DONE (1 test). FOR LANE t5:
  `crate::embedded_search::capability::resolve_embedded_search_branch_capability(input:
  ResolveEmbeddedSearchBranchCapabilityInput { bash_available: bool,
  embedded_search_branch_enabled: Option<bool> }) -> EmbeddedSearchBranchCapabilityDecision {
  reason, use_embedded_search_branch }` (exactly the shape `methods/embedded_search_branch.rs`
  is written against); also `evaluate_embedded_search_branch_capability(Context)`.
- `tool/model_contract.rs`: DONE (1 test). `resolve_tool_entry_model_contract(&Arc<ToolEntry>,
  &ToolExecutionModelContext) -> Arc<ToolEntry>` (same Arc when no resolver),
  `project_tool_model_contract(ModelToolContract, Option<&ToolEntry>, &ToolExecutionModelContext)
  -> ModelToolContract`. Deviation: the port's resolver returns `ToolModelContract`, not
  `| undefined`; the undefined case is the empty projection.
- `tool/deferred_call.rs`: type `ResolvedDeferredToolCall { call, error: Option<ToolError> }`
  compiles; `resolve_deferred_tool_call(&call, Option<&ToolSearchExecutionContext>, &dyn
  ToolRegistry)` written whole, gated in place, WAITS ON
  `crate::tool::handlers::deferred_tool_call::deferred_tool_call_entry` (request R-T7-11).
- `tool/index.rs`: DONE (barrel: executor, handlers' three names, registry, scheduler, types).
- Run 9 stopped by the coordinator (usage limit) before step 2. `call_runner.rs` is STILL a
  one-line skeleton (call-runner.ts read whole, nothing written). `impl ToolExecutor` still gated.
  Last checks: `./x mine -p zc-core` 0 errors 0 warnings; clippy-mine clean; fmt-mine run; tests
  `embedded_search` 4 passed, `model_contract` 1 passed. Full `tool::` run NOT done this run.
- Found for step 2 (next run): besides R-T7-11, execute_tool_call_impl needs (a)
  `has_official_cua_frame_authority` (mcp/image_normalization.rs, lane t2, not ported: request
  to write); (b) the original's `serializeOutput(deps, output, entry, trace, id, signal)` and
  `appendHookAdditionalContexts` (result-serialization.ts 47-300) in
  `result_serialization::on_executor` (the screen's `serialize_output(output, entry)` differs);
  (c) `createMcpToolDisplay` and `createToolResultDisplay(name, output, {mcp, officialCua})` in
  `result_display::on_executor`. Type gaps to bridge when building ToolExecutionContext:
  deps.emit_event (returns Result) vs ToolEventEmitter (unit), SetWorkingDirectory vs
  WorkingDirectorySetter, SessionStorePort vs ToolSessionStore, RuntimeClientMode vs
  ToolExecutionDeliveryKind, ToolExecutionModelContext is `{supports_pdf}` (not `{model}`).
  Adapter newtype for ToolModelPort: max_output_tokens = option_specs().max_output_tokens.max;
  generate_text via Model::generate_text with auxiliary_model_options (pattern:
  polybius/src/chat_agent.rs EndpointModel).

## 000. Run 8 (2026-12-07, BRIEF-4): step 1 DONE

- `permission_response.rs`: screen code untouched; added `pub mod on_executor` with
  `PermissionFlowResult { Allowed{execution_input, permission_wait_ms, input_adjustments},
  Denied(Box<ToolExecutionResult>) }`, `PermissionResponseTransition`,
  `interpret_permission_response(InterpretPermissionResponseParams{deps, tool_call, entry, input,
  mode, decision: &PermissionDecisionResult, outcome: &PermissionResponderRaceOutcome,
  request_id}) -> Result<_, Box<CoreError>>` (reuses the file's `validate_permission_response`).
  +1 test (response_capability_probe.ts, 9 transitions). R-T7-8 closed.
- `permission_capability.rs`: added `pub mod on_executor` with
  `resolve_runtime_permission_capability(entry, &input, &context)` (calls the entry's resolver,
  then the existing merge, sets the entry's capability group), `resolve_tool_call_capability_flags
  (deps, entry, input) -> ToolCallCapabilityFlags`, `resolve_runtime_permission_context(deps)`.
  +1 test (same probe). R-T7-9 closed.
- `permission_flow.rs`: DONE, unwrapped, +1 test (permission_flow_probe.ts, 6 cases). Export
  `resolve_tool_permission(ResolveToolPermissionInput{..}) -> on_executor::PermissionFlowResult`.
- `impl_.rs`: `authorize_app_tool` un-gated (compiles).
- `./x test -p zc-core --lib tool::executor::` 68 passed 0 failed; polybius 0 errors.
- `batch_runner.rs` (step 3 file): DONE, +2 tests (batch_runner_probe.ts). Exports
  `execute_tool_batch(&deps, &ExecuteToolCall, &[call], Option<&ToolBatchExecuteOptions>)`,
  `execute_tool_schedule(deps, ExecuteToolBatch (Arc closure), Vec<call>, ToolSchedule,
  Option<ToolBatchExecuteOptions>) -> Box<dyn ToolScheduleRun>` (struct `ToolScheduleGroups`).
  The gated `execute_batch` / `execute_schedule` bodies in impl_.rs already match these.
- `impl ToolExecutor for ToolExecutorImpl` does NOT compile yet: `execute` waits on
  call_runner.rs, whose first steps call `resolveDeferredToolCall` (tool/deferred_call.rs),
  `resolveToolEntryModelContract` (tool/model_contract.rs) and
  `resolveEmbeddedSearchBranchCapability` (embedded_search/capability.rs): all three one-line
  skeletons of lanes t1/t3 (request R-T7-10). `create_tool_executor(..)` does NOT coerce to
  `Arc<dyn ToolExecutor>` yet.
- call_runner.rs: still a skeleton (run 8 read lines 1-210 of call-runner.ts only). Next run:
  write it whole, wrapped; unwrap the items that need none of the three files (helpers such as
  `isEmptyToolName`, the not-found branch, the ToolModelPort adapter newtype of BRIEF-2) and
  keep `execute_tool_call` / `execute_tool_call_impl` gated with WAITS ON R-T7-10's paths.
  result_display.rs (now this lane's) lacks `createMcpToolDisplay`, which call-runner.ts needs:
  add it in an `on_executor` module.
- Run 8 end: `./x test -p zc-core --lib tool::` 223 passed 0 failed; whole zc-core build and
  polybius 0 errors 0 warnings; clippy-mine and fmt-mine clean.
- Run 8 deviations: permission_flow.rs maps the `Box<CoreError>` of `prepare_permission_input`,
  the recheck and `interpret_permission_response` into `RuntimeError` (`*error`); the rule
  policy's `suggested_permission_updates` is a required trait method in the port (optional
  `?.()` in the original); a thrown non-CoreError (or a cancellation) becomes "Permission request
  failed". The port's `PermissionToolCapability` holds only the permission fields, not the whole
  metadata spread (name, description, timeouts) of the original's capability object.

## 00. FOR LANE t6: `register_built_in_tools` COMPILES (2026-12-07, run 7)

`crate::tool::handlers::index::register_built_in_tools(registry: &dyn ToolRegistry, options:
RegisterBuiltInToolsOptions)` (also `crate::tool::handlers::{register_built_in_tools,
RegisterBuiltInToolsOptions, built_in_tools, is_dynamic_workflow_tool_name}` through
`pub use index::*`). NOT `crate::tool::registry::...`. Every flag of the options is
`Option<bool>` (the original's three states: Skill is dropped only for `Some(false)`, the
dynamic-workflow tools only for `include_dynamic_workflow == Some(false)`, the rest unless
`Some(true)`); `allowed_tools`/`disallowed_tools: Option<Vec<String>>`, `submit_result_schema:
Option<JsonSchema>`, `bash_timeout_policy: Option<BashTimeoutPolicy>`; `#[derive(Default)]`.
`built_in_tools()` builds 21 of the original's 44 entries; 23 are gated in place (`#[cfg(any())]`
+ WAITS ON) because their handler files have no entry function yet: ToolSearch
(tool_search.rs), DeferredToolCall (deferred_tool_call.rs), WebSearch (websearch.rs),
CronCreate/CronList/CronUpdate/CronDelete (cron.rs), OffPeakCreate/OffPeakList (off_peak.rs),
submit_result (submit_result.rs, also `create_submit_result_tool_entry`), escalate
(escalate.rs), js (node_repl.rs, also `create_js_tool_entry`), CreateWorkflow, AmendWorkflow,
SaveWorkflow, EvalWorkflowSnippet, ListWorkflowRuns, GetWorkflowRun, ResumeWorkflowRun,
ResolveWorkflowQuestion, FillWorkflowHole, ListSavedWorkflows, ListModels (their snake-case
files). Tests: 4 (index_probe.ts, 8 option sets + the list + isDynamicWorkflowToolName).

## 0. FOR LANES t5 AND t6: `create_tool_executor` COMPILES (2026-12-07, run 6)

`crate::tool::executor::impl_::create_tool_executor(options: ToolExecutorOptions) ->
Arc<ToolExecutorImpl>` (also `crate::tool::executor::{create_tool_executor, ToolExecutorImpl}`
through the barrel executor.rs and mod.rs). The options type is the original's name,
`crate::tool::executor::types::ToolExecutorOptions`; there is NO `CreateToolExecutorOptions` and
NO `tool::executor::index` module (lane t6's runtime_tools.rs and project_memory_agent.rs name
both: use the names above). `Arc<ToolExecutorImpl>` coerces to `Arc<dyn ToolExecutor>` only when
`impl ToolExecutor for ToolExecutorImpl` compiles, which WAITS ON call_runner.rs, batch_runner.rs,
hook_flow.rs, permission_flow.rs (this lane). Compiling now: `ToolExecutorImpl::new(options)`,
`.deps()`, `.track_external_background_task(..)`.

## 1. State of the files (2026-12-02, end of run 4)

Legend: `done` = zero diagnostics of mine (`./x mine` + `./x clippy-mine`), `./x fmt-mine`, its
tests pass (`./x test -p zc-core --lib <module>`); `written, wrapped` = whole body inside
`#[cfg(any())] mod unverified { ... }`, not compiled, header line `WAITS ON:` names the missing
item; `skeleton` = one line.

| file | state |
|---|---|
| tool/executor/utils.rs | done (2 tests, batch1 probe) |
| tool/executor/display_text.rs | done (1 test, batch1 probe) |
| tool/executor/workflow_published_artifacts.rs | done (4 tests, batch1 probe) |
| tool/executor/workflow_artifact.rs | done (3 tests, batch1 probe) |
| tool/executor/bash_result_display.rs | done (4 tests: tests/bash-output-display.test.ts + probe) |
| tool/executor/validation.rs | done, whole file (run 5; 2 tests: validation_probe.ts + unwrap_probe.ts, the 8 validate* answers) |
| tool/executor/create_workflow_display.rs | done (1 test, batch2 probe; `fill` dropped, section 6) |
| tool/executor/workflow_observation_display.rs | done (2 tests, batch2 probe: all six cards) |
| tool/executor/timeout.rs | done (7 tests: the 4 ToolDeadline cases of tests/tool-deadline.test.ts, timeout_probe, the abort link) |
| tool/executor/permission_responder_race.rs | done (9 tests: the nine unit cases of tests/permission-responder-race.test.ts) |
| tool/executor/permission_rules_persistence.rs | done (1 test: tests/group-permission-isolation.test.ts case 1) |
| tool/executor/telemetry.rs | done (no test: no behaviour, PORTING section 7; always `execute(None)`) |
| tool/executor/approval_gate.rs | done (run 5; 1 test: the 6 answers + warning of unwrap_probe.ts "approval") |
| tool/executor/permission_input_adjustments.rs | done (run 5; 1 test: 4 outcomes + 2 log lines of unwrap_probe.ts "adjust"; the Rejected arm is not exercised) |
| tool/executor/memory_file_permission.rs | done (run 5; 1 test: 17 answers of leaf_probe.ts) |
| tool/executor/model_status_sink.rs | done, NO test (run 5; compiles, clippy/fmt clean; no probe: needs a fake `Model` and a `ModelNetworkStatusEvent`, left for the call_runner tests) |
| tool/executor/permission_input_recheck.rs | done (run 6; 1 test: 5 cases of recheck_probe.ts, default PermissionService, glob entry, none/ask/deny/allow rules) |
| tool/executor/executor.rs | done (run 6; barrel, unwrapped) |
| tool/executor/impl_.rs | done except gated items (run 6; 1 test: 6 option sets of impl_probe.ts). Compiling: `ToolExecutorImpl` (struct, `new`, `deps`, `track_external_background_task`), `create_tool_executor`, private `background_task_tracker_deps`. Gated in place: `authorize_app_tool` (WAITS ON hook_flow.rs, permission_flow.rs), `execute` (call_runner.rs), `execute_batch`, `execute_schedule` (batch_runner.rs), `impl ToolExecutor` (all four). The gated bodies assume: `execute_tool_call(&deps, &Arc<BackgroundTaskTracker>, &call, Option<&ToolExecuteOptions>)`, `execute_tool_batch(&deps, &dyn Fn(&call, Option<&ToolExecuteOptions>) -> Result<..>, &[call], Option<&ToolBatchExecuteOptions>)`, `execute_tool_schedule(deps, Arc<dyn Fn(&[call], Option<&ToolBatchExecuteOptions>) -> Result<..>>, Vec<call>, ToolSchedule, Option<ToolBatchExecuteOptions>) -> Box<dyn ToolScheduleRun>`; adjust them to the runners when those are written |
| tool/executor/hook_flow.rs | done (run 6; 3 tests: hook_flow_probe.ts, 6 folds + 2 formats, 10 PermissionRequest mappings + the input handed to the runner, PreToolUse/PostToolUse/2 failure inputs, no-runner answers). Exports: `run_pre_tool_use_hooks(&deps, &call, &input, &entry, mode, &trace, &cancel) -> Result<HookRunResult, RuntimeError>`, `run_permission_request_hooks(RunPermissionRequestHooksInput{deps, tool_call, input, request_id, permission_decision, mode, trace_context, cancel}) -> Result<Option<PermissionBrokerResult>, RuntimeError>`, `run_post_tool_use_hooks(&deps, &call, &input, &output, Option<&str>, &trace, &cancel)`, `run_post_tool_use_failure_hooks(&deps, &call, &input, &(dyn Error + 'static), &trace, &cancel)`, `apply_pre_tool_permission_decision(&decision, &hook_result, mode)`, `format_hook_additional_contexts(&[String])` |
| tool/handlers/index.rs | done (run 7; 4 tests, index_probe.ts; 21 of 44 entries, 23 gated, section 00) |
| tool/executor/permission_request.rs | done (run 7; 4 tests, permission_request_probe.ts: sync broker, registered broker, broker failure, pre-cancelled). Export: `request_permission_response(RequestPermissionResponseParams{deps, tool_call, input, decision, mode, request_id, trace_context, suggested_permission_updates, approval: Option<&PermissionRequestApproval>, run_hooks, signal}) -> Result<PermissionResponderRaceOutcome, RuntimeError>` |
| tool/executor/permission_flow.rs | written, wrapped (run 7). WAITS ON permission_response.rs (lane t3, R-T7-8: `Denied` must carry `ToolExecutionResult`; interpret must take the race outcome). Export when unwrapped: `resolve_tool_permission(ResolveToolPermissionInput{deps, tool_call, entry, execution_input, pre_tool_hook_result, mode, trace_context, signal, telemetry, prepared_context}) -> PermissionFlowResult` |
| tool/executor/call_runner.rs, batch_runner.rs | skeleton (one line); NEXT after permission_flow unwraps; see section 3 |
| hooks/workspace_hook_trust_types.rs | done (types only) |
| hooks/workspace_hook_policy.rs | done (exercised by the coordinator tests) |
| hooks/workspace_hook_trust_evaluation.rs | done (exercised by the coordinator tests) |
| hooks/workspace_hook_telemetry.rs | done (2 tests, batch1 probe) |
| hooks/workspace_hook_trust_records.rs | done (1 test, tests/workspace-hook-trust-domain.test.ts) |
| hooks/workspace_hook_trust_coordinator.rs | done (5 tests, tests/workspace-hook-trust-domain.test.ts) |
| hooks/workspace_hook_trust_domain.rs | done (barrel) |
| hooks/workspace_hook_runtime_admission.rs | done (8 tests: 6 admission cases + run 4's 2 configured-runner cases of tests/workspace-hook-runtime-admission.test.ts whose hook is blocked before its callback; section 6 lists the cases not ported) |
| hooks/display_metadata.rs | done (2 tests, batch1 probe) |
| hooks/configured_runner_input.rs | done (3 tests, batch1 probe; run 4 re-wrapped its uneven `//!` lines) |
| hooks/workspace_hook_review_flow.rs | done (6 tests: all of tests/workspace-hook-review-flow.test.ts) |
| hooks/output.rs | done (3 tests, batch3 probe) |
| hooks/runner_helpers.rs | done (2 tests, batch3 probe; run 4 split out `hook_admission_failed_closed`, section 6) |
| hooks/session_mailbox.rs | done (1 test, batch3 probe) |
| hooks/runner.rs | done (9 tests: the 4 InMemoryHookRunner cases of tests/hook-runner-lifecycle.test.ts, the 3 cases of tests/hook-runner-dispatch-admission.test.ts, diagnostics/failures/emit errors and the tool-event fields; every payload pinned by batch4_probe; repeated 6 times, stable) |
| hooks/configured_runner_callback.rs | done (2 tests: 15 execution results pinned by batch4_probe; the lifecycle case "carries stderr diagnostics") |
| hooks/configured_runner.rs | done (2 tests: 6 registrations, their order, admissions and descriptors pinned by batch4_probe; the lifecycle case "emits actual configured path, protocol, timeout, and redacted full command" with a cancelled signal) |
| hooks/index.rs | done (barrel) |

Run 6 (2026-12-07): +5 lane tests (permission_input_recheck 1, impl_ 1, hook_flow 3);
`./x test -p zc-core --lib tool::executor::` 61 passed, 0 failed; whole zc-core build 0 errors
0 warnings at the last check; clippy-mine and fmt-mine clean.
Run 5: 85 lane t7 tests (+4: validation 1, approval_gate 1, permission_input_adjustments 1,
memory_file_permission 1); `./x test -p zc-core --lib tool::executor::` 55 passed before
memory_file_permission, which passed alone (1/1).
Run 4: 81 lane t7 tests pass (`./x test -p zc-core --lib hooks::` 46, all lane t7's;
`tool::executor::` 52, of which 35 are lane t7's).

## 2. Probes

Run from `lanes/t7/scratch` by absolute path (a relative path is not found):
`../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/<probe>.ts`.
- `batch1_probe.ts`: utils, display_text, workflow_published_artifacts, workflow_artifact,
  bash_result_display, workspace_hook_telemetry, display_metadata, configured_runner_input.
- `validation_probe.ts`: the five branches of `getInitialInputValidationModelContent`.
- `batch2_probe.ts`: createCreateWorkflowDisplay and the six observation cards.
- `timeout_probe.ts`: executeWithTimeout's errors, resolveTimeoutMs.
- `batch3_probe.ts`: processHookOutput, mergeHookRunResult, runner-helpers, session mailbox.
- `recheck_probe.ts` (run 6): recheckPermissionHookModifiedInput, glob entry, 5 rule sets.
- `impl_probe.ts` (run 6): createToolExecutor's deps defaults over 6 option sets.
- `hook_flow_probe.ts` (run 6): every hook-flow function (fake runner, timestamps masked).
- `batch4_probe.ts`: InMemoryHookRunner lifecycle payloads (ids, times masked), the configured
  callback's results through a fake execution port (its stdin goes to `ref/tmp`, the TMPDIR of
  `./x js`), the configured runner's registrations. Output is about 31 KB: grep it.

## 3. Next steps (in this order)

Run 7 end (2026-12-07): index.rs and permission_request.rs done; permission_flow.rs written and
wrapped, waiting on R-T7-8 (lane t3). `./x test -p zc-core --lib tool::` 218 passed, 0 failed;
whole build 0 errors 0 warnings; clippy-mine and fmt-mine clean. Next: when R-T7-8 lands,
unwrap permission_flow.rs (probe it like permission_request_probe.ts), un-gate
`authorize_app_tool`; then call_runner.rs (821 TS lines, read in parts; holds the ToolModelPort
adapter newtype of BRIEF-2's ruling), un-gate `execute`; batch_runner.rs; the trait impl.
call_runner.rs can be written and wrapped before R-T7-8 lands (it calls resolve_tool_permission).
permission_request.rs note: the Rust broker port blocks, so publishing hangs on the
`on_registered` callback; a broker that never calls it is published when its call returns and
the hooks start only then (documented in the file header).

Run 6 end (2026-12-07): next is permission_request.rs (TS 138 lines; needs
hook_flow::run_permission_request_hooks, done), then permission_flow.rs (338), call_runner.rs
(821; holds the ruling's private `ToolModelPort` adapter newtype around the status-sink-wrapped
`Arc<dyn Model>`, see BRIEF-2.md), batch_runner.rs (162). After each, un-gate the methods of
impl_.rs that waited on it (authorize_app_tool: hook_flow done + permission_flow; execute:
call_runner; execute_batch/execute_schedule: batch_runner; then the `impl ToolExecutor` block).
Rule seen in the crate: no `#[allow(clippy::too_many_arguments)]` anywhere; a function of more
than 7 positional TS parameters takes an input struct (`RunPermissionRequestHooksInput`).

Run 5 (2026-12-07): ruling of the coordinator (lanes/RUNTIME-CYCLE-2026-12-07.md last section):
a runtime method is called as the callee file's free function with the runtime as its first
argument (e.g. `crate::runtime::methods::events::append_event(runtime, ..)`), never through a
trait on `AgentRuntime`; a function whose callee is still gated stays gated with `WAITS ON:
<path of the free function>`; the compiling free functions are listed at the top of
lanes/t5/STATUS.md. Test helpers shared by every executor test: `crate::tool::executor::
permission_rules_persistence::tests::{bare_deps, RecordingLogger, probe_trace}`.
Order now: unwrap permission_input_recheck.rs; then hook_flow, permission_request,
permission_flow, call_runner (wraps `context.model` with model_status_sink; NOTE
`ToolExecutionContext.model` is `Arc<dyn ToolModelPort>` while the deps hold `Arc<dyn Model>`
and no adapter exists: that line stays gated with a WAITS ON for one), batch_runner, impl_,
executor.rs. The text below is run 4's list, still valid for those files.

State of the items other lanes owe (checked 2026-12-02, end of run 4): still one-line
skeletons: `runtime/methods/runtime_model.rs` (t5), `tool/json_schema.rs`,
`tool/input_validation_model_content.rs`, `tool/tool_input_validation_issues.rs`,
`memory/memory_file_path.rs` (t8). `ToolEntry` (tool/types.rs) lacks the R-T8-1 fields
`prepare_approval`, `apply_input_adjustments`, `resolve_input`,
`resolve_permission_rule_policy`, `resolve_permission_capability`, `retain_execution`;
`ToolExecutionResult` lacks `display`, `serialization`, `performance`; `ToolExecutionContext`
lacks the ports listed in R-T8-1. Done and usable: `tool/executor/types.rs`, `errors.rs`,
`events.rs` (t5), `permission/broker.rs`, `tool/registry.rs`, `errors/error_payload.rs`,
`tool/input_normalization.rs` (t8).

1. Write wrapped with `WAITS ON:` (read each TS file in parts): hook_flow (239), then
   permission_request (138; needs hook_flow's `runPermissionRequestHooks`, `events.rs`
   `emit_permission_requested`, `permission_responder_race`, the broker's `request_permission`
   with `registered` and `claimResponse`), memory_file_permission (86; WAITS ON
   memory_file_path.rs), permission_input_recheck (84), model_status_sink (51; WAITS ON
   runtime_model.rs), permission_flow (338), call_runner (821), batch_runner (162), impl_
   (191; `createToolExecutor`, which lane t5's runtime constructor waits on).
2. When R-T8-1 lands: unwrap approval_gate.rs and permission_input_adjustments.rs (each one
   at a time; tests from a probe of `resolveToolApproval` / `applyPermissionInputAdjustments`).
3. validation.rs: its five wrapped functions still wait on `tool/json_schema.rs` and
   `tool/input_validation_model_content.rs`.

## 4. For lane t5

Run 5: `create_tool_executor` is NOT written yet (impl_.rs is a skeleton). New compiling
exports: `validation::{validate_output, validate_input, validate_initial_model_tool_input}`
(`-> Result<(), ToolError>` / `Option<ToolError>`), `approval_gate::{resolve_tool_approval(&deps,
&call, &entry, &input, &trace) -> ResolvedToolApproval}`,
`permission_input_adjustments::{apply_permission_input_adjustments(options) ->
PermissionInputAdjustmentOutcome, build_tool_input_resolution_context(&deps)}`,
`memory_file_permission::{apply_memory_file_permission, targets_memory_file}`,
`model_status_sink::{create_tool_model_status_sink(&ToolModelStatusSinkContext) ->
Option<Arc<dyn ModelStatusSink>>, with_default_tool_model_status_sink(Option<Arc<dyn Model>>,
Option<Arc<dyn ModelStatusSink>>) -> Option<Arc<dyn Model>>}`.

- `crate::hooks::configured_runner::create_configured_hook_runner(&ConfiguredHookRunnerOptions)
  -> Option<Arc<dyn HookRunner>>`, `crate::hooks::runner::{InMemoryHookRunner (new(Option<
  HookRunnerOptions>), register(&self, HookRegistration), run), create_in_memory_hook_runner}`,
  re-exported by `crate::hooks` (index.rs). The runner implements `HookRunner`.
- `crate::tool::executor::permission_rules_persistence::{load_project_permission_ruleset(&deps)
  -> Result<Option<PermissionRuleset>, RuntimeError>, persist_project_permission_updates,
  apply_granted_permission_updates(ApplyGrantedPermissionUpdatesOptions) ->
  Option<ToolExecutionResult>}`; `crate::tool::executor::telemetry::run_tool_call_with_telemetry`.
- Earlier: `WorkspaceHookRuntimeAdmissionPort`, `summarize_input`,
  `get_initial_input_validation_model_content` (see run 3).

## 5. Requests

- R-T7-1: a general `sha256_hex(&[u8]) -> String` reachable from zc-core (see run 3).
- R-T7-2 (lane t8 / coordinator): lane t7's remaining executor files need R-T8-1's fields of
  `ToolEntry` (`prepare_approval`, `apply_input_adjustments`, `resolve_input`,
  `resolve_permission_rule_policy`, `resolve_permission_capability`, `retain_execution`),
  `ToolExecutionResult` (`display`, `serialization`, `performance`) and `ToolExecutionContext`
  (the ports). Nothing new beyond R-T8-1; this records which of them block lane t7.
- R-T7-3 (owner of contracts `hooks/index.rs`): `HookExecutionDescriptor` serializes in its
  declaration order (clientVisible, sourceKind, sourcePath, executionType, executionMode,
  commandDisplay, ...); the original's descriptor builders write sorted keys. runner.rs sorts
  the keys when it puts a descriptor into an event payload; other writers of the type (if any)
  would differ from the original's bytes.

- R-T7-4 (lane t6, run 6): runtime_tools.rs and project_memory_agent.rs import
  `crate::tool::executor::index::{CreateToolExecutorOptions, create_tool_executor}`. Neither
  `tool::executor::index` nor `CreateToolExecutorOptions` exists (the original has
  `executor.ts` and `ToolExecutorOptions`). Use `crate::tool::executor::{create_tool_executor,
  ToolExecutorOptions}`; it returns `Arc<ToolExecutorImpl>`.
- R-T7-5 (lane t2/t3 owner of background_tasks.rs, run 6, low priority): the tracker's deps
  differ from the executor's (`ToolEventEmitter` returns nothing, its own policy input with
  `Option` scope, `BackgroundTaskNotificationRequest` vs the executor's command); impl_.rs adapts
  them. A direct waiter cannot be given: the contracts `ExecutionPort` has no
  `waitForBackgroundTask`, so tracking from the executor polls once a second.

## 6. Deviations from one to one

- utils.rs: `previewHookValue`'s `catch` has no counterpart (JSON cannot be circular or BigInt).
- workflow_published_artifacts.rs, workflow_artifact.rs: anonymous TS return shapes are named
  structs; `primary?: true` is a `bool`; untrusted numbers are `f64` printed with `to_js_string`;
  the manifest `version` serializes through `session_events::js_number` (1.0 prints `1`).
- bash_result_display.rs: the streaming `TextDecoder` cut is the longest char-boundary prefix of
  the first 150,000 bytes (the probe confirms 149,998 bytes for the multibyte case).
- validation.rs: `isSafeParseSchema` is the `Option<Schema>`; `error: Error` is
  `&(dyn Error + 'static)` and `isCoreError` a downcast.
- workspace hook files: object parameters are input structs (`...Input<'a>`); `evaluateSnapshot`
  takes the snapshot itself; throws are `ContractsError`; `getPolicy` returns `Result`; listener
  identity is `Arc::ptr_eq`; JS `Map`/`Set` whose order is invisible are `HashMap`/`HashSet`.
- workspace_hook_runtime_admission.rs: one mutex, one critical section per stretch between
  awaits; logger and `onAdmissionStateChanged` run after the lock as collected effects, in the
  TypeScript's order; `ready` is a blocking closure; `activate` fails only with the abort
  reason; `evaluateDispatch`/`replaceSnapshot` return `Result`; `getCurrentSnapshot` returns a
  clone. Not ported tests: the configured-runner cases that RUN a hook ("only the exact
  persistent digest", "revoke and policy hot deny", "mixed-source lifecycle order", "toggle
  rebuild", "initially disabled declaration", "rewritten declaration", the SessionStart guard
  cases), because the configured callback writes its stdin transcript under
  `std::env::temp_dir()` (`/tmp` for `./x test`); "evaluateSnapshot throws during activate"
  (vi.spyOn, no seam).
- The coordinator calls the policy provider's `get_policy` inside its critical section.
- create_workflow_display.rs: the `fill` block does not reach the payload (the contracts schema
  is `.strict()` without `fill`; the original is inconsistent with itself).
- display_metadata.rs: `expandDisplayValue` is `Option<&dyn Fn(&str) -> String>`.
- configured_runner_input.rs: `createCompatibleHookStdin` takes its temp root
  (`create_compatible_hook_stdin_in`); `cleanup` is a method; `expandPluginVariables` returns
  `Result<String, Box<CoreError>>`; the contracts `HookConfig` is converted to the shared
  `WorkspaceHookDefinition`; `timeoutMs` of the contracts hooks is integer milliseconds.
- workspace_hook_review_flow.rs: the registry takes the clock; the flow is an `Arc` handle;
  `result(cancel)` waits on a Latch; a parse failure inside the timer is dropped.
- timeout.rs: `ToolDeadline` takes the clock; `abort(error)` is `cancel(CancelReason::Timeout)`;
  a handler result after the token fired yields to the abort listener; a panicking handler
  settles with `tool_execution_failed` "Tool handler panicked: ...".
- permission_responder_race.rs: responders on registry threads; the loser is cancelled with
  `CancelReason::Superseded`; the error type is a type parameter.
- runner_helpers.rs: `HOOK_TIMEOUT_ABORT_REASON` is the text of `CancelReason::Other`; a
  panicking admission closure fails closed with the original warning. Run 4: the `catch` body
  is the `pub(crate) fn hook_admission_failed_closed` (Rust only), also used by
  configured_runner.rs when the workspace dispatch gate reports an `Err`.
- session_mailbox.rs: a drain `PortError` becomes a `RuntimeError`.
- runner.rs (run 4): registrations behind one lock (`register(&self)`); a run copies the list
  first, as `filter` does; a clone shares the list and runs the async hook on a registry
  thread; a callback runs on its own registry thread, the caller waits on a `Deferred`; a
  callback result that arrives after the abort yields to the abort listener (JavaScript runs
  it inside `abort()`; zc-rt wakes waiters first: this race failed 2 of 4 runs of `hooks::` before
  the check, 0 of 6 after it); the timer is the system clock's `schedule` (no clock option); a panicking callback
  settles as "Hook callback panicked: ..."; `emitHookEvent`'s eight common arguments are one
  `HookEventTarget`; the descriptor in a payload has its keys sorted (R-T7-3).
- configured_runner_callback.rs (run 4): `execution` is `ConfiguredHookExecution`; the
  `PortError` of the port and an io error of the stdin directory become `RuntimeError`s; a
  failing cleanup replaces the result (`finally`); zod 3 `safeParse` + typed decode;
  `JSON.parse` is serde_json (refuses a lone surrogate escape). The execution request the
  callback builds is printed by batch4_probe but NOT compared by a test (building it writes
  the stdin transcript under the system temporary directory): unverified.
- configured_runner.rs (run 4): returns `Option<Arc<dyn HookRunner>>`; `Object.entries(events)`
  walks the contracts struct's field order (only orders hooks of different events against
  each other, which a run never compares); the workspace gate's `Err` closes through
  `hook_admission_failed_closed`; the inline registration input is a struct.
- permission_rules_persistence.rs (run 4): store errors are `RuntimeError`s;
  `applyGrantedPermissionUpdates` takes an options struct and returns the `Option`.
- telemetry.rs (run 4): no span is ever started (PORTING section 7).
- Lines over 100 columns remain only inside string literals of tests (rustfmt cannot split).
- validation.rs (run 5): `entry.outputSchema` / `inputSchema` are the declaration's maps,
  passed as `Some(..)`; a private `context([..])` builds the error context in key order.
- memory_file_permission.rs, permission_input_recheck.rs (run 5): `Result<_, ToolError>`
  because the memory path resolvers return one (the original throws); object parameters are
  structs. The recheck calls `entry.resolve_permission_capability` itself because the port's
  `resolve_runtime_permission_capability` takes the runtime capability.
- model_status_sink.rs (run 5): the ambient `getCurrentModelInvocationContext()` is the
  `invocation` parameter, which `with_model_invocation_context`'s closure does not receive; so a
  private wrapper `DefaultStatusSinkModel` adds the sink only when the call's invocation has
  none (same behaviour, not the same call). `publish` is synchronous.
- impl_.rs (run 6): class methods are inherent methods, the `impl ToolExecutor` block is one
  delegating line per method; `create_tool_executor` returns `Arc<ToolExecutorImpl>` (coerces to
  `Arc<dyn ToolExecutor>` once the trait impl compiles); the tracker gets
  `BackgroundTaskTrackerDeps` built from the deps (emit error dropped, command with `Some` task and
  tool, scope `Some`, system clock, NO direct waiter: the contracts `ExecutionPort` has no
  `waitForBackgroundTask`, so the tracker polls); a public `deps()` reader (the original's tests
  read the private field). The probe's broker column (deny broker's answer) is not compared.
- hook_flow.rs (run 6): `signal` is `&CancelToken` (a clone goes into the run options);
  `new Date().toISOString()` is `zc_json::date::to_iso(SystemClock::new().wall_ms())` (deps hold
  no clock); the failure hook's `error: unknown` is `&(dyn Error + 'static)`, `isCoreError` a
  downcast to `CoreError`, any other error's `name` is `"Error"` (a Rust error has no `name`);
  the broker answer is the contracts `PermissionBrokerResult` with the fields the original omits
  as `None`; `runPermissionRequestHooks` takes `RunPermissionRequestHooksInput` (8 positional
  parameters). Tests compare JSON values (key order free, as `toEqual`); the probe's permission
  update is the contracts' only update type, `addRules` (the first probe's untyped `setMode` does
  not exist in the contracts).
- approval_gate.rs test: the probe's untyped `{kind:"text"}` preview is replaced by a typed
  `task_stop` payload (the gate passes the preview through unchanged).

## 7. Incident

2026-12-02: the volume filled during the first test build (os error 28 in target/t7); after it
was freed the five files formatted just before were checked for truncation: all intact.
