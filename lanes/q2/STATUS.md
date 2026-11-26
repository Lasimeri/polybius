# Lane q2 status

Where I am: all 61 header files ported; the crate type-checks. `./x mine`: no diagnostics in q2
files; the 10 whole-build errors are unused globs of other lanes' still-empty modules, so the plain
`./x test` does not compile yet. With `RUSTFLAGS=--cap-lints=warn`: 764 passed, 5 failed (4 q1
tests, 1 q2 test blocked on a zc-schema issue-order case, see REQUESTS.md). Open: clippy
`large_enum_variant` in 5 earlier-lane types and `result_large_err` (SharedError, request to q1).

TS reference: /path/to/polybius-dev/Source_Examples/ZCodium (the brief's ZCodium path
does not exist); probes import /path/to/polybius-dev/ref/ZCodium-build.

"unverified" below = compiles and its tests pass, but clippy items listed or the crate does not
yet build without capped lints (other lanes' empty modules).

## Ported this session (61 header files)
- zcode_task_mode_schema.rs: done
- web_remote_relay/domain/retry.rs: done
- zcode_agent_runtime.rs: done
- workspace_hook_review_monotonicity.rs: done (TS test ported)
- web_remote_control_heartbeat.rs: done (TS test vectors ported)
- test_ids_workflow.rs: done
- usage_quota.rs: done (zai shapes)
- tool_identity.rs: done
- zcode_protocol_v4/workflow_workspace.rs: done
- web_remote_relay/contract.rs: done (contract.test.ts ported)
- zcode_slash_command_help.rs: done
- tool_call_summary.rs: done
- subagent_profile_frontmatter.rs: done
- test_ids.rs: done (408 values diffed identical against TS; per-id UI descriptions not carried)
- zcode_protocol_v4/create_session_config.rs: done
- zcode_protocol_v4/session_config.rs: done
- web_remote_relay/adapters/heartbeat.rs: done (contract.test.ts heartbeat case with FakeClock)
- zcode_tool_projection_memory.rs: done
- workspace_hook_digest.rs: done (digests pinned by lanes/q2/hook_digest_probe.ts)
- web_remote_relay/index.rs: done
- workspace_hook_discovery.rs: done
- workspace_hook_mutation.rs: done
- zcode_endpoint.rs: unverified: clippy result_large_err (SharedError); test/zcodeEndpoint.test.ts ported
- web_remote_control_rpc_transport.rs: done
- zcode_source_headers.rs: done
- zcode_protocol_v4/workflow_runs_artifacts.rs: done
- zcode_protocol_v4/wire_reassembly.rs: done
- zcode_protocol_v4/wire_codec.rs: done
- zcode_protocol_v4/workflow_runs_lineage.rs: done
- zcode_protocol_v4/workflow_run_settings_command.rs: done
- zcode_protocol_v4/workflow_runs_tables.rs: done
- zcode_protocol_v4/workflow_runs_actor_status.rs: done
- zcode_protocol_v4/workflow_runs_entries.rs: done
- zcode_protocol_v4/workflow_runs_unlisted.rs: done (o2 harness port moved in)
- zcode_protocol_v4/workflow_runs_node_progress.rs: done
- zcode_protocol_v4/workflow_runs_concurrency.rs: done
- zcode_protocol_v4/workflow_row_meta.rs: done
- zcode_protocol_v4/wire_assembler.rs: unverified: clippy result_large_err on new()
- zcode_protocol_v4/workflow_runs_actor_session.rs: done
- workspace_session_restore.rs: done
- zcode_persisted_message_merge.rs: done
- zcode_protocol_v4/workflow_runs_phases.rs: done
- zcode_api_retry_status.rs: done
- zcode_network_debug_status.rs: done
- tool_plan_adapter.rs: done
- task_realtime.rs: done
- zcode_task_types.rs: done
- zcode_protocol_v4/telemetry.rs: done (fact type = typed kind + flattened fields; telemetry test file not ported)
- task_realtime_core.rs: done (differential values from lanes/q2/realtime_probe.ts)
- validation_app_settings.rs: done
- subagent_state_migration.rs: done
- subagent_runtime_config.rs: done
- subagent_profile_parser.rs: done
- zcode_protocol_v4/apply.rs: done
- zcode_protocol_v4/workflow_runs_reducer.rs: done (zcodeProtocolV4WorkflowRunsReducer.test.ts not ported)
- zcode_session_content_profile.rs: done
- zcode_agent_model_state.rs: done
- zcode_session_task_status.rs: done
- zcode_protocol_v4/command.rs: done (payloads stay Value; CommandResult typed kind + fields; command test files not ported)
- zcode_protocol_v4/controller.rs: done
- zcode_protocol_v4/index.rs: done

## Earlier-lane files (now q2's): changes and open items
- web_remote_control.rs: struct-level serde tags replaced by checked `zcode_type` literal fields
  (serde did not check the tag value; the untagged app payload enum could pick the wrong member);
  two collapsible ifs fixed; open: clippy large_enum_variant (line ~1140)
- zcode_protocol/index.rs: `uptimeMs` printed in JS form; fn-pointer PartialEq removed; open:
  test refinements_match_the_reference (zc-schema issue order, REQUESTS 4); unused glob of q1's
  off_peak_execution
- zcode_protocol_legacy_types.rs: ZCodeMessageWithParts serializes `role` / `type` at their shape
  position; open: clippy large_enum_variant (ZCodeMessagePart)
- workspace_hook_trust_store_file.rs, zcode_protocol_v4/workflow_observation_display.rs: test
  inputs put in schema order (the parse output order); no assertion removed
- workspace_hook_config.rs: `resolve_path`, `basename` pub(crate); open: result_large_err
- storage.rs, subagent_markdown_selection.rs, transport.rs, workflow_artifacts.rs,
  heartbeat_timing.rs: clippy fixes; storage.rs open: result_large_err
- zcode_task_types_core.rs, update.rs, zcode_protocol_v4/wire.rs: open clippy large_enum_variant
- all other earlier-lane files in the list: compile, their tests pass
