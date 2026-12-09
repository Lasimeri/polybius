# Lane t7 requests to other lanes

Full list and history: `lanes/t7/STATUS.md` section 5 (R-T7-1 to R-T7-5).

- R-T7-4 (lane t6, 2026-12-07): `runtime/helpers/runtime_tools.rs` and
  `runtime/helpers/project_memory_agent.rs` import
  `crate::tool::executor::index::{CreateToolExecutorOptions, create_tool_executor}`. Neither the
  module `tool::executor::index` nor the type `CreateToolExecutorOptions` exists; the original's
  names are `executor.ts` and `ToolExecutorOptions`. The compiling path is
  `crate::tool::executor::{create_tool_executor, ToolExecutorOptions}` (or
  `crate::tool::executor::impl_::create_tool_executor`), signature
  `create_tool_executor(options: ToolExecutorOptions) -> Arc<ToolExecutorImpl>`; it coerces to
  `Arc<dyn ToolExecutor>` once lane t7's `impl ToolExecutor for ToolExecutorImpl` compiles
  (waits on call_runner.rs, batch_runner.rs, permission_flow.rs of lane t7).
- R-T7-6 (lane t6, run 7): `runtime/helpers/runtime_tools.rs` imports
  `register_built_in_tools` from `crate::tool::registry`; it lives in
  `crate::tool::handlers::index` (re-exported by `crate::tool::handlers`). Its signature is
  `register_built_in_tools(registry: &dyn ToolRegistry, options: RegisterBuiltInToolsOptions)`
  and every flag is `Option<bool>` (the original distinguishes absent from false), so
  `include_skill: state.skill_port.is_some()` becomes `Some(..)`.
- R-T7-7 (lanes t2/t3, owners of the handler files): 23 built-in entries are gated in
  `tool/handlers/index.rs` until their entry functions exist (list in STATUS.md section 00).
- R-T7-8 (lane t3, owner of `tool/executor/permission_response.rs`, BLOCKS permission_flow.rs
  and with it `authorize_app_tool`, `execute` and the `impl ToolExecutor` block): (a)
  `PermissionFlowResult::Denied` carries a `Box<CoreError>`; the original's denied flow result
  is `{ allowed: false; result: ToolExecutionResult }`. The executor returns
  `createPermissionErrorResult(..)`, a persistence failure (`apply_granted_permission_updates`
  -> `ToolExecutionResult`) and an adjustment rejection as that result, which a `CoreError`
  cannot hold. errors.rs is ported now, so please make it `Denied(Box<ToolExecutionResult>)`
  and build the denial results in `interpret_permission_response` with `create_error_result` /
  `create_permission_error_result` as the original does. (b) `interpret_permission_response`
  should take `&PermissionResponderRaceOutcome` of `permission_responder_race.rs` (done; same
  two fields `result`, `source`) instead of the local `PermissionResponderOutcome` /
  `PermissionResponderSource` duplicates. permission_flow.rs is written against exactly this.
- R-T7-9 (owner of `tool/executor/permission_capability.rs`): `resolveRuntimePermissionContext(deps)`
  (`{ runtimeScope, workingDirectory: getWorkingDirectory(), workspaceRoot: getWorkspaceRoot() }`)
  is not ported; permission_flow.rs builds the same context field by field meanwhile.
- R-T7-8 and R-T7-9: CLOSED 2026-12-07 (run 8): the files are lane t7's now; the original's
  shapes are in `permission_response::on_executor` and `permission_capability::on_executor`.
- R-T7-10 (owners of `crates/zc-core/src/tool/deferred_call.rs`,
  `crates/zc-core/src/tool/model_contract.rs`, `crates/zc-core/src/embedded_search/capability.rs`;
  the guard manifest lists them for lanes t1 and t3; BLOCKS `execute` and with it the
  `impl ToolExecutor for ToolExecutorImpl` block): all three are one-line skeletons.
  call-runner.ts calls `resolveDeferredToolCall(toolCall, options?.toolSearch, deps.registry)`
  (deferred-call.ts, 58 lines) as the FIRST step of `executeToolCall`,
  `resolveToolEntryModelContract(registeredEntry, { model })` (model-contract.ts, 33 lines) as the
  first step of `executeToolCallImpl`, and `resolveEmbeddedSearchBranchCapability`
  (embedded-search/capability.ts) when it builds the tool context. Until they exist,
  `execute_tool_call` stays gated in call_runner.rs with WAITS ON those paths.
- R-T7-10: CLOSED 2026-12-07 (run 9): the three files are lane t7's now; model_contract.rs and
  capability.rs compile; deferred_call.rs waits on R-T7-11.
- R-T7-11 (lanes t1/t3, owner of `crates/zc-core/src/tool/handlers/deferred_tool_call.rs`,
  BLOCKS `resolve_deferred_tool_call` and with it `execute_tool_call`, `execute` and the
  `impl ToolExecutor for ToolExecutorImpl` block): the handler file is a one-line skeleton.
  deferred-call.ts validates the wrapper's input with
  `validateInitialModelToolInput(original.input, deferredToolCallEntry)`. Needed:
  `pub fn deferred_tool_call_entry() -> ToolEntry` (deferred-tool-call.ts, 56 lines: metadata,
  `DeferredToolCallInputJsonSchema`, permission, budgets, a handler that fails with
  "DeferredToolCall must be resolved before tool execution."), the pattern of
  `grep_tool_entry()`. Alternatively give the file to lane t7.
- R-T7-11: CLOSED 2026-12-08 (run 10): the handler file is lane t7's; `deferred_tool_call_entry`
  written, `resolve_deferred_tool_call` un-gated. R-T7-4: `create_tool_executor(..)` now coerces
  to `Arc<dyn ToolExecutor>` (the trait impl compiles).
- R-T7-5 (owner of `tool/executor/background_tasks.rs`, low priority): the contracts
  `ExecutionPort` has no `waitForBackgroundTask`, so the executor gives the tracker no direct
  waiter and tracking polls once a second. A waiter reachable from the executor's deps would
  restore the original's immediate settlement.
