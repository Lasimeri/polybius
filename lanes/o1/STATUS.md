# Lane o1 status

"unverified: tests not run" = zero diagnostics of my own in `./x mine` (typeck runs; it reports
my type errors), but `./x test` cannot run because the crate does not compile as a whole (other
lanes' files, plus the unresolved imports listed below that point at other lanes' unported files).

## Layer 0
- attachment_source.rs: unverified: tests not run
- zcode_protocol_v4/submission.rs: unverified: tests not run
- api_key_usage_scene.rs: unverified: tests not run
- settings_source.rs: unverified: tests not run
- zcode_protocol_v4/shared_context_ref.rs: unverified: tests not run
- bash_output_display.rs: unverified: tests not run
- remote_asset_install_mode.rs: unverified: tests not run
- version.rs: unverified: tests not run
- app_runtime_preferences.rs: unverified: tests not run
- plugin_store_order.rs: unverified: tests not run
- media_preview.rs: unverified: tests not run
- model_selection_types.rs: unverified: tests not run
- provider_family_connection_selection.rs: unverified: tests not run
- wsl_user_validation.rs: unverified: tests not run
- conversation_selection.rs: unverified: tests not run
- cua_accessibility_settings.rs: unverified: tests not run
- zcode_protocol_v4/wire_fault.rs: unverified: tests not run
- network_capture.rs: not ported: needs `zc_net::url` (REQUESTS.md 1)
- custom_model_value.rs: unverified: tests not run
- assistant_message_parts.rs: unverified: tests not run
- uuid.rs: unverified: tests not run
- web_remote_relay/domain/heartbeat_timing.rs: unverified: tests not run
- model_selection.rs: unverified: tests not run
- zcode_protocol_v4/wire_binary.rs: unverified: tests not run
- rewards_embedded.rs: not ported: needs `zc_net::url` (REQUESTS.md 1)
- official_mcp_tool_error.rs: unverified: tests not run
- source_server/connection_log.rs: unverified: tests not run
- model_provider_types.rs: unverified: tests not run
- remote_resource_packages.rs: unverified: tests not run
- source_server/error_codes.rs: unverified: tests not run
- source_server/release.rs: not ported: a refine parses `new URL` (REQUESTS.md 1)
- cloud_content.rs: not ported: refines parse `new URL` (REQUESTS.md 1)
- dynamic_workflow_feature.rs: unverified: tests not run
- storage.rs: unverified: tests not run
- errors.rs: unverified: tests not run (also holds the crate error enum `SharedError`)
- browser_use/command_metadata.rs: unverified: tests not run
- local_ttft.rs: unverified: tests not run
- zcode_protocol_v4/create_workflow_display.rs: unverified: tests not run
- oauth.rs: unverified: tests not run
- streaming_tool_input_preview.rs: unverified: tests not run
- runtime_env.rs: unverified: tests not run
- zcode_protocol_v4/workflow_observation_display.rs: unverified: tests not run
- official_platform_policy.rs: not ported: URL hostname/pathname parsing (REQUESTS.md 1)
- workspace_hook_config.rs: unverified: tests not run
- background_task_controls.rs: unverified: tests not run

## Layer 1
- zcode_protocol_v4/attachment_ref.rs: unverified: tests not run
- legacy_model_provider_identity.rs: unverified: imports `official_glm_model_id::normalize_official_glm_model_id` (other lane, unported)
- remote_target.rs: unverified: tests not run
- model_execution.rs: unverified: tests not run
- plugin_marketplaces.rs: not ported: depends on official_platform_policy (not ported)
- zcode_protocol_v4/core.rs: unverified: tests not run (`zcode_media_policy::VIDEO_INPUT_MAX_BYTES` now resolves; usize cast to u64)
- model_provider_family.rs: unverified: tests not run
- project_access_token.rs: unverified: tests not run (blocking cache with a shared pending slot; thread tests written)
- mcp_apps/contract.rs: unverified: imports `mcp_apps::instance::McpAppInstance` and three `mcp_apps::resource_mime` items (other lane, unported)
- zcode_protocol_legacy_types.rs: unverified: tests not run
- browser_use/commands.rs: unverified: tests not run

## Layer 2
- browser_use/backend.rs: unverified: tests not run
- server_remote.rs: unverified: imports `source_server::compatibility::{CompatibilityManifest, compatibility_manifest_schema}` (other lane, unported)
- subagent_markdown_selection.rs: unverified: tests not run (depends on legacy_model_provider_identity)
- zcode_protocol_v4/wire.rs: unverified: tests not run
- zcode_protocol_v4/workspace_hook_review.rs: unverified: tests not run
- highspeed.rs: unverified: tests not run (zai?: data shapes only, helper functions not ported)
- zcode_protocol_v4/workflow_artifacts.rs: unverified: tests not run
- zcode_endpoint.rs: not ported: every origin goes through `new URL` (REQUESTS.md 1)

## Layer 3
- browser_use/result.rs: unverified: imports four `browser_use::snapshot` items (other lane, unported)
- zcode_protocol_v4/tool_display.rs: unverified: imports `cua_permission::{CuaRequestAccessStatus, cua_request_access_status_schema}` and `mcp_apps::schemas::{McpToolDisplayUi, mcp_tool_display_ui_schema}` (other lanes, unported)
- source_server/contracts.rs: unverified: tests not run (depends on server_remote)

## Totals
60 of 67 files ported (8,046 of 9,214 TS lines), 24,360 Rust lines, 181 unit tests (none run).
Not ported (7, all blocked on `zc_net::url`, REQUESTS.md 1): network_capture, rewards_embedded,
source_server/release, cloud_content, official_platform_policy, plugin_marketplaces (needs
official_platform_policy), zcode_endpoint.

## Conventions chosen (for lanes o2/o3)
- Literal `kind` of a standalone object: a one-variant enum field (`FooKind`, `Default`), not a
  serde tag on the struct (a struct tag duplicates the key when the struct sits in a tagged union;
  verified with a probe test).
- Discriminated union of named interfaces without a literal field in Rust: tagged enum with newtype
  variants (the structs carry no discriminator). Unions whose member structs carry a literal `kind`
  field (display unions, profile targets): `#[serde(untagged)]` enum. Unions of anonymous objects:
  tagged enum with inline fields.
- Unnamed nested object types in v4 display files: prefixed (`CreateWorkflow*`, `WorkflowObservation*`).
- Crate error enum: `errors::SharedError { Cancelled, Error { name, message }, Schema }`.
- Env records: `runtime_env::EnvRecord = BTreeMap<String, String>`.
- `as const` objects: a struct with snake_case fields held in a `const` of the TS name.
- Regex constants: `LazyLock<JsRegex>` statics with the TS name.
