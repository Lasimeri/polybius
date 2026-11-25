# Lane o3 requests

- zc-shared -> zc-net dependency (or a URL module in zc-json): web_remote_control.rs and
  platform.rs implement the small subset of `new URL` / `URLSearchParams` they need by hand,
  because zc-shared cannot use `zc_net::url::Url`. With the dependency they could use the WHATWG
  parser of zc-net instead (dot segments, percent-encoding normalisation, IDNA).
- Unassigned modules that o3 files import and that no wave-1 lane ports (the crate cannot
  compile, and no o3 test can run, until they exist): zcode_protocol/trace.rs, database_startup.rs,
  channel_mention.rs, usage_quota.rs, provider_balance.rs, account_provider_state.rs,
  execution_output_preview.rs, model_config.rs, off_peak_execution.rs, background_bash_output.rs,
  process_diagnostic.rs, validation_app_settings.rs, zcode_task_mode_schema.rs,
  official_mcp_auth.rs, subagent_runtime_config.rs, sqlite_migrations/contract.rs,
  mcp_apps/{app_tools,instance,sampling}.rs, request_security_edition/verification_policy.rs,
  update.rs, remote_workspace_connection.rs, workspace_purpose.rs, providers.rs,
  conversation_message_projection_policy.rs, web_remote_control_rpc_transport.rs.
- Naming guesses to confirm when those files are written: `REQUEST_VERIFICATION_REASONS:
  [RequestVerificationReason; N]` and `OFFICIAL_MCP_AUTH_PORT_FAILURE_REASONS:
  [OfficialMcpAuthPortFailureReason; N]` (arrays of enum values with `as_str`, the convention of
  dynamic_workflow_feature.rs and remote_asset_install_mode.rs); `ConversationProjectionMessage`
  deserialisable from a message's JSON.
- Cross-lane: `ZCodeGoalVerificationTimelineType` and `ZCodeSeparatorDisplay` are exported twice
  through the crate-root globs (`ambiguous glob re-exports` in index.rs); both definitions are in
  other lanes' files.
