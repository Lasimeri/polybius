# Lane q3 status

Where I am: zc-provider (24 files) and zc-provider-node (18 files) fully ported; both type-check,
pass clippy and their tests through the lane harness (`sh lanes/q3/harness/run.sh
<provider|provider-node> <check|clippy|test>`, a stand-in zc_shared because the real one does not
compile yet). zc-contracts: all 38 header files ported (the last 4 this round: workspace hook
trust, reducer helpers, reducer, dwf run port), tracer.rs settled (C1), part C done
(lanes/q3/API.md). Next: the real build (provider, provider-node, contracts, i18n) as soon as
zc-shared builds (it oscillates while q1/q2 edit it: 4 lint errors, then 2, then 1 real E0308 in
conversation_share.rs:66).
First compile of zc-contracts (lib, `ZC_LANE=q3-capped RUSTFLAGS=--cap-lints=warn ./x check`,
zc-shared's lints capped): 7 errors, all fixed: 4x E0277 `CancelToken: !Debug` (hand-written
Debug, REQUESTS.md 4), 3x `bool == Option<bool>` in model/media_policy.rs (the real
`ModelInputFormatData` has required bools; predicted `Option<bool>`). 6 lint findings fixed:
ambiguous glob re-exports `ToolCall` (alias -> `pub use`), `DiffHunk` (rewind's ->
`RewindDiffHunk`), `BackgroundTaskStatus` (bash's -> `BashBackgroundTaskStatus`),
`TaskOutputRetrievalStatus` (tool_result_metadata's -> `TaskOutputDisplayRetrievalStatus`); 2
private-shadows-glob in tools/read.rs.
Then `--all-targets` (capped lane): 4 errors in rewind/index.rs tests (closures passed as
`&dyn Fn(&T) -> &str` are not higher-ranked; replaced by nested `fn` items), then 0 diagnostics.
Tests (capped lane, real zc-shared): zc-contracts 312 passed / 1 failed
(image_media KELVIN SIGN case: zc-regex `i` folding, REQUESTS.md 5; fixed by spelling the ASCII
case classes out), then 313 passed / 0 failed. zc-provider `--all-targets` 0 diagnostics, 53
passed / 0 failed. zc-provider-node: 0 diagnostics in check; its test run hit zc-regex mid-edit
(backtrack.rs E0308, not q3) and is re-queued. The real `-D warnings` build still waits on
zc-shared's lints.
TS source used: /path/to/polybius-dev/Source_Examples/ZCodium (the brief's ZCodium/
path does not exist).

Verification so far (harness, rustc 2024, -D warnings):
- zc-provider: 53 tests pass, clippy clean. zc-provider-node: 31 tests pass, clippy clean.
- Values pinned from the original (`./x js lanes/q3/probe_provider.ts`): config issues, rule JSON
  key order, account revision strings, model list requests, manual extract/clear, site matching.
- Real files (`lanes/q3/harness/decode_real.rs`): the user's ~/.zcode/v2/provider_config.json
  decodes (1 provider, 2 model rules, default selection) and re-encodes byte for byte; the bundled
  Built-in release (revision 32, 465 model rules, 23 templates) decodes and serializes
  byte-identical to the TypeScript (97,513 bytes, `cmp`). The user's active Built-in cache
  (endpoint-78d7..., 3.19.1) FAILS: modelApiRules[16].modelMatch `.*glm-4\.6(?!v).*` uses a
  negative lookahead, which zc-regex rejects (REQUESTS.md 3). The source then falls back to the
  bundled release, as the TypeScript does for an invalid active file.

## zc-provider

| file | state |
|---|---|
| config/ids.rs | done (harness) |
| owned_order.rs | done (harness) |
| config_overlay.rs | done (harness) |
| account_provider_state.rs | unverified: real zc_shared::account_provider_state not written (q1) |
| config/schema_validation.rs | done (harness); crate error gained `Cancelled` |
| config/provider_data_schema.rs | done (harness) |
| config/manual_model_config.rs | unverified: real zc_shared::model_config not written (q1) |
| config/rule_data_schema.rs | unverified: lookahead patterns refused (zc-regex dialect) |
| config/provider_config.rs | done (harness) |
| config/model_config.rs | unverified: needs zc-net dependency (REQUESTS.md 1); zc_shared::model_config |
| model_listing.rs | unverified: needs zc-net dependency (REQUESTS.md 1) |
| config/schema.rs | done (harness) |
| config/index.rs | done (harness) |
| sources.rs | done (harness) |
| resolver.rs | unverified: zc_shared::model_config type names predicted |
| registry.rs | done (harness) |
| account_provider_service.rs | done (harness) |
| account_provider_resolution.rs | done (harness) |
| config_service.rs | done (harness) |
| effective_model_selection.rs | done (harness) |
| model_selection_config.rs | done (harness) |
| registry_service.rs | done (harness) |
| facades.rs | done (harness) |
| index.rs | done (harness) |

## zc-provider-node

| file | state |
|---|---|
| runtime_paths.rs | done (harness; s04 file) |
| zcode_builtin_cache_paths.rs | unverified: needs zc-net + ring dependencies (REQUESTS.md 1) |
| legacy_reasoning_level_renames.rs | done (harness; s04 file) |
| provider_config_file_codec.rs | done (harness, real file round trip); holds the crate error `ProviderNodeError` |
| zcode_builtin_release.rs | done (harness, byte-identical serialization) |
| legacy_reasoning_level.rs | done (harness) |
| model_selection_config_repository.rs | done (harness) |
| retired_zhipu_provider_migration.rs | done (harness) |
| model_selection_facade.rs | unverified: zc_shared::off_peak_types::OFF_PEAK_PROVIDER_IDS predicted (q1) |
| zcode_builtin_provider_config_materializer.rs | done (harness) |
| zcode_builtin_download.rs | unverified: zc-net dependency; zc_shared::official_platform_policy predicted (q1); no live HTTP test (network forbidden) |
| zcode_builtin_provider_config_source.rs | unverified: needs ring (REQUESTS.md 1); fs.watch is a 1 s polling thread |
| personal_provider_config_repository.rs | unverified: needs ring (REQUESTS.md 1) |
| zcode_builtin_remote_synchronizer.rs | done (harness) |
| endpoint_scoped_zcode_builtin_source.rs | done (harness) |
| provider_config_runtime.rs | done (harness) |
| provider_registry_runtime.rs | done (harness) |
| index.rs | done (harness) |

## Items used from zc-shared (predicted names, lane q1; the harness stub mirrors them)

- `account_provider_state::AccountProviderUnavailableReason` (serde enum, kebab-case, Copy).
- `model_config::{complete_enum_option_spec_data_schema, complete_limit_option_spec_data_schema,
  complete_model_input_format_data_schema, complete_model_output_format_data_schema,
  complete_model_properties_data_schema, complete_model_option_specs_data_schema,
  complete_model_config_data_schema, model_config_data_schema}` and the types
  `EnumOptionSpecData { values: Vec<String>, map: String }`, `LimitOptionSpecData { max: i64, map }`,
  `ModelPropertiesData { requires_mfjs_tool_schema, context_window: i64, input_format, output_format,
  supports_tool_call, supports_json_schema_output, supports_native_web_search,
  supports_mid_conversation_system }`, `ModelInputFormatData`, `ModelOutputFormatData`,
  `ModelOptionSpecsData { reasoning_level, max_output_tokens }` (serde, camelCase).
- `official_platform_policy::{OfficialServiceKey::ClientConfig, is_official_service_enabled}`.
- `off_peak_types::OFF_PEAK_PROVIDER_IDS` with `&'static str` fields `zai`, `bigmodel`.
- `model_provider_types::{is_builtin_model_provider_id, is_start_plan_model_provider_id}` (exist),
  `config_schema::sparse_shape`, `model_selection::*` (exist).

## zc-contracts (this session; none compiled yet: zc-shared does not build)

Every tool file pins its input JSON Schema against crates/zc-schema/tests/zod_golden.rs (the
bun-observed original) in a unit test.

| file | state |
|---|---|
| tools/deferred_tool_call.rs | unverified: crate not checkable (zc-shared) |
| tools/task_stop.rs | unverified: crate not checkable |
| tools/respond_to_coordinator.rs | unverified: crate not checkable |
| tools/resolve_workflow_question.rs | unverified: crate not checkable |
| tools/escalate.rs | unverified: crate not checkable |
| tools/submit_result.rs | unverified: crate not checkable |
| tools/resume_workflow_run.rs | unverified: crate not checkable |
| tools/list_models.rs | unverified: crate not checkable |
| tools/list_saved_workflows.rs | unverified: crate not checkable |
| tools/send_message.rs | unverified: crate not checkable |
| tools/skill.rs | unverified: crate not checkable |
| tools/node_repl.rs | unverified: crate not checkable |
| tools/eval_workflow_snippet.rs | unverified: crate not checkable |
| tools/task_output.rs | unverified: crate not checkable |
| tools/glob.rs | unverified: crate not checkable |
| tools/webfetch.rs | unverified: crate not checkable |
| tools/workflow.rs | unverified: crate not checkable |
| tools/plan_mode.rs | unverified: crate not checkable |
| tools/fill_workflow_hole.rs | unverified: crate not checkable |
| tools/read_session_context.rs | unverified: crate not checkable |
| tools/save_workflow.rs | unverified: crate not checkable |
| tools/write.rs | unverified: crate not checkable |
| tools/amend_workflow.rs | unverified: crate not checkable |
| tools/grep.rs | unverified: crate not checkable |
| tools/ask_user_question.rs | unverified: crate not checkable |
| tools/bash.rs | unverified: crate not checkable |
| tools/read.rs | unverified: crate not checkable |
| tools/read_pdf.rs | unverified: crate not checkable |
| tools/apply_patch.rs | unverified: crate not checkable |
| tools/index.rs | unverified: crate not checkable (rewritten: all lines active, explicit DiffHunk/GitDiff/GitDiffStatus) |
| hooks/workspace_hook_trust_store.rs | unverified: crate not checkable |
| tracing/local_turn_preparation.rs | unverified: crate not checkable |
| interfaces/dynamic_workflow_run_retune_port.rs | unverified: crate not checkable |
| interfaces/dynamic_workflow_run_hole_port.rs | unverified: crate not checkable |
| index.rs | unverified: crate not checkable; glob ambiguities only visible once it compiles |
| interfaces/shared.rs | unverified: gained `JsRecord<T>` (decision C2) |
| model/model.rs, model/invocation_context.rs | unverified: decision C1 (explicit invocation context) |
| plugins/index.rs, config/index.rs, interfaces/mcp_port.rs | unverified: BTreeMap -> JsRecord (decision C2) |
| interfaces/workflow_port.rs | unverified: now typed WorkflowInput / WorkflowOutput |
| hooks/workspace_hook_trust.rs | unverified: crate not checkable; schemas pinned against `./x js lanes/q3/probe_contracts.ts` (4 effective-state issues, 2 review-flow issues, snapshot ok/bad digest) |
| events/event_reducer_helpers.rs | unverified: crate not checkable |
| events/event_reducer.rs | unverified: crate not checkable; steer reorder/edit/grant, target verification merge, model_complete context pinned against the probe |
| interfaces/dynamic_workflow_run_port.rs | unverified: crate not checkable; `bound_dynamic_workflow_run_event_payload` pinned against the probe (string cut, key order, depth, items) |
| interfaces/dynamic_workflow_run_workspace_port.rs | unverified: `error` fields now `DynamicWorkflowRunError` (were JSON values) |
| interfaces/session_port.rs | unverified: `EventReducerPort` returns `Result<_, ContractsError>` (API.md "event reducer") |
| tracing/tracer.rs | unverified: thread-local context removed, `create_span(name, current)` (decision C1, API.md "tracer") |

zc-i18n: not touched this session (s03's files, never compiled; needs zc-contracts to build).
