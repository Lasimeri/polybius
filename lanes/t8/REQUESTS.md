# Lane t8 requests (files lane t8 does not own, or changes it may not make alone)

## R-T8-1 (coordinator) the missing fields of the ported structs of `tool/types.rs`

`crates/zc-core/src/tool/types.rs` (lane t8) now has every ITEM of the original's
`tool/types.ts`. What it cannot add alone are the FIELDS of seven existing structs: a new field
breaks every struct literal of the type in other lanes' files (counted 2026-12-02 with
`grep`: `ToolEntry` 53 literals, `ToolExecutionResult` 29, `ExecutableToolCall` 27,
`ToolMetadata` 21, `ToolExecutionContext` 10 (plus its `new`), `ToolExecutionError` 5,
`ToolInputValidationContext` 1 (`task_output.rs` test, `ToolInputValidationContext {}`)).
Lanes t5 and t7 need several of them for a one to one executor and runtime (`resolveInput`,
`applyInputAdjustments`, `prepareApproval`, `serialization`, `backgroundTaskControlPort`, ...).

Proposal: one coordinated sweep that adds the fields below (each an `Option`, so every literal
elsewhere gains `field: None`) in the original's order. Every type named exists in the tree
(checked 2026-12-02), path in brackets.

- `ToolMetadata`: `mcp_presentation: Option<ToolMetadataMcpPresentation>` (a new struct of
  types.rs: `server_name: String`, `tool_name: String`, `description: Option<String>`,
  `official: Option<bool>`, `plugin_id: Option<String>`, `ui: Option<McpToolUiDescriptor>`
  [zc-shared mcp_apps/contract.rs]), after `stop_turn_on_success`.
- `ToolExecutionContext`, in the original's order around the ported fields: `tool_search:
  Option<ToolSearchExecutionContext>` [contracts tools/tool_search.rs], `telemetry:
  Option<Arc<dyn ToolExecutionSpanWriter>>` [contracts telemetry/agent_execution.rs],
  `automation_turn: Option<bool>`, `off_peak_turn: Option<bool>`, `trace_context:
  Option<TraceContext>`, `background_task_control_port: Option<Arc<dyn
  BackgroundTaskControlPort>>` (types.rs, now there), `browser_control_port`,
  `browser_documentation_root: Option<String>`, `image_processor_port`, `pdf_document_port`,
  `subagent_model_override` (`SubagentRunOptions["modelOverride"]`), `workflow_submit_port`,
  `workflow_escalate_port`, `artifact_store` (`ToolArtifactStorePort`), `automation_port`,
  `off_peak_port`, `workflow_port`, `dynamic_workflow_run_port`,
  `dynamic_workflow_snippet_port`, `model_catalog_port`, `runtime_task_registry: Option<Arc<dyn
  RuntimeTaskRegistry>>`, `record_skill_telemetry_metadata: Option<Arc<dyn
  Fn(SkillTelemetryMetadata) + Send + Sync>>`, `embedded_search:
  Option<ToolEmbeddedSearchContext>` (types.rs, now there), `workspace_identity:
  Option<String>`, `remote_session_id: Option<String>`, `client_mode` and `delivery_kind`
  (`"desktop-continuous" | "web-remote-replayable"`, one new enum). Ports are `Option<Arc<dyn
  ..Port>>` of the contracts' traits [contracts interfaces/*_port.rs]. `model` keeps its
  ported `ToolModelPort` meaning.
- `ToolEntry`: `retain_execution` (a closure returning a cancel token and a release guard),
  `model_content_protection: Option<ModelContentProtectionKind>` [contracts
  model/content_protection.rs], `result_artifact_content_type: Option<String>`,
  `permission_capability_group: Option<PermissionCapabilityGroup>` [contracts
  interfaces/permission_port.rs], `resolve_input: Option<Arc<dyn Fn(&Value,
  &ToolInputResolutionContext) -> ToolInputResolutionResult + Send + Sync>>`,
  `apply_input_adjustments: Option<Arc<dyn Fn(&Value, &Map<String, Value>,
  &ToolInputResolutionContext) -> ToolInputAdjustmentResult + Send + Sync>>`,
  `format_persisted_model_content: Option<Arc<dyn Fn(&ToolPersistedModelContentInput) ->
  Option<ModelMessageContent> + Send + Sync>>`, `resolve_permission_capability` and
  `resolve_permission_rule_policy` (closures over `&Value` and
  `Option<&ToolRuntimePermissionCapabilityContext>` returning
  `Option<ToolRuntimePermissionCapability>` / `Option<Arc<dyn ToolPermissionRulePolicy>>`),
  `prepare_approval: Option<Arc<dyn Fn(&Value) -> ToolApprovalGate + Send + Sync>>`.
  (`execution_mode` and `provider_native` are the declaration's already.)
- `ToolExecutionResult`: `display: Option<ToolResultDisplayPayload>`,
  `read_file_state_metadata: Option<PersistedReadFileStateMetadata>`, `serialization:
  Option<ToolResultSerialization>` (types.rs, now there), `performance:
  Option<ToolExecutionTelemetry>` [contracts tools/performance.rs].
- `ToolExecutionError`: `stack: Option<String>`.
- `ExecutableToolCall`: `model_call_wrapper: Option<ModelCallWrapper>` [contracts
  tools/deferred_tool_call.rs], first field.
- `ToolInputValidationContext`: `runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>`
  (then it needs a manual `Debug`; the literal in task_output.rs becomes `::default()`).

## R-T8-2 (owner of `tool/handlers/task_stop.rs`) re-export the control port types

`BackgroundTaskControlStopOptions`, `BackgroundTaskControlStopFailure`,
`BackgroundTaskControlStopResult` and `BackgroundTaskControlPort` now live in
`crate::tool::types` (their original home) with exactly the shapes task_stop.rs gave them.
Replace the four definitions in task_stop.rs by `pub use crate::tool::types::{...};` so that
there is one type of each.

## R-T8-4 (coordinator; file of lanes t1/t3) `tool/tool_input_validation_issues.rs`

`tool/json_schema.rs` (337 TS lines) and `tool/input_validation_model_content.rs` (376) are
built on `tool-input-validation-issues.ts` (270 lines: `ToolInputValidationPath`, the union
`ToolInputValidationIssue` of 8 issue interfaces, `createInvalidTypeIssue`,
`createInvalidValueIssue`, `createUnrecognizedKeysIssue`, `createTooSmallIssue`,
`createTooBigIssue`, `createInvalidUnionIssue`, `createCustomIssue`,
`createInvalidFormatIssue`). Its Rust file is a one-line skeleton listed for lanes t1 and t3.
The issue objects' key order is provider-visible (the file's own first comment), so their Rust
shape (an enum of structs or JSON objects, the path segment type, `value: unknown` that can be
`undefined`) decides the code of both lane t8 files; code written against a guess would be
rewritten. Please either port it first or move it to lane t8 (it is a pure leaf: no imports),
then lane t8 writes the two files. They block `getInitialInputValidationModelContent`
(tool/executor/validation.rs, lane t7) and through it lane t5's tool/executor/errors.rs.

## R-T8-5 (coordinator; file of lanes t1/t3) `model/auxiliary_model_options.rs`

`memory/recall/selector.rs` (lane t8) is done except `runMemorySelector`, which calls
`auxiliaryModelOptions(model)` of `model/auxiliary-model-options.ts` (14 TS lines: the first
reasoning level of `model.optionSpecs.reasoningLevel.values` and `min(5000,
optionSpecs.maxOutputTokens.max)`). Its Rust file is a one-line skeleton listed for lanes t1 and
t3. `run_memory_selector` and its four helpers are written in place under `#[cfg(any())]`,
coded against `crate::model::auxiliary_model_options::auxiliary_model_options(model: &dyn
Model) -> ModelOptions` (both fields `Some`). Please port it (or move it to lane t8, a pure
leaf); then lane t8 removes the four `#[cfg(any())]` attributes of selector.rs and the one of
recall/index.rs and checks them.

## R-T8-7 (coordinator; files of lanes t1/t3) `memory/directory.rs`, `subagent/persistent_memory_prompt.rs`

`subagent/persistent_memory.rs` (lane t8) is done except `loadPersistentAgentMemory`, which
calls `ensureMemoryDirectoryExists` (memory/directory.ts, 26 lines) and
`buildPersistentAgentMemoryPrompt` (subagent/persistent-memory-prompt.ts, 169 lines). Both Rust
files are one-line skeletons listed for lanes t1 and t3. The function and its input are written
in place under `#[cfg(any())]`, coded against `ensure_memory_directory_exists(&dyn
FileSystemPort, root_dir: &str, Option<&TraceContext>, Option<&dyn Logger>, &CancelToken)` and
`build_persistent_agent_memory_prompt(BuildPersistentAgentMemoryPromptInput { index_content,
root_dir, scope })`. Once they exist, lane t8 removes the `#[cfg(any())]` attributes and checks.

## R-T8-8 (coordinator; files of lanes t1/t2) `tool/search/local_projection.rs`, `tool/search/description.rs`

`tool/search/history.rs` (lane t8) is done except `projectToolReferences`, which calls
`createLocalToolDefinitionRenderer`, `localToolsLoadedReminder` and
`localToolsAlreadyLoadedReminder` of local-projection.ts (31 lines); `tool/search/exposure.rs`
also needs `LOCAL_TOOL_SEARCH_DESCRIPTION` of description.ts (30 lines). Both Rust files are
one-line skeletons listed for lanes t1 and t2. `project_tool_references` is written in place
under `#[cfg(any())]` (not compiled), coded against `create_local_tool_definition_renderer() ->
impl Fn(&ModelToolContract) -> String`, `local_tools_loaded_reminder(&[String]) -> String`,
`local_tools_already_loaded_reminder(&[String]) -> String`. exposure.rs additionally needs
`ToolMetadata.mcp_presentation` (R-T8-1).

## R-T8-6 (coordinator) one shared SHA-256 for zc-core

zc-core has no hashing dependency; `tool/handlers/tool_perf.rs` and now
`memory/project_root.rs` each carry a private FIPS 180-4 SHA-256 (`createHash("sha256")`).
Optional: one crate-visible copy (or `ring`, which zc-shared already uses, as a zc-core
dependency) would remove the duplicate.

## R-T8-3 (lane t7, `tool/executor/result_serialization.rs`) one `ToolResultSerialization`

`crate::tool::types::ToolResultSerialization` exists now, one to one: `model_content:
Option<ModelMessageContent>` (the original's `modelContent?`), byte counts `usize` as in
result_serialization.rs, serde camelCase. Please use it instead of the local struct (the
inherent `to_value` can stay in result_serialization.rs: same crate); lane t5's
tool/executor/events.rs imports it from tool/types.rs.

## R-T8-9 (owner of `permission/index.rs`) add `pub use super::broker::*;`

The original `permission/index.ts` is `export * from "./broker.js"; export * from
"./service.js";`. The Rust barrel has only the service line, so the top-level `index.rs` takes
the broker names from `permission::broker` directly. Once the line is added, `index.rs` can
name `permission::index`.

## R-T8-10 (lane t2, `compact/policy.rs` and `compact/index.rs`) the microcompact key

`compact/microcompact.rs` compiles since 2026-12-08. `AutoCompactPolicyConfig` has no
`microcompact: Option<LocalMicrocompactPolicyConfig>` field (its header says the key is not
ported), and lane t11's gated `resolve_local_microcompact_config` reads it. `compact/index.rs`
says microcompact is not re-exported; the original barrel's microcompact exports can now be
added.

## R-T8-11 (lane t6) shapes of the memory agent callees

See the TOP of `lanes/t8/STATUS.md`, item 2: `read_dream_last_consolidated_at` returns `i64`
(no `?`); `AcquireDreamLockInput` takes `now_ms: Option<i64>, pid: Option<i64>`;
`RunMemoryAgentLoopInput` has no Default (dream writes `abort_signal: None`);
`collect_dream_touched_paths` takes a `&ModelToolCall`; `execute_tool` returns
`Result<ToolExecutionResult, RuntimeError>` and receives `MemoryAgentExecuteToolOptions {
cancel }`.
