# Lane o3 status

Every file below compiles in isolation except for imports of modules that are still unported
(`./x mine` shows only E0432/E0425 unresolved-name errors in them); none of the tests has run
because the crate does not compile as a whole yet.

- crates/zc-shared/src/usage_stats.rs: unverified: complete port with tests; needs usage_quota.rs and provider_balance.rs (unassigned, unported)
- crates/zc-shared/src/zcode_protocol/index.rs: unverified: complete port of all 4,387 TS lines; differential tests pinned from lanes/o3/protocol_probe.ts (`./x js lanes/o3/protocol_probe.ts`); needs ~25 unported modules (legacy types, trace, database_startup, mcp_apps, model_config, browser_use backend/commands/result, bots, channel_mention, official_mcp_auth, verification_policy, sessions_index, ...)
- crates/zc-shared/src/zcode_session_visible_content.rs: unverified: complete port with tests; needs conversation_message_projection_policy.rs and zcode_protocol_legacy_types.rs
- crates/zc-shared/src/mcp.rs: unverified: complete port with the tests of test/mcp.test.ts; zero diagnostics in the file
- crates/zc-shared/src/zcode_protocol_v4/transport.rs: unverified: complete port with tests pinned from lanes/o3/transport_probe.ts; needs v4 delta, sessions_index, wire, workspace_config
- crates/zc-shared/src/web_remote_control.rs: unverified: complete port with the pure tests of test/webRemoteControl.test.ts; needs web_remote_control_rpc_transport, workspace_purpose, sessions_index_workflow_activity
- crates/zc-shared/src/platform.rs: unverified: complete port with tests; needs remote_workspace_connection, workspace_purpose, update
- crates/zc-shared/src/validation.rs: unverified: complete port of all 1,839 TS lines with tests (from test/webRemoteControl.test.ts and the goal defaults); needs task_realtime_core, source_server/release, providers, zcode_agent_policy and other unported modules
- crates/zc-shared/src/index.rs: unverified: complete barrel; besides unresolved modules, the whole-crate glob shows `ZCodeGoalVerificationTimelineType` / `ZCodeSeparatorDisplay` as ambiguous (defined by another lane's modules, not by o3 files)
- crates/zc-shared/src/channels.rs: not ported: out of time in this wave
