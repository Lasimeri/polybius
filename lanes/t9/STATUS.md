# Lane t9 status (2026-12-07): the R-T8-1 sweep of `tool/types.rs` is done

All 43 files: `done` (compiled, 0 diagnostics, clippy 0, fmt applied, tests green). Nothing is
wrapped.

## Fields added per struct (original order of `tool/types.ts`; every new field is an `Option`)

- `ToolMetadata` (1): `mcp_presentation: Option<ToolMetadataMcpPresentation>` after
  `stop_turn_on_success`. New struct `ToolMetadataMcpPresentation` (`server_name`, `tool_name`,
  `description?`, `official?`, `plugin_id?`, `ui?: McpToolUiDescriptor`), serde camelCase.
- `ToolExecutionContext` (27): `tool_search`, `telemetry` (`Arc<dyn ToolExecutionSpanWriter>`),
  `automation_turn`, `off_peak_turn`, `trace_context`, `background_task_control_port`,
  `browser_control_port`, `browser_documentation_root`, `image_processor_port`,
  `pdf_document_port`, `subagent_model_override` (`SubagentModelOverride`),
  `workflow_submit_port`, `workflow_escalate_port`, `artifact_store` (`ToolArtifactStorePort`),
  `automation_port`, `off_peak_port`, `workflow_port`, `dynamic_workflow_run_port`,
  `dynamic_workflow_snippet_port`, `model_catalog_port`, `runtime_task_registry`,
  `record_skill_telemetry_metadata` (alias `SkillTelemetryMetadataRecorder`), `embedded_search`,
  `workspace_identity`, `remote_session_id`, `client_mode`, `delivery_kind`. The whole struct is
  now in the original's order; the Rust-only `bash_background_lifecycle` stays after
  `execution_port`. New enum `ToolExecutionDeliveryKind` (`desktop-continuous`,
  `web-remote-replayable`) for `client_mode` and `delivery_kind`. `new` sets them all `None`.
- `ToolInputValidationContext` (1): `runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>`;
  `Debug` is now manual (prints whether the registry is set), `Clone` and `Default` derived.
- `ToolEntry` (10): `retain_execution` (alias `ToolExecutionRetainer`, returns the new struct
  `ToolRetainedExecution { cancel, release }`), `model_content_protection: Option<String>`
  (`ModelContentProtection["kind"]`; the contracts' `kind` is a `String`), `result_artifact_content_type`,
  `permission_capability_group`, `resolve_input` (`ToolInputResolver`), `apply_input_adjustments`
  (`ToolInputAdjustmentApplier`), `format_persisted_model_content`
  (`ToolPersistedModelContentFormatter`), `resolve_permission_capability`
  (`ToolPermissionCapabilityResolver`), `resolve_permission_rule_policy`
  (`ToolPermissionRulePolicyResolver`), `prepare_approval` (`ToolApprovalPreparer`). Struct in
  the original's order (`declaration` first, it stands for `extends ToolContractDeclaration`).
- `ToolExecutionResult` (4): `display`, `read_file_state_metadata`, `serialization`, `performance`.
- `ToolExecutionError` (1): `stack`. R-T5-8 applied: fields are now `type_, message, code,
  detail, reason_source, stack` (the order of `createErrorResult`); every test stayed green.
- `ExecutableToolCall` (1): `model_call_wrapper: Option<ModelCallWrapper>`, first field.

## Sites changed per file (struct literals; `..base` spread literals left alone, 9 of them)

types.rs: 7 structs + `ToolExecutionContext::new`. mcp/index.rs 1 (ToolEntry). Handlers, one
ToolEntry + one ToolMetadata each: agent 2, ask_user_question 2, bash 2, edit 2, glob 2, grep 2,
plan_mode 2, read 2, read_session_context 2, reply_to_channel 2, respond_to_coordinator 2,
send_message 2, skill 2, task_stop 2, webfetch 2, write 2; todo 4; task_output 3 (plus the
`ToolInputValidationContext {}` test literal, now `::default()`). Executor: errors.rs 4
(1 result, 1 error, 2 calls), events.rs 4 (1 result, 2 errors, 1 call), turn_control.rs 2,
permission_response.rs 2, background_tasks.rs 1. runtime/helpers/tool_result.rs 2.
polybius: chat_memory 2, chat_tools 10 (3 results, 2 errors, 5 calls), chat_store 3, chat_approval 4,
chat_agent 1, chat_state 1, chat_tools_exec 1; tests: agent_loop 4, bash_tool 4, approval 1,
file_tools 1, tools 1. Total 92 literal sites + `new` + 1 `::default()`.
No site in: tool/input_validation_model_content.rs, tool/registry.rs, tool/executor/timeout.rs,
tool/executor/result_serialization.rs, tool/handlers/webfetch_processing.rs.

## Values the original passes that stay `None` (no Rust port to point at; for lanes t5/t7)

- task-output.ts: `resultArtifactContentType: "text/plain"` IS carried (`Some`);
  `formatPersistedModelContent: formatPersistedTaskOutputModelContent` is not ported: `None`.
- bash.ts: `formatPersistedModelContent`, `resolvePermissionCapability`,
  `resolvePermissionRulePolicy` (functions not ported): `None`.
- mcp/index.ts: `permissionCapabilityGroup` and `modelContentProtection` of the official CUA
  tools (constants not ported): `None`.

## Checks

- Baseline before the change: `./x test -p zc-core --lib` 564 passed; `./x test -p polybius`
  325 passed (152+0+106+38+20+3+3+3+0), 0 failed.
- After: `./x mine -p zc-core -p zc-adapters -p zc-tui -p polybius` 0 errors 0 warnings (whole
  build); `./x clippy-mine` 0 findings; `./x fmt-mine` applied. zc-core lib 577 passed 0 failed
  (the 13 extra are tests other lanes added to the tree meanwhile; this sweep adds none);
  polybius 325 passed 0 failed.
- One intermediate build showed 1 error in another lane's file
  (runtime/methods/session_shell_environment.rs, dead code); gone on the retry.
