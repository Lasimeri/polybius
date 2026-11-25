# Lane q2 status

Where I am: 45 of 61 header files ported; next zcode_task_types, apply, the remaining v4 files
(wire_assembler, actor_session, phases, telemetry, reducer, command, controller, index), the
remaining small files, then test_ids; then compile once q1's imports resolve. zc-shared cannot be
type-checked yet (unresolved imports of q1's unported files stop rustc before typeck), so every
file below is "unverified: not compiled" until the crate resolves.

TS reference is at /path/to/polybius-dev/Source_Examples/ZCodium (the brief's ZCodium
path does not exist); probes import /path/to/polybius-dev/ref/ZCodium-build
(byte-identical src).

Start: `ZC_LANE=q2 ./x mine -p zc-shared` = 141 errors in the whole build, all E0432/E0425
unresolved imports plus 5 unused imports.

## Files ported this session (header files)
- zcode_task_mode_schema.rs: unverified: not compiled
- web_remote_relay/domain/retry.rs: unverified: not compiled
- zcode_agent_runtime.rs: unverified: not compiled
- workspace_hook_review_monotonicity.rs: unverified: not compiled (TS test ported)
- web_remote_control_heartbeat.rs: unverified: not compiled (TS test vectors ported)
- test_ids_workflow.rs: unverified: not compiled
- usage_quota.rs: unverified: not compiled
- tool_identity.rs: unverified: not compiled
- zcode_protocol_v4/workflow_workspace.rs: unverified: not compiled
- web_remote_relay/contract.rs: unverified: not compiled (contract.test.ts ported)
- zcode_slash_command_help.rs: unverified: not compiled
- tool_call_summary.rs: unverified: not compiled
- subagent_profile_frontmatter.rs: unverified: not compiled
- zcode_protocol_v4/create_session_config.rs: unverified: not compiled
- zcode_protocol_v4/session_config.rs: unverified: not compiled
- web_remote_relay/adapters/heartbeat.rs: unverified: not compiled (contract.test.ts heartbeat case with FakeClock)
- zcode_tool_projection_memory.rs: unverified: not compiled
- workspace_hook_digest.rs: unverified: not compiled (digests pinned by lanes/q2/hook_digest_probe.ts)
- web_remote_relay/index.rs: unverified: not compiled
- workspace_hook_discovery.rs: unverified: not compiled
- workspace_hook_mutation.rs: unverified: not compiled
- zcode_endpoint.rs: unverified: not compiled (test/zcodeEndpoint.test.ts ported)
- web_remote_control_rpc_transport.rs: unverified: not compiled
- zcode_source_headers.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_lineage.rs: unverified: not compiled
- zcode_protocol_v4/workflow_run_settings_command.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_tables.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_entries.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_actor_status.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_unlisted.rs: unverified: not compiled (o2 harness port moved in, comments completed)
- zcode_protocol_v4/workflow_runs_node_progress.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_concurrency.rs: unverified: not compiled
- zcode_protocol_v4/wire_reassembly.rs: unverified: not compiled
- zcode_protocol_v4/wire_codec.rs: unverified: not compiled
- zcode_protocol_v4/workflow_runs_artifacts.rs: unverified: not compiled
- zcode_protocol_v4/workflow_row_meta.rs: unverified: not compiled
- task_realtime_core.rs: unverified: not compiled (differential values from lanes/q2/realtime_probe.ts)
- validation_app_settings.rs: unverified: not compiled
- zcode_session_content_profile.rs: unverified: not compiled
- zcode_session_task_status.rs: unverified: not compiled
- workspace_session_restore.rs: unverified: not compiled
- subagent_runtime_config.rs: unverified: not compiled

## Header files not ported yet
test_ids.rs (866 TS lines of constants), v4 wire_assembler / workflow_runs_actor_session /
workflow_runs_phases / telemetry / apply / workflow_runs_reducer / command / controller / index,
zcode_persisted_message_merge, zcode_api_retry_status, zcode_network_debug_status,
tool_plan_adapter, task_realtime, zcode_task_types, subagent_state_migration,
subagent_profile_parser, zcode_agent_model_state.

## Files written by earlier lanes (now q2's)
All unverified: never compiled together (see lanes/o1, o2, o3, s* STATUS). Changes made here:
- workspace_hook_config.rs: `resolve_path` and `basename` made `pub(crate)` (used by the digest
  and mutation ports).
