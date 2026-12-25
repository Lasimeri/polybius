# Port sheet: zcode-agent (file layers 0 to 7)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 37, lines: 21997 (service-order.tsv gives the node 21997 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 29 skeleton files (crates/zc-services/src/cua_permission_broker/index.rs, crates/zc-services/src/descriptors.rs, crates/zc-services/src/memory_diagnostics.rs, crates/zc-services/src/model_provider/account_provider_request_auth_service.rs, crates/zc-services/src/model_provider/account_request_auth_service.rs, crates/zc-services/src/plugin_ui_bridge/contract.rs, crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs, crates/zc-services/src/process/process_tree_snapshot.rs, crates/zc-services/src/process/process_tree_snapshot_async.rs, crates/zc-services/src/process/process_tree_terminator.rs, crates/zc-services/src/process/process_tree_types.rs, crates/zc-services/src/process/runtime_process_lifecycle.rs, crates/zc-services/src/runtime_tools/agent_proxy_env.rs, crates/zc-services/src/runtime_tools/provider_runtime_resolver.rs, crates/zc-services/src/session/automation_repo.rs, crates/zc-services/src/session/automation_service.rs, crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs, crates/zc-services/src/session/claude_native/claude_native_session_import_service.rs, crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs, crates/zc-services/src/session/legacy_task_session_file.rs, crates/zc-services/src/session/off_peak_task.rs, crates/zc-services/src/session/session_mailbox.rs, crates/zc-services/src/session/task_index_repo.rs, crates/zc-services/src/session/zcode_task_list_types.rs, crates/zc-services/src/session/zcode_task_service.rs, crates/zc-services/src/setting/setting.rs, crates/zc-services/src/task_facts/contract.rs, crates/zc-services/src/task_facts/index.rs, crates/zc-services/src/task_facts/repair_subagent_task_index.rs); 1 outside modules with no replacement (node:readline).
- Lines of files that wait on neither (through this directory's own files too): 2347.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/zcode-agent/zcodeAgentPluginParams.ts (file layer 0)
2. packages/services/src/zcode-agent/zcodeConfigOptions.ts (file layer 0)
3. packages/services/src/zcode-agent/zcodeProtocolTransport.ts (file layer 0)
4. packages/services/src/zcode-agent/automationToolPolicy.ts (file layer 0)
5. packages/services/src/zcode-agent/cuaOperationTurnTracker.ts (file layer 0)
6. packages/services/src/zcode-agent/zcodeAgentErrors.ts (file layer 0)
7. packages/services/src/zcode-agent/zcodeAgentPresentationSurface.ts (file layer 0)
8. packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts (file layer 0)
9. packages/services/src/zcode-agent/zcodeV4HostCommand.ts (file layer 0)
10. packages/services/src/zcode-agent/agentStderrCollector.ts (file layer 0)
11. packages/services/src/zcode-agent/botTopicAdmission.ts (file layer 0)
12. packages/services/src/zcode-agent/topicResourceBridge.ts (file layer 0)
13. packages/services/src/zcode-agent/topicResourceRelay.ts (file layer 0)
14. packages/services/src/zcode-agent/topicResourceRelayClient.ts (file layer 0)
15. packages/services/src/zcode-agent/zcodeAgentBrowserAmbientContext.ts (file layer 0)
16. packages/services/src/zcode-agent/zcodeStorageStartupGate.ts (file layer 0)
17. packages/services/src/zcode-agent/zcodeProtocolClient.ts (file layer 1)
18. packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts (file layer 1)
19. packages/services/src/zcode-agent/zcodeStdioTapDevConfig.ts (file layer 1)
20. packages/services/src/zcode-agent/modelTrajectoryFileTail.ts (file layer 1)
21. packages/services/src/zcode-agent/topicResourceRelayChannel.ts (file layer 1)
22. packages/services/src/zcode-agent/localRuntimeNetworkCapture.ts (file layer 2)
23. packages/services/src/zcode-agent/independentPlanSupport.ts (file layer 2)
24. packages/services/src/zcode-agent/modelTrajectory.ts (file layer 2)
25. packages/services/src/zcode-agent/pluginReferenceCatalogRequest.ts (file layer 2)
26. packages/services/src/zcode-agent/zcodeAgent.ts (file layer 3)
27. packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts (file layer 4)
28. packages/services/src/zcode-agent/groupAttachmentUpload.ts (file layer 4)
29. packages/services/src/zcode-agent/groupRuntimeSnapshot.ts (file layer 4)
30. packages/services/src/zcode-agent/zcodeSessionEventCoalescer.ts (file layer 4)
31. packages/services/src/zcode-agent/zcodeTaskIndexSyncer.ts (file layer 5)
32. packages/services/src/zcode-agent/zcodeStdioTransport.ts (file layer 5)
33. packages/services/src/zcode-agent/topicResourcePeers.ts (file layer 5)
34. packages/services/src/zcode-agent/topicResourceUpload.ts (file layer 5)
35. packages/services/src/zcode-agent/zcodeAgentProcessManager.ts (file layer 6)
36. packages/services/src/zcode-agent/zcodeTaskServiceAdapter.ts (file layer 6)
37. packages/services/src/zcode-agent/zcodeAgentService.ts (file layer 7)

## packages/services/src/zcode-agent/agentStderrCollector.ts

(a) 46 lines; ledger id 2087; Rust file crates/zc-services/src/zcode_agent/agent_stderr_collector.rs (skeleton)

(b) exports (kind name line):
- constant EXIT_STDERR_DRAIN_MS 4
- class AgentStderrCollector 7; public methods: constructor, waitForDrain

(c) leans on:
- outside node:readline [NONE FOUND]: createInterface
- outside node:stream (types only) [NONE FOUND]: Readable

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## packages/services/src/zcode-agent/automationToolPolicy.ts

(a) 24 lines; ledger id 2088; Rust file crates/zc-services/src/zcode_agent/automation_tool_policy.rs (skeleton)

(b) exports (kind name line):
- constant AUTOMATION_MUTATION_TOOL_NAMES 1
- function mergeAutomationMutationToolDenylist 3
- constant OFF_PEAK_MUTATION_TOOL_NAMES 16
- function mergeOffPeakMutationToolDenylist 18

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/offPeakAgentToolBridge.test.ts, 132, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/botTopicAdmission.ts

(a) 33 lines; ledger id 2089; Rust file crates/zc-services/src/zcode_agent/bot_topic_admission.rs (skeleton)

(b) exports (kind name line):
- function createBotTopicAdmission 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botTopicAdmission.test.ts, 68, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/cuaOperationTurnTracker.ts

(a) 338 lines; ledger id 2090; Rust file crates/zc-services/src/zcode_agent/cua_operation_turn_tracker.rs (skeleton)

(b) exports (kind name line):
- interface CuaOperationWorkspaceTarget 4
- interface CuaOperationState 9
- interface CuaOperationStateReporter 17
- interface CuaOperationTurnTracker 21
- function createCuaOperationTurnTracker 54

(c) leans on:
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeComputerUseOperationEvent
- NO LEDGER ROW: packages/zcode-cua/pip-session.js: type PipSessionEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/modelTrajectoryFileTail.ts

(a) 57 lines; ledger id 2096; Rust file crates/zc-services/src/zcode_agent/model_trajectory_file_tail.rs (skeleton)

(b) exports (kind name line):
- interface TrajectoryFileTail 9
- function resolveModelIODirs 16
- function sanitizeSessionSegment 25
- function readTrajectoryFileTail 32

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getDataBaseDir
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: open
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: open 1
- environment 1: homedir 1

## packages/services/src/zcode-agent/modelTrajectory.ts

(a) 457 lines; ledger id 2095; Rust file crates/zc-services/src/zcode_agent/model_trajectory.rs (skeleton)

(b) exports (kind name line):
- function readModelTrajectory 33

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type ZCodeModelTrajectory, type ZCodeModelTrajectoryCallSource, type ZCodeModelTrajectoryContentPart, type ZCodeModelTrajectoryMessage, type ZCodeModelTrajectoryRecord, type ZCodeModelTrajectoryUsage
- packages/services/src/zcode-agent/modelTrajectoryFileTail.ts -> crates/zc-services/src/zcode_agent/model_trajectory_file_tail.rs [skeleton]: readTrajectoryFileTail, resolveModelIODirs, sanitizeSessionSegment, type TrajectoryFileTail
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readdir 1
- clock 2: Date.now 2

## packages/services/src/zcode-agent/topicResourceBridge.ts

(a) 78 lines; ledger id 2098; Rust file crates/zc-services/src/zcode_agent/topic_resource_bridge.rs (skeleton)

(b) exports (kind name line):
- interface TopicResourceBridgeDependencies 11
- function createTopicResourceBridge 31

(c) leans on:
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeTopicResourceReadParams, type ZCodeTopicResourceReadResult, zcodeTopicResourceReadParamsSchema, zcodeTopicResourceReadResultSchema
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment

(d) tests that import it (path, lines, cases):
- packages/services/test/topicResourceBridge.test.ts, 116, 5

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/topicResourceRelay.ts

(a) 138 lines; ledger id 2100; Rust file crates/zc-services/src/zcode_agent/topic_resource_relay.rs (skeleton)

(b) exports (kind name line):
- interface TopicResourceRelayDependencies 13
- function createTopicResourceRelay 31

(c) leans on:
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: TOPIC_RESOURCE_RELAY_CHUNK_BYTES, type ZCodeTopicResourceRelayRequest, zcodeTopicResourceRelayChunkRequestSchema, zcodeTopicResourceRelayKeySchema, zcodeTopicResourceRelayMetadataSchema, zcodeTopicResourceRelayRequestSchema
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/topicResourceRelay.test.ts, 117, 5

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/topicResourceRelayChannel.ts

(a) 79 lines; ledger id 2101; Rust file crates/zc-services/src/zcode_agent/topic_resource_relay_channel.rs (skeleton)

(b) exports (kind name line):
- function createTopicResourceRelayChannel 13

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/channels.shared.ts: type IServerChannel
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type CancellationToken
- packages/services/src/zcode-agent/topicResourceRelay.ts -> crates/zc-services/src/zcode_agent/topic_resource_relay.rs [skeleton]: createTopicResourceRelay, type TopicResourceRelayDependencies
- packages/shared/src/channel-mention.ts -> crates/zc-shared/src/channel_mention.rs [ported]: channelReplyHostRequestSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeTopicResourceRelayKeySchema, zcodeTopicResourceRelayRequestSchema

(d) tests that import it (path, lines, cases):
- packages/services/test/topicResourceRelayChannel.test.ts, 50, 1

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/topicResourceRelayClient.ts

(a) 88 lines; ledger id 2102; Rust file crates/zc-services/src/zcode_agent/topic_resource_relay_client.rs (skeleton)

(b) exports (kind name line):
- function validateTopicResourceFromRelay 11
- function readTopicResourceFromRelay 32

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/channels.shared.ts: type IChannel
- NO LEDGER ROW: packages/rpc/src/foundation.ts: CancellationTokenSource
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: TOPIC_RESOURCE_RELAY_CHUNK_BYTES, zcodeTopicResourceRelayChunkSchema, zcodeTopicResourceRelayMetadataSchema, zcodeTopicResourceRelayRequestSchema
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/topicResourceRelayChannel.test.ts, 50, 1
- packages/services/test/topicResourceRelayClient.test.ts, 75, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentBrowserAmbientContext.ts

(a) 134 lines; ledger id 2105; Rust file crates/zc-services/src/zcode_agent/zcode_agent_browser_ambient_context.rs (skeleton)

(b) exports (kind name line):
- interface BrowserAmbientContextExecutor 10
- function collectBrowserAmbientContext 63

(c) leans on:
- packages/shared/src/browser-use/backend.ts -> crates/zc-shared/src/browser_use/backend.rs [ported]: type BrowserBackendDescriptor
- packages/shared/src/browser-use/command-metadata.ts -> crates/zc-shared/src/browser_use/command_metadata.rs [ported]: type BrowserClientMode
- packages/shared/src/browser-use/commands.ts -> crates/zc-shared/src/browser_use/commands.rs [ported]: type BrowserCommand
- packages/shared/src/browser-use/result.ts -> crates/zc-shared/src/browser_use/result.rs [ported]: browserCommandResultSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeBrowserAmbientContext
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeAgentBrowserAmbientContext.test.ts, 123, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentErrors.ts

(a) 20 lines; ledger id 2107; Rust file crates/zc-services/src/zcode_agent/zcode_agent_errors.rs (skeleton)

(b) exports (kind name line):
- constant ZCODE_AGENT_MCP_STATUS_MODE_UNSUPPORTED_ERROR_CODE 3
- class ZCodeAgentMcpStatusModeUnsupportedError 6; public methods: constructor
- function isZCodeAgentMcpStatusModeUnsupportedError 15

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeAgentErrors.rpc.test.ts, 42, 1
- packages/ui/test/mcpSettingsSectionStatusList.test.ts, 855, 24

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentPluginParams.ts

(a) 241 lines; ledger id 2108; Rust file crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeAgentWorkspaceTarget 9
- interface ZCodeAgentPluginMutationTarget 16
- interface ZCodeAgentPluginViewParams 31
- interface ZCodeAgentListMcpServerStatusesParams 35
- interface ZCodeAgentAddPluginMarketplaceParams 40
- interface ZCodeAgentRemovePluginMarketplaceParams 46
- interface ZCodeAgentUpdatePluginMarketplaceParams 50
- interface ZCodeAgentInstallPluginParams 55
- interface ZCodeAgentCancelPluginOperationParams 63
- interface ZCodeAgentUninstallPluginParams 67
- interface ZCodeAgentUpdatePluginParams 74
- interface ZCodeAgentRestoreBuiltinPluginParams 79
- interface ZCodeAgentConfigurePluginParams 83
- interface ZCodeAgentResetPluginConfigParams 91
- interface ZCodeAgentValidatePluginParams 96
- interface ZCodeAgentDescribePluginParams 102
- interface ZCodeAgentSetPluginEnabledParams 107
- interface ZCodeAgentPluginReferenceCatalogParams 117
- interface ZCodeAgentSkillReferenceCatalogParams 123
- interface ZCodeAgentReadMcpResourceParams 128
- type ZCodeAgentReadMcpResourceForUiParams 137
- interface ZCodeAgentCallMcpToolForUiParams 140
- interface ZCodeAgentListMcpResourcesForUiParams 151
- interface ZCodeAgentAppToolInstanceForUiParams 159
- interface ZCodeAgentRegisterAppToolsForUiParams 167
- interface ZCodeAgentAppToolCallForUiParams 170
- interface ZCodeAgentResolveAppToolCallForUiParams 173
- interface ZCodeAgentMcpResourceSubscriptionForUiParams 177
- interface ZCodeAgentCancelMcpToolCallForUiParams 186
- interface ZCodeAgentResolveSuggestedPluginReferenceParams 193
- interface ZCodeAgentCreateAutomationParams 202
- interface ZCodeAgentUpdateAutomationParams 216
- interface ZCodeAgentAutomationIdParams 230
- interface ZCodeAgentSetAutomationEnabledParams 234
- interface ZCodeAgentDeleteAutomationRunParams 239

(c) leans on:
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomationScheduleRule
- packages/shared/src/mcp-apps/appTools.ts -> crates/zc-shared/src/mcp_apps/app_tools.rs [ported]: type McpAppsAppToolCallResult, type McpAppsAppToolDescriptor
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpListMode

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteProjectFirstSubscription.test.ts, 154, 1
- packages/zcode-server-cli/test/taskActivityTracker.test.ts, 118, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentPresentationSurface.ts

(a) 24 lines; ledger id 2109; Rust file crates/zc-services/src/zcode_agent/zcode_agent_presentation_surface.rs (skeleton)

(b) exports (kind name line):
- type ZCodeAgentPresentationSurface 3
- interface ZCodeAgentPresentationHostFacts 5
- function resolveZCodeAgentPresentationSurface 12

(c) leans on:
- packages/shared/src/serviceAuthority.ts -> crates/zc-shared/src/service_authority.rs [ported]: type ServiceAuthorityMode

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeAgentPresentationSurface.test.ts, 38, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts

(a) 25 lines; ledger id 2112; Rust file crates/zc-services/src/zcode_agent/zcode_agent_spawn_cwd.rs (skeleton)

(b) exports (kind name line):
- function resolveZCodeAgentSpawnCwd 4

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat

(d) tests that import it (path, lines, cases):
- packages/desktop/test/hostDatabaseStartup.test.ts, 116, 3
- packages/services/test/zcodeAgentSpawnCwd.test.ts, 49, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts

(a) 68 lines; ledger id 2113; Rust file crates/zc-services/src/zcode_agent/zcode_agent_workflow_params.rs (skeleton)

(b) exports (kind name line):
- type ZCodeAgentSavedWorkflowTarget 17
- type ZCodeAgentListSavedWorkflowsParams 21
- type ZCodeAgentGetSavedWorkflowParams 23
- type ZCodeAgentUpdateSavedWorkflowMetaParams 27
- type ZCodeAgentDeleteSavedWorkflowParams 32
- type ZCodeAgentListSavedWorkflowRunsParams 36
- type ZCodeAgentMoveSavedWorkflowParams 46
- type ZCodeAgentSaveSavedWorkflowFromRunParams 53
- type ZCodeAgentFindSavedWorkflowForRunParams 64

(c) leans on:
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentWorkspaceTarget
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSavedWorkflowMeta, type ZCodeSavedWorkflowScope, type ZCodeWorkflowsForRunCandidate

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgent.ts

(a) 1031 lines; ledger id 2104; Rust file crates/zc-services/src/zcode_agent/zcode_agent.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeAgentSessionTarget 177
- interface ZCodeAgentResumeSessionParams 181
- interface ZCodeAgentInitializeResult 192
- interface ZCodeAgentRunAutomationNowResult 202
- interface ZCodeAgentWorkspaceRuntimeIdentity 206
- constant ZCODE_AGENT_RUNTIME_UNAVAILABLE_CODE 213
- type ZCodeAgentRuntimePolicy 215
- interface ZCodeAgentRuntimeLifecycleEvent 217
- type ZCodeAgentCuaPermissionObservation 223
- interface ZCodeAgentCreateSessionParams 226
- interface ZCodeAgentListSessionsParams 244
- interface ZCodeAgentListSessionSubagentsParams 250
- interface ZCodeAgentAppUsageParams 257
- interface ZCodeAgentTaskTokenUsageParams 262
- interface ZCodeAgentReadSessionParams 264
- interface ZCodeAgentReadSessionMessagesParams 274
- interface ZCodeAgentReadSessionEventsParams 279
- type ZCodeAgentReadWorkspacePresentationParams 284
- interface ZCodeAgentGrantWorkspaceHookTrustParams 286
- interface ZCodeAgentSendPromptParamsBase 291
- type ZCodeAgentSendPromptParams 311
- interface ZCodeAgentCompactParams 314
- interface ZCodeAgentGoalParams 320
- interface ZCodeAgentSetModelParams 327
- interface ZCodeAgentSetThoughtLevelParams 333
- interface ZCodeAgentSetModeParams 339
- interface ZCodeAgentGenerateWorkspaceTextParams 344
- interface ZCodeAgentTestModelConnectivityParams 360
- type ProviderRuntimeHeadersUiResponse 366
- interface ZCodeAgentRespondProviderRuntimeHeadersParams 370
- interface ZCodeAgentSessionRuntimePreferencesRequest 375
- interface ZCodeAgentRespondSessionRuntimePreferencesParams 379
- interface ZCodeAgentSessionSubscribeParams 386
- interface ZCodeAgentConversationSubscribeParams 400
- interface ZCodeAgentConversationUnsubscribeParams 407
- interface ZCodeAgentConversationResyncParams 412
- interface ZCodeAgentConversationRowsRangeParams 420
- type ZCodeAgentConversationPlansParams 428
- interface ZCodeAgentConversationWorkflowRunEventsParams 431
- interface ZCodeAgentConversationWorkflowRunsParams 438
- interface ZCodeAgentConversationWorkflowRunArtifactsParams 447
- interface ZCodeAgentConversationWorkflowRunArtifactDataParams 452
- interface ZCodeAgentConversationWorkflowRunArtifactReadParams 460
- interface ZCodeAgentConversationWorkflowRunWorkspaceParams 470
- interface ZCodeAgentConversationWorkflowRunNodeResultParams 475
- interface ZCodeAgentBackgroundBashOutputParams 482
- interface ZCodeAgentConversationFileChangesParams 486
- interface ZCodeAgentConversationFileRewindPreviewParams 492
- interface ZCodeAgentConversationCommandParams 498
- interface ZCodeAgentCommandsQueryParams 506
- interface ZCodeAgentAttachmentBeginParams 512
- interface ZCodeAgentAttachmentChunkParams 521
- interface ZCodeAgentAttachmentTerminalParams 527
- interface ZCodeAgentAttachmentReadParams 531
- interface ZCodeAgentConversationAttachmentReadParams 539
- interface ZCodeAgentConversationAttachmentStatParams 547
- interface ZCodeAgentAttachmentPreviewSourceParams 553
- interface ZCodeAgentConnectionFlowParams 560
- interface ZCodeAgentSessionsIndexSubscribeParams 565
- interface ZCodeAgentWorkspaceConfigSubscribeParams 582
- type ZCodeAgentServiceEvent 589
- interface ZCodeAgentAppRuntimePreferences 602
- interface ZCodeAgentLocalRuntimeChildProcesses 607
- interface ZCodeAgentStorageStartupSnapshot 615
- interface IZCodeAgentService 620
- constant IZCodeAgentService 1029
- re-export * of './zcodeAgentPluginParams.js' 128
- re-export * of './zcodeAgentWorkflowParams.js' 129

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event, type IDisposable
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: (whole module)
- packages/services/src/plugin-ui-bridge/samplingContract.ts -> crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs [skeleton]: (whole module)
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: (re-exports all), type ZCodeAgentAddPluginMarketplaceParams, type ZCodeAgentAppToolCallForUiParams, type ZCodeAgentAppToolInstanceForUiParams, type ZCodeAgentAutomationIdParams, type ZCodeAgentCallMcpToolForUiParams, type ZCodeAgentCancelMcpToolCallForUiParams, type ZCodeAgentCancelPluginOperationParams, type ZCodeAgentConfigurePluginParams, type ZCodeAgentCreateAutomationParams, type ZCodeAgentDeleteAutomationRunParams, type ZCodeAgentDescribePluginParams, type ZCodeAgentInstallPluginParams, type ZCodeAgentListMcpResourcesForUiParams, type ZCodeAgentListMcpServerStatusesParams, type ZCodeAgentMcpResourceSubscriptionForUiParams, type ZCodeAgentPluginReferenceCatalogParams, type ZCodeAgentPluginViewParams, type ZCodeAgentReadMcpResourceForUiParams, type ZCodeAgentReadMcpResourceParams, type ZCodeAgentRegisterAppToolsForUiParams, type ZCodeAgentRemovePluginMarketplaceParams, type ZCodeAgentResetPluginConfigParams, type ZCodeAgentResolveAppToolCallForUiParams, type ZCodeAgentResolveSuggestedPluginReferenceParams, type ZCodeAgentRestoreBuiltinPluginParams, type ZCodeAgentSetAutomationEnabledParams, type ZCodeAgentSetPluginEnabledParams, type ZCodeAgentSkillReferenceCatalogParams, type ZCodeAgentUninstallPluginParams, type ZCodeAgentUpdateAutomationParams, type ZCodeAgentUpdatePluginMarketplaceParams, type ZCodeAgentUpdatePluginParams, type ZCodeAgentValidatePluginParams, type ZCodeAgentWorkspaceTarget
- packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_workflow_params.rs [skeleton]: (re-exports all), type ZCodeAgentDeleteSavedWorkflowParams, type ZCodeAgentFindSavedWorkflowForRunParams, type ZCodeAgentGetSavedWorkflowParams, type ZCodeAgentListSavedWorkflowRunsParams, type ZCodeAgentListSavedWorkflowsParams, type ZCodeAgentMoveSavedWorkflowParams, type ZCodeAgentSaveSavedWorkflowFromRunParams, type ZCodeAgentUpdateSavedWorkflowMetaParams
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomation, type ZCodeAutomationRun
- packages/shared/src/background-bash-output.ts -> crates/zc-shared/src/background_bash_output.rs [ported]: type BackgroundBashOutputResult
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/dynamic-workflow-feature.ts -> crates/zc-shared/src/dynamic_workflow_feature.rs [ported]: type DynamicWorkflowMode
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- packages/shared/src/mcp-apps/schemas.ts -> crates/zc-shared/src/mcp_apps/schemas.rs [ported]: type PluginUiToolResultNotification
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/session-debug.ts -> crates/zc-shared/src/session_debug.rs [ported]: type SessionDebugSnapshot
- packages/shared/src/usage-stats.ts -> crates/zc-shared/src/usage_stats.rs [ported]: type AppUsageRange, type AppUsageSnapshot
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: type AgentLaneResourceSample
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: type ZCodeMessageWithParts, type ZCodeSessionInfo
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandAck, type CommandEnvelope, type CommandKey, type CommandsQueryResult
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: type ConversationRowTarget
- packages/shared/src/zcode-protocol-v4/cuaPermission.ts -> crates/zc-shared/src/zcode_protocol_v4/cua_permission.rs [ported]: type CuaPermissionObservation
- packages/shared/src/zcode-protocol-v4/index.ts -> crates/zc-shared/src/zcode_protocol_v4/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: type SessionsIndexReconcileResult
- packages/shared/src/zcode-protocol-v4/telemetry.ts -> crates/zc-shared/src/zcode_protocol_v4/telemetry.rs [ported]: type ConversationTelemetryFact
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type ClientHello, type ConversationTopicWireCandidate, type HelloMessage, type SessionsIndexTopicWireCandidate, type V4AttachmentBeginResult, type V4AttachmentChunkResult, type V4AttachmentCommitResult, type V4AttachmentPreviewSourceResult, type V4AttachmentReadResult, type V4ConnectionFlowState, type V4ConversationAttachmentReadResult, type V4ConversationAttachmentStatResult, type V4ConversationFileChangesResult, type V4ConversationFileRewindPreviewResult, type V4ConversationPlansResult, type V4ConversationResyncResult, type V4ConversationRowsRangeResult, type V4ConversationSubscribeResult, type V4ConversationWorkflowRunEventsResult, type V4ConversationWorkflowRunsResult, type V4SessionsIndexSubscribeResult, type V4WorkspaceConfigSubscribeResult, type WorkspaceConfigTopicWireCandidate
- packages/shared/src/zcode-protocol-v4/workflow-artifacts.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs [ported]: type V4ConversationWorkflowRunArtifactDataResult, type V4ConversationWorkflowRunArtifactReadResult, type V4ConversationWorkflowRunArtifactsResult
- packages/shared/src/zcode-protocol-v4/workflow-workspace.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_workspace.rs [ported]: type V4ConversationWorkflowRunNodeResultResult, type V4ConversationWorkflowRunWorkspaceResult
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeBrowserAmbientContext, type ZCodeDeliveryKind, type ZCodeMcpListResult, type ZCodeMcpReadResourceResult, type ZCodeMcpResourceSample, type ZCodeMcpTelemetryEvent, type ZCodeMcpUiAppToolAcceptedResult, type ZCodeMcpUiCallToolResult, type ZCodeMcpUiCancelCallResult, type ZCodeMcpUiListResourceTemplatesResult, type ZCodeMcpUiListResourcesResult, type ZCodeMcpUiReadResourceResult, type ZCodeMcpUiRegisterAppToolsResult, type ZCodeMcpUiUnregisterAppToolsResult, type ZCodePermissionRequestParams, type ZCodePluginOperationProgressNotification, type ZCodePluginsCancelOperationResult, type ZCodePluginsConfigureResult, type ZCodePluginsDescribeResult, type ZCodePluginsInstallResult, type ZCodePluginsListResult, type ZCodePluginsListUiSurfacesResult, type ZCodePluginsMarketplaceMutationResult, type ZCodePluginsOverviewResult, type ZCodePluginsReferenceCatalogResult, type ZCodePluginsRestoreBuiltinResult, type ZCodePluginsSetEnabledResult, type ZCodePluginsUninstallResult, type ZCodePluginsValidateResult, type ZCodeProcessChildProcess, type ZCodeProviderRuntimeHeadersCancelled, type ZCodeProviderRuntimeHeadersRequestParams, type ZCodeProviderTestModelConnectivityParams, type ZCodeProviderTestModelConnectivityResult, type ZCodeSessionCompactResult, type ZCodeSessionEvent, type ZCodeSessionGoalAction, type ZCodeSessionGoalResult, type ZCodeSessionImportHistory, type ZCodeSessionMode, type ZCodeSessionPersistence, type ZCodeSessionRequestRuntimePreferencesParams, type ZCodeSessionRuntimePreferencesResult, type ZCodeSessionSendResult, type ZCodeSessionStateSnapshot, type ZCodeSessionSubagentsResult, type ZCodeSkillsReferenceCatalogResult, type ZCodeStateUpdatedNotification, type ZCodeStorageStartupState, type ZCodeTaskTokenUsageResult, type ZCodeToolExecResource, type ZCodeUserInputRequestParams, type ZCodeUserInputResponse, type ZCodeWorkflowsDeleteResult, type ZCodeWorkflowsForRunResult, type ZCodeWorkflowsGetResult, type ZCodeWorkflowsListResult, type ZCodeWorkflowsMoveResult, type ZCodeWorkflowsRunsResult, type ZCodeWorkflowsSaveResult, and 5 more
- packages/shared/src/zcode-session-content-profile.ts -> crates/zc-shared/src/zcode_session_content_profile.rs [ported]: type ZCodeSessionContentProfile
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId, type ZCodeBackgroundTurnAttribution, type ZCodeTaskClientMode

(d) tests that import it (path, lines, cases):
- packages/desktop/test/connectDesktopSourceServer.test.ts, 162, 5
- packages/desktop/test/remoteProjectFirstSubscription.test.ts, 154, 1
- packages/desktop/test/windowHostControllerService.test.ts, 849, 13
- packages/desktop/test/windowHostSessionsIndexObserver.test.ts, 142, 2
- packages/desktop/test/windowTopicResourceRelay.test.ts, 98, 3
- packages/services/test/topicResourcePeers.test.ts, 53, 1
- packages/services/test/zcodeAgentConnectionScope.test.ts, 2153, 39
- packages/services/test/zcodeAgentErrors.rpc.test.ts, 42, 1
- packages/services/test/zcodeAgentResourceTelemetry.rpc.test.ts, 53, 1
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97
- packages/services/test/zcodeSessionEventCoalescer.test.ts, 168, 5
- packages/services/test/zcodeSessionService.test.ts, 942, 17
- packages/services/test/zcodeTaskIndexSyncer.test.ts, 3367, 59
- packages/ui/test/automationManagementStoreCreateLimit.test.ts, 96, 2
- packages/ui/test/automationManagementStoreRunNow.test.ts, 136, 4
- packages/ui/test/v4ConversationRuntimeRecycleSelfHeal.test.ts, 371, 9
- packages/ui/test/v4ResyncNotOwnedEvictionRace.test.ts, 312, 3
- packages/zcode-server-cli/test/taskActivityTracker.test.ts, 118, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/groupAttachmentUpload.ts

(a) 84 lines; ledger id 2091; Rust file crates/zc-services/src/zcode_agent/group_attachment_upload.rs (skeleton)

(b) exports (kind name line):
- function uploadBotGroupAttachments 14

(c) leans on:
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService, type ZCodeAgentSessionTarget
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile

(d) tests that import it (path, lines, cases):
- packages/services/test/botGroupAttachmentUpload.test.ts, 132, 4

(e) what it does to the world (calls):
- file system 1: readFile 1

## packages/services/src/zcode-agent/groupRuntimeSnapshot.ts

(a) 126 lines; ledger id 2092; Rust file crates/zc-services/src/zcode_agent/group_runtime_snapshot.rs (skeleton)

(b) exports (kind name line):
- function readBotGroupRuntimeSnapshot 12
- function waitBotGroupExecutionEnd 22

(c) leans on:
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService, type ZCodeAgentSessionTarget
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot, type SessionControl
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: conversationTopicFrameSchema, type ConversationTopicFrame, type ConversationTopicWireCandidate
- packages/shared/src/zcode-protocol-v4/wire-assembler.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_assembler.rs [ported]: TopicWireFrameAssembler

(d) tests that import it (path, lines, cases):
- packages/services/test/botGroupRuntimeSnapshot.test.ts, 259, 5
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts

(a) 1087 lines; ledger id 2106; Rust file crates/zc-services/src/zcode_agent/zcode_agent_connection_scope.rs (skeleton)

(b) exports (kind name line):
- type ZCodeAgentV4ClientMode 26
- interface ZCodeAgentV4ConnectionContext 28
- interface TrustedZCodeAgentV4UnsubscribeRoute 48
- function readTrustedZCodeAgentV4UnsubscribeRoute 57
- function readTrustedZCodeAgentV4Connection 72
- interface ZCodeAgentConnectionScope 233
- function createZCodeAgentConnectionScope 241
- function withTrustedZCodeAgentV4Connection 1087; declared as withTrustedConnection

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, Event, type Event, type IDisposable
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService, type ZCodeAgentConversationResyncParams, type ZCodeAgentConversationUnsubscribeParams, type ZCodeAgentRuntimePolicy
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentWorkspaceTarget
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: V4_WIRE_PROTOCOL_VERSION
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: sessionsIndexTopic
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: clientHelloSchema, clientSupportsWorkflowRunDeltas, conversationTopic, type ConversationTopicWireCandidate, type HelloMessage, type SessionsIndexTopicWireCandidate, type V4ConnectionFlowState, type WorkspaceConfigTopicWireCandidate
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: workspaceConfigTopic

(d) tests that import it (path, lines, cases):
- packages/services/test/conversationShareConnectionScope.test.ts, 202, 4
- packages/services/test/topicResourcePeers.test.ts, 53, 1
- packages/services/test/zcodeAgentConnectionScope.test.ts, 2153, 39
- packages/services/test/zcodeAgentService.toolExecResourceTelemetry.test.ts, 68, 1
- packages/services/test/zcodeAgentService.v4.test.ts, 2328, 41
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97
- packages/ui/test/v4ConversationRuntimeRecycleSelfHeal.test.ts, 371, 9
- packages/ui/test/v4ResyncNotOwnedEvictionRace.test.ts, 312, 3

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/zcode-agent/topicResourcePeers.ts

(a) 72 lines; ledger id 2099; Rust file crates/zc-services/src/zcode_agent/topic_resource_peers.rs (skeleton)

(b) exports (kind name line):
- function createTopicResourcePeers 13
- type TopicResourcePeers 72

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/channels.shared.ts: type IChannel
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts -> crates/zc-services/src/zcode_agent/zcode_agent_connection_scope.rs [skeleton]: readTrustedZCodeAgentV4Connection
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeTopicResourceRelayRequestSchema

(d) tests that import it (path, lines, cases):
- packages/services/test/topicResourcePeers.test.ts, 53, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeConfigOptions.ts

(a) 64 lines; ledger id 2114; Rust file crates/zc-services/src/zcode_agent/zcode_config_options.rs (skeleton)

(b) exports (kind name line):
- constant MODEL_CONFIG_ID 17
- constant MODE_CONFIG_ID 18
- constant THOUGHT_LEVEL_CONFIG_ID 19
- function formatModelPickerValue 21
- function formatTaskMetaModelSelectionFromSnapshot 46
- function normalizeAvailableZCodeMode 52
- function getZCodeAgentAvailableModes 56
- function settingsToConfigOptions 60

(c) leans on:
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: formatModelPickerValue, type ModelSelection
- packages/shared/src/zcode-agent-model-state.ts -> crates/zc-shared/src/zcode_agent_model_state.rs [ported]: getZCodeAgentAvailableModes, normalizeAvailableZCodeMode, zcodeSessionSettingsToZCodeConfigOptions
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: type ZCodeMessageWithParts
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionMode, type ZCodeSessionSettingsState, type ZCodeSessionStateSnapshot
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeConfigOption, type ZCodeTaskModeInfo

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeConfigOptions.test.ts, 45, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeProtocolTransport.ts

(a) 18 lines; ledger id 2116; Rust file crates/zc-services/src/zcode_agent/zcode_protocol_transport.rs (skeleton)

(b) exports (kind name line):
- type ZCodeProtocolTransportKind 4
- interface ZCodeProtocolTransportClosedEvent 6
- interface ZCodeProtocolTransport 12

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event, type IDisposable
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolMessage

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeProtocolClient.test.ts, 452, 14

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeSessionEventCoalescer.ts

(a) 202 lines; ledger id 2117; Rust file crates/zc-services/src/zcode_agent/zcode_session_event_coalescer.rs (skeleton)

(b) exports (kind name line):
- interface BackgroundSessionEventCoalescer 20
- function createBackgroundSessionEventCoalescer 105

(c) leans on:
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type ZCodeAgentServiceEvent
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionEvent

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeSessionEventCoalescer.test.ts, 168, 5

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/zcodeStdioTapDevConfig.ts

(a) 69 lines; ledger id 2118; Rust file crates/zc-services/src/zcode_agent/zcode_stdio_tap_dev_config.rs (skeleton)

(b) exports (kind name line):
- function isZCodeStdioTapDevVisible 11
- function getZCodeStdioTapDevDir 15
- function getZCodeStdioTapDevLogDir 19
- function getZCodeStdioTapDevStatePath 23
- function readZCodeStdioTapDevState 40
- function setZCodeStdioTapDevEnabled 52

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/services/src/runtime-tools/nodeEnv.ts -> crates/zc-services/src/runtime_tools/node_env.rs [ported]: isEffectiveDevelopmentNodeEnv
- packages/shared/src/platform.ts -> crates/zc-shared/src/platform.rs [ported]: type ZCodeStdioTapDevState
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, mkdirSync, readFileSync, writeFileSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 4: existsSync 1, mkdirSync 1, readFileSync 1, writeFileSync 1
- clock 1: new Date() 1

## packages/services/src/zcode-agent/zcodeStdioTransport.ts

(a) 401 lines; ledger id 2119; Rust file crates/zc-services/src/zcode_agent/zcode_stdio_transport.rs (skeleton)

(b) exports (kind name line):
- class ZCodeStdioTransport 35; public methods: constructor, dispose, disposeAndWait, send, waitForStderrDrain

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/process/processTreeSnapshot.ts -> crates/zc-services/src/process/process_tree_snapshot.rs [skeleton]: captureProcessGroupSnapshot
- packages/services/src/process/processTreeSnapshotAsync.ts -> crates/zc-services/src/process/process_tree_snapshot_async.rs [skeleton]: captureExitedRootDescendantsSnapshotAsync, captureProcessTreeSnapshotAsync
- packages/services/src/process/processTreeTerminator.ts -> crates/zc-services/src/process/process_tree_terminator.rs [skeleton]: terminateProcessTree, terminateProcessTreeAndWait
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessTreeSnapshot
- packages/services/src/zcode-agent/agentStderrCollector.ts -> crates/zc-services/src/zcode_agent/agent_stderr_collector.rs [skeleton]: AgentStderrCollector, EXIT_STDERR_DRAIN_MS
- packages/services/src/zcode-agent/zcodeProtocolTransport.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_transport.rs [skeleton]: type ZCodeProtocolTransport, type ZCodeProtocolTransportClosedEvent
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolMessage, zcodeProtocolMessageSchema
- outside node:child_process (types only) [PARTLY crates/zc-rt/src/child.rs]: ChildProcessWithoutNullStreams
- outside node:string_decoder [STANDS crates/zc-libs/src/encoding.rs]: StringDecoder

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeStdioTransport.processTree.test.ts, 65, 1
- packages/services/test/zcodeStdioTransport.test.ts, 496, 11

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- environment 4: process.env 1, process.platform 3
- clock 7: Date.now 7

## packages/services/src/zcode-agent/zcodeStorageStartupGate.ts

(a) 116 lines; ledger id 2120; Rust file crates/zc-services/src/zcode_agent/zcode_storage_startup_gate.rs (skeleton)

(b) exports (kind name line):
- class ZCodeStorageStartupGate 12; public methods: accept, constructor, dispose, isWaiting, snapshot, wait

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/shared/src/database-startup.ts -> crates/zc-shared/src/database_startup.rs [ported]: type DatabaseStartupErrorCode
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeStorageStartupState, zcodeStorageStartupStateSchema
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeStorageStartupGate.test.ts, 97, 5

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/zcode-agent/zcodeProtocolClient.ts

(a) 434 lines; ledger id 2115; Rust file crates/zc-services/src/zcode_agent/zcode_protocol_client.rs (skeleton)

(b) exports (kind name line):
- type ZCodeProtocolClientMethod 16
- interface ZCodeProtocolRequestTimeoutEvent 23
- constant DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS 50
- class ZCodeProtocolRequestTimeoutError 63; public methods: constructor
- class ZCodeProtocolClient 74; public methods: constructor, dispose, disposeAndWait, isDisposed, notify, pendingOperationRequestCount, pendingRequestCount, request, respond, respondError, transportKind

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, type IDisposable
- packages/services/src/zcode-agent/zcodeProtocolTransport.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_transport.rs [skeleton]: type ZCodeProtocolTransport
- packages/services/src/zcode-agent/zcodeStorageStartupGate.ts -> crates/zc-services/src/zcode_agent/zcode_storage_startup_gate.rs [skeleton]: ZCodeStorageStartupGate
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type V4Method
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolMethod, type ZCodeProtocolNotification, type ZCodeProtocolRequest, type ZCodeProtocolRequestId
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace
- outside zod (types only) [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/test/localRuntimeNetworkCapture.test.ts, 51, 1
- packages/services/test/zcodeProtocolClient.test.ts, 452, 14

(e) what it does to the world (calls):
- timers 2: setTimeout 2

## packages/services/src/zcode-agent/independentPlanSupport.ts

(a) 41 lines; ledger id 2093; Rust file crates/zc-services/src/zcode_agent/independent_plan_support.rs (skeleton)

(b) exports (kind name line):
- function ensureIndependentPlanSupport 7
- function supportsHistoryFirst 27

(c) leans on:
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: type ZCodeProtocolClient
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeProtocolMethods, zcodeRuntimeCapabilitiesSchema

(d) tests that import it (path, lines, cases):
- packages/services/test/independentPlanSupport.test.ts, 51, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/localRuntimeNetworkCapture.ts

(a) 66 lines; ledger id 2094; Rust file crates/zc-services/src/zcode_agent/local_runtime_network_capture.rs (skeleton)

(b) exports (kind name line):
- class LocalRuntimeNetworkCapture 11; public methods: register, setCaptureId
- constant localRuntimeNetworkCapture 66

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type IDisposable
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: type ZCodeProtocolClient
- packages/shared/src/networkCapture.ts -> crates/zc-shared/src/network_capture.rs [ported]: networkCaptureBatchSchema, type NetworkCaptureBatch
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeProtocolMethods, zcodeProtocolNotifications

(d) tests that import it (path, lines, cases):
- packages/services/test/localRuntimeNetworkCapture.test.ts, 51, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/pluginReferenceCatalogRequest.ts

(a) 28 lines; ledger id 2097; Rust file crates/zc-services/src/zcode_agent/plugin_reference_catalog_request.rs (skeleton)

(b) exports (kind name line):
- function requestPluginReferenceCatalog 9

(c) leans on:
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: type ZCodeProtocolClient
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginsReferenceCatalogParams, zcodePluginsReferenceCatalogResultSchema, zcodeProtocolMethods

(d) tests that import it (path, lines, cases):
- packages/services/test/pluginReferenceCatalogRequest.test.ts, 26, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/topicResourceUpload.ts

(a) 85 lines; ledger id 2103; Rust file crates/zc-services/src/zcode_agent/topic_resource_upload.rs (skeleton)

(b) exports (kind name line):
- function uploadTopicResourceToClient 18

(c) leans on:
- packages/services/src/zcode-agent/groupAttachmentUpload.ts -> crates/zc-services/src/zcode_agent/group_attachment_upload.rs [skeleton]: uploadBotGroupAttachments
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type ZCodeAgentSessionTarget
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: type ZCodeProtocolClient
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: V4_METHODS, v4AttachmentAbortResultSchema, v4AttachmentBeginResultSchema, v4AttachmentChunkResultSchema, v4AttachmentCommitResultSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeTopicResourceReadResultSchema
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-agent/zcodeAgentProcessManager.ts

(a) 1495 lines; ledger id 2110; Rust file crates/zc-services/src/zcode_agent/zcode_agent_process_manager.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeAgentCommand 42
- interface ZCodeAgentCommandResolverContext 53
- type ZCodeAgentCommandResolver 60
- interface ZCodeAgentProcessManagerOptions 64
- function buildE2EAgentCoverageEnv 187
- interface ZCodeAgentRuntimeRestartedEvent 212
- interface ZCodeAgentRuntimeLifecycleEvent 217
- interface ZCodeAgentRuntimeIdentity 225
- function resolveDefaultZCodeAgentCommand 443
- function wrapZCodeAgentCommandWithStdioTapDevProxy 505
- class ZCodeAgentProcessManager 543; public methods: canStart, constructor, disposeAll, disposeAllAndWait, disposeWorkspace, getClient, getExistingClient, getRuntimeIdentity, getStorageStartupState, listManagedProcesses, markReady

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/services/src/process/processTreeTerminator.ts -> crates/zc-services/src/process/process_tree_terminator.rs [skeleton]: shouldSpawnInDetachedProcessGroup
- packages/services/src/process/runtimeProcessLifecycle.ts -> crates/zc-services/src/process/runtime_process_lifecycle.rs [skeleton]: type RuntimeProcessLifecycleReporter
- packages/services/src/runtime-tools/agentProxyEnv.ts -> crates/zc-services/src/runtime_tools/agent_proxy_env.rs [skeleton]: buildAgentWorkspaceIdentityEnv
- packages/services/src/runtime-tools/nodeEnv.ts -> crates/zc-services/src/runtime_tools/node_env.rs [ported]: isEffectiveDevelopmentNodeEnv
- packages/services/src/runtime-tools/providerRuntimeResolver.ts -> crates/zc-services/src/runtime_tools/provider_runtime_resolver.rs [skeleton]: findZCodeAgentRuntimeBinary, findZCodeAgentRuntimeNodeBundle
- packages/services/src/zcode-agent/localRuntimeNetworkCapture.ts -> crates/zc-services/src/zcode_agent/local_runtime_network_capture.rs [skeleton]: localRuntimeNetworkCapture
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type ZCodeAgentStorageStartupSnapshot
- packages/services/src/zcode-agent/zcodeAgentPresentationSurface.ts -> crates/zc-services/src/zcode_agent/zcode_agent_presentation_surface.rs [skeleton]: type ZCodeAgentPresentationSurface
- packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts -> crates/zc-services/src/zcode_agent/zcode_agent_spawn_cwd.rs [skeleton]: resolveZCodeAgentSpawnCwd
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: ZCodeProtocolClient
- packages/services/src/zcode-agent/zcodeStdioTapDevConfig.ts -> crates/zc-services/src/zcode_agent/zcode_stdio_tap_dev_config.rs [skeleton]: readZCodeStdioTapDevState
- packages/services/src/zcode-agent/zcodeStdioTransport.ts -> crates/zc-services/src/zcode_agent/zcode_stdio_transport.rs [skeleton]: ZCodeStdioTransport
- packages/shared/src/node/genUiPaths.ts -> crates/zc-shared/src/node/gen_ui_paths.rs [ported]: GEN_UI_OUTPUT_DIRECTORY, GEN_UI_OUTPUT_ROOT_ENV
- packages/shared/src/process-diagnostic.ts -> crates/zc-shared/src/process_diagnostic.rs [ported]: ZCODE_AGENT_LIFECYCLE_LOG_MARKER, ZCODE_PROCESS_DIAGNOSTIC_MESSAGE_MAX_CHARS, ZCODE_PROCESS_DIAGNOSTIC_NAME_MAX_CHARS, ZCODE_PROCESS_DIAGNOSTIC_STACK_MAX_CHARS, parseZCodeProcessDiagnostic
- packages/shared/src/runtimeEnv.ts -> crates/zc-shared/src/runtime_env.rs [ported]: ZCODE_RUNTIME_ENV_KEY, resolveZCodeRuntimeEnv, sanitizeZCodeRuntimeEnv
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER
- packages/shared/src/zcode-agent-runtime.ts -> crates/zc-shared/src/zcode_agent_runtime.rs [ported]: ZCODE_AGENT_RUNTIME
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: ChildProcessWithoutNullStreams, spawn
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, mkdirSync, writeFileSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, isAbsolute, join, resolve

(d) tests that import it (path, lines, cases):
- packages/services/src/zcode-agent/genUiOutputEnv.test.ts, 37, 1

(e) what it does to the world (calls):
- file system 5: existsSync 3, mkdirSync 1, writeFileSync 1
- child processes 1: spawn 1
- timers 1: setTimeout 1
- environment 14: process.cwd 1, process.env 7, process.execPath 3, process.platform 1, process.versions 2
- clock 12: Date.now 12

## packages/services/src/zcode-agent/zcodeAgentService.ts

(a) 6764 lines; ledger id 2111; Rust file crates/zc-services/src/zcode_agent/zcode_agent_service.rs (skeleton)

(b) exports (kind name line):
- function supportsLegacyRemoteTaskAllowlist 493
- function toProtocolOffPeakTaskSnapshot 1127
- constant OFF_PEAK_INTERNAL_ERROR_CODE 1148
- constant OFF_PEAK_INTERNAL_ERROR_MESSAGE 1149
- function resolveOffPeakAllowedModels 1176
- function resolveOffPeakCreateModel 1190
- function resolveOffPeakToolSelection 1204
- function createZCodeAgentService 1216

(c) leans on:
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: type ModelSelectionView
- packages/provider/src/model-selection-config.ts -> crates/zc-provider/src/model_selection_config.rs [ported]: completeNewModelSelection
- packages/provider/src/sources.ts -> crates/zc-provider/src/sources.rs [ported]: type AccountProviderConfigSnapshot, type ProviderSource
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, type IDisposable
- NO LEDGER ROW: packages/services/src/coding-plan-subscription/codingPlanSubscription.ts: type OffPeakClientConfig
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/memoryDiagnostics.ts -> crates/zc-services/src/memory_diagnostics.rs [skeleton]: registerMemoryDiagnosticsProvider
- packages/services/src/model-provider/accountProviderRequestAuthService.ts -> crates/zc-services/src/model_provider/account_provider_request_auth_service.rs [skeleton]: type AccountRequestAuthMaterial
- packages/services/src/model-provider/accountRequestAuthService.ts -> crates/zc-services/src/model_provider/account_request_auth_service.rs [skeleton]: type IAccountRequestAuthService
- NO LEDGER ROW: packages/services/src/official-mcp/officialMcpIssuanceAudit.ts: createOfficialMcpIssuanceAudit
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getDataBaseDir
- packages/services/src/session/automationRepo.ts -> crates/zc-services/src/session/automation_repo.rs [skeleton]: AutomationRepo
- packages/services/src/session/automationService.ts -> crates/zc-services/src/session/automation_service.rs [skeleton]: AutomationService
- packages/services/src/session/offPeakTask.ts -> crates/zc-services/src/session/off_peak_task.rs [skeleton]: type IOffPeakTaskService
- packages/services/src/session/taskIndexRepo.ts -> crates/zc-services/src/session/task_index_repo.rs [skeleton]: TaskIndexRepo
- packages/services/src/zcode-agent/automationToolPolicy.ts -> crates/zc-services/src/zcode_agent/automation_tool_policy.rs [skeleton]: mergeAutomationMutationToolDenylist, mergeOffPeakMutationToolDenylist
- packages/services/src/zcode-agent/cuaOperationTurnTracker.ts -> crates/zc-services/src/zcode_agent/cua_operation_turn_tracker.rs [skeleton]: createCuaOperationTurnTracker, type CuaOperationStateReporter, type CuaOperationWorkspaceTarget
- packages/services/src/zcode-agent/independentPlanSupport.ts -> crates/zc-services/src/zcode_agent/independent_plan_support.rs [skeleton]: ensureIndependentPlanSupport, supportsHistoryFirst
- packages/services/src/zcode-agent/pluginReferenceCatalogRequest.ts -> crates/zc-services/src/zcode_agent/plugin_reference_catalog_request.rs [skeleton]: requestPluginReferenceCatalog
- packages/services/src/zcode-agent/topicResourceBridge.ts -> crates/zc-services/src/zcode_agent/topic_resource_bridge.rs [skeleton]: createTopicResourceBridge
- packages/services/src/zcode-agent/topicResourceUpload.ts -> crates/zc-services/src/zcode_agent/topic_resource_upload.rs [skeleton]: uploadTopicResourceToClient
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: ZCODE_AGENT_RUNTIME_UNAVAILABLE_CODE, type IZCodeAgentService, type ZCodeAgentAppRuntimePreferences, type ZCodeAgentAppUsageParams, type ZCodeAgentAttachmentBeginParams, type ZCodeAgentAttachmentChunkParams, type ZCodeAgentAttachmentPreviewSourceParams, type ZCodeAgentAttachmentReadParams, type ZCodeAgentAttachmentTerminalParams, type ZCodeAgentBackgroundBashOutputParams, type ZCodeAgentCommandsQueryParams, type ZCodeAgentCompactParams, type ZCodeAgentConnectionFlowParams, type ZCodeAgentConversationAttachmentReadParams, type ZCodeAgentConversationAttachmentStatParams, type ZCodeAgentConversationCommandParams, type ZCodeAgentConversationFileChangesParams, type ZCodeAgentConversationFileRewindPreviewParams, type ZCodeAgentConversationPlansParams, type ZCodeAgentConversationResyncParams, type ZCodeAgentConversationRowsRangeParams, type ZCodeAgentConversationSubscribeParams, type ZCodeAgentConversationUnsubscribeParams, type ZCodeAgentConversationWorkflowRunArtifactDataParams, type ZCodeAgentConversationWorkflowRunArtifactReadParams, type ZCodeAgentConversationWorkflowRunArtifactsParams, type ZCodeAgentConversationWorkflowRunEventsParams, type ZCodeAgentConversationWorkflowRunNodeResultParams, type ZCodeAgentConversationWorkflowRunWorkspaceParams, type ZCodeAgentConversationWorkflowRunsParams, type ZCodeAgentCreateSessionParams, type ZCodeAgentCuaPermissionObservation, type ZCodeAgentGenerateWorkspaceTextParams, type ZCodeAgentGoalParams, type ZCodeAgentGrantWorkspaceHookTrustParams, type ZCodeAgentInitializeResult, type ZCodeAgentListSessionSubagentsParams, type ZCodeAgentListSessionsParams, type ZCodeAgentReadSessionEventsParams, type ZCodeAgentReadSessionMessagesParams, type ZCodeAgentReadSessionParams, type ZCodeAgentReadWorkspacePresentationParams, type ZCodeAgentRespondProviderRuntimeHeadersParams, type ZCodeAgentRespondSessionRuntimePreferencesParams, type ZCodeAgentResumeSessionParams, type ZCodeAgentRuntimeLifecycleEvent, type ZCodeAgentSendPromptParams, type ZCodeAgentServiceEvent, type ZCodeAgentSessionRuntimePreferencesRequest, type ZCodeAgentSessionSubscribeParams, type ZCodeAgentSessionTarget, type ZCodeAgentSessionsIndexSubscribeParams, type ZCodeAgentSetModeParams, type ZCodeAgentSetModelParams, type ZCodeAgentSetThoughtLevelParams, type ZCodeAgentTaskTokenUsageParams, type ZCodeAgentTestModelConnectivityParams, type ZCodeAgentWorkspaceConfigSubscribeParams
- packages/services/src/zcode-agent/zcodeAgentBrowserAmbientContext.ts -> crates/zc-services/src/zcode_agent/zcode_agent_browser_ambient_context.rs [skeleton]: collectBrowserAmbientContext, type BrowserAmbientContextExecutor
- packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts -> crates/zc-services/src/zcode_agent/zcode_agent_connection_scope.rs [skeleton]: readTrustedZCodeAgentV4Connection, readTrustedZCodeAgentV4UnsubscribeRoute, type ZCodeAgentV4ConnectionContext
- packages/services/src/zcode-agent/zcodeAgentErrors.ts -> crates/zc-services/src/zcode_agent/zcode_agent_errors.rs [skeleton]: ZCodeAgentMcpStatusModeUnsupportedError
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentAddPluginMarketplaceParams, type ZCodeAgentAppToolCallForUiParams, type ZCodeAgentAppToolInstanceForUiParams, type ZCodeAgentAutomationIdParams, type ZCodeAgentCallMcpToolForUiParams, type ZCodeAgentCancelMcpToolCallForUiParams, type ZCodeAgentCancelPluginOperationParams, type ZCodeAgentConfigurePluginParams, type ZCodeAgentCreateAutomationParams, type ZCodeAgentDeleteAutomationRunParams, type ZCodeAgentDescribePluginParams, type ZCodeAgentInstallPluginParams, type ZCodeAgentListMcpResourcesForUiParams, type ZCodeAgentListMcpServerStatusesParams, type ZCodeAgentMcpResourceSubscriptionForUiParams, type ZCodeAgentPluginReferenceCatalogParams, type ZCodeAgentPluginViewParams, type ZCodeAgentReadMcpResourceForUiParams, type ZCodeAgentReadMcpResourceParams, type ZCodeAgentRegisterAppToolsForUiParams, type ZCodeAgentRemovePluginMarketplaceParams, type ZCodeAgentResetPluginConfigParams, type ZCodeAgentResolveAppToolCallForUiParams, type ZCodeAgentResolveSuggestedPluginReferenceParams, type ZCodeAgentRestoreBuiltinPluginParams, type ZCodeAgentSetAutomationEnabledParams, type ZCodeAgentSetPluginEnabledParams, type ZCodeAgentSkillReferenceCatalogParams, type ZCodeAgentUninstallPluginParams, type ZCodeAgentUpdateAutomationParams, type ZCodeAgentUpdatePluginMarketplaceParams, type ZCodeAgentUpdatePluginParams, type ZCodeAgentValidatePluginParams, type ZCodeAgentWorkspaceTarget
- packages/services/src/zcode-agent/zcodeAgentProcessManager.ts -> crates/zc-services/src/zcode_agent/zcode_agent_process_manager.rs [skeleton]: ZCodeAgentProcessManager, type ZCodeAgentProcessManagerOptions
- packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_workflow_params.rs [skeleton]: type ZCodeAgentDeleteSavedWorkflowParams, type ZCodeAgentFindSavedWorkflowForRunParams, type ZCodeAgentGetSavedWorkflowParams, type ZCodeAgentListSavedWorkflowRunsParams, type ZCodeAgentListSavedWorkflowsParams, type ZCodeAgentMoveSavedWorkflowParams, type ZCodeAgentSaveSavedWorkflowFromRunParams, type ZCodeAgentSavedWorkflowTarget, type ZCodeAgentUpdateSavedWorkflowMetaParams
- packages/services/src/zcode-agent/zcodeProtocolClient.ts -> crates/zc-services/src/zcode_agent/zcode_protocol_client.rs [skeleton]: ZCodeProtocolRequestTimeoutError, type ZCodeProtocolClient
- packages/services/src/zcode-agent/zcodeSessionEventCoalescer.ts -> crates/zc-services/src/zcode_agent/zcode_session_event_coalescer.rs [skeleton]: createBackgroundSessionEventCoalescer
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomation, type ZCodeAutomationRun
- packages/shared/src/background-bash-output.ts -> crates/zc-shared/src/background_bash_output.rs [ported]: backgroundBashOutputResultSchema
- packages/shared/src/channel-mention.ts -> crates/zc-shared/src/channel_mention.rs [ported]: channelReplyRequestSchema, type ChannelReplyHostRequest, type ChannelReplyResult
- packages/shared/src/dynamic-workflow-feature.ts -> crates/zc-shared/src/dynamic_workflow_feature.rs [ported]: DEFAULT_DYNAMIC_WORKFLOW_MODE, applyDynamicWorkflowUserMode, createDynamicWorkflowClientConfig, isDynamicWorkflowModeEnabled, normalizeDynamicWorkflowMode, type DynamicWorkflowClientConfig, type DynamicWorkflowMode
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/localTtft.ts -> crates/zc-shared/src/local_ttft.rs [ported]: type LocalTtftFacts
- packages/shared/src/log-format.ts -> crates/zc-shared/src/log_format.rs [ported]: formatLogPrefix
- packages/shared/src/mcp-apps/sampling.ts -> crates/zc-shared/src/mcp_apps/sampling.rs [ported]: MCP_APPS_SAMPLING_TRANSPORT_TIMEOUT_MS
- packages/shared/src/mcp-apps/schemas.ts -> crates/zc-shared/src/mcp_apps/schemas.rs [ported]: pluginUiToolResultNotificationSchema, type PluginUiToolResultNotification
- packages/shared/src/model-selection-types.ts -> crates/zc-shared/src/model_selection_types.rs [ported]: ZCODE_AGENT_PROVIDER_NOT_READY_CODE, ZCODE_AGENT_PROVIDER_NOT_READY_REASON
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: ZCODE_MODEL_REASONING_SEPARATOR, type ModelSelection
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: offPeakControlParamsSchema, offPeakControlResultSchema, offPeakLifecycleNotificationSchema, type OffPeakControlParams, type OffPeakLifecycleNotification
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: OFF_PEAK_PROVIDER_IDS
- packages/shared/src/official-mcp-auth.ts -> crates/zc-shared/src/official_mcp_auth.rs [ported]: summarizeOfficialMcpIdentityHeaders
- packages/shared/src/processResourceSample.ts -> crates/zc-shared/src/process_resource_sample.rs [ported]: type ProcessResourceCliLane
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: isRemoteWorkspaceIdentity
- packages/shared/src/request-security-edition/verification-policy.ts -> crates/zc-shared/src/request_security_edition/verification_policy.rs [ported]: allowRequestVerificationHeaders, requestVerificationInteractionAvailable, requiresRequestVerification
- packages/shared/src/session-debug.ts -> crates/zc-shared/src/session_debug.rs [ported]: sessionDebugSnapshotSchema
- packages/shared/src/subagent-runtime-config.ts -> crates/zc-shared/src/subagent_runtime_config.rs [ported]: subagentRuntimeConfigSchema, type SubagentRuntimeConfig
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: type AgentLaneResourceSample
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isAuxiliarySessionKind
- packages/shared/src/zcode-protocol-v4/attachment-faults.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_faults.rs [ported]: ZCODE_ATTACHMENT_FAULT_CODES, ZCodeAttachmentFaultError
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: commandAckSchema, commandPayloadSchemas, commandsQueryParamsSchema, commandsQueryResultSchema, isSessionHistoryManagementCommand, type CommandAck, type CommandEnvelope
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS, V4_WIRE_PROTOCOL_VERSION
- packages/shared/src/zcode-protocol-v4/cuaPermission.ts -> crates/zc-shared/src/zcode_protocol_v4/cua_permission.rs [ported]: cuaPermissionObservationSchema
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: sessionsIndexReconcileResultSchema, sessionsIndexTopic
- packages/shared/src/zcode-protocol-v4/telemetry.ts -> crates/zc-shared/src/zcode_protocol_v4/telemetry.rs [ported]: conversationTelemetryFactSchema, type ConversationTelemetryFact
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: MAX_LEGACY_TASK_IDS_PER_SUBSCRIBE, V4_METHODS, V4_NOTIFICATIONS, clientHelloSchema, conversationTopic, conversationTopicWireCandidateSchema, sessionsIndexTopicWireCandidateSchema, type ConversationTopicWireCandidate, type SessionsIndexTopicWireCandidate, type WorkspaceConfigTopicWireCandidate, v4AttachmentAbortResultSchema, v4AttachmentBeginResultSchema, v4AttachmentChunkResultSchema, v4AttachmentCommitResultSchema, v4AttachmentPreviewSourceParamsSchema, v4AttachmentPreviewSourceResultSchema, v4AttachmentReadParamsSchema, v4AttachmentReadResultSchema, v4BackgroundBashOutputParamsSchema, v4ConnectionFlowResultSchema, v4ConversationAttachmentReadParamsSchema, v4ConversationAttachmentReadResultSchema, v4ConversationAttachmentStatParamsSchema, v4ConversationAttachmentStatResultSchema, v4ConversationFileChangesResultSchema, v4ConversationFileRewindPreviewResultSchema, v4ConversationPlansResultSchema, v4ConversationResyncResultSchema, v4ConversationRowsRangeResultSchema, v4ConversationSubscribeResultSchema, v4ConversationUsageResultSchema, v4ConversationWorkflowRunEventsResultSchema, v4ConversationWorkflowRunsResultSchema, v4SessionsIndexSubscribeResultSchema, v4UsageStatsResultSchema, v4WorkspaceConfigSubscribeResultSchema, workspaceConfigTopicWireCandidateSchema
- packages/shared/src/zcode-protocol-v4/wire-codec.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_codec.rs [ported]: utf8JsonByteLength
- packages/shared/src/zcode-protocol-v4/workflow-artifacts.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs [ported]: v4ConversationWorkflowRunArtifactDataResultSchema, v4ConversationWorkflowRunArtifactReadResultSchema, v4ConversationWorkflowRunArtifactsResultSchema
- packages/shared/src/zcode-protocol-v4/workflow-workspace.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_workspace.rs [ported]: v4ConversationWorkflowRunNodeResultResultSchema, v4ConversationWorkflowRunWorkspaceResultSchema
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: workspaceConfigTopic
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: ZCODE_PROTOCOL_NAME, ZCODE_PROTOCOL_VERSION, ZCODE_SESSION_RUNTIME_PREFERENCES_REQUEST_TIMEOUT_MS, type ZCodeMcpResourceSample, type ZCodeMcpTelemetryEvent, type ZCodePluginOperationProgressNotification, type ZCodeProcessChildProcess, type ZCodeProtocolRequestId, type ZCodeProviderRuntimeHeadersCancelled, type ZCodeProviderRuntimeHeadersRequestParams, type ZCodeSavedWorkflowScope, type ZCodeSessionEvent, type ZCodeSessionRuntimePreferencesResult, type ZCodeSessionRuntimePreferencesScope, type ZCodeSessionStateSnapshot, type ZCodeStateUpdatedNotification, type ZCodeToolExecResource, type ZCodeTopicResourceReadParams, type ZCodeWorkspacePresentation, type ZCodeWorkspaceRef, zcodeAutomationCheckTaskBindingParamsSchema, zcodeAutomationCreateParamsSchema, zcodeAutomationDeleteParamsSchema, zcodeAutomationListParamsSchema, zcodeAutomationUpdateParamsSchema, zcodeBrowserExecuteParamsSchema, zcodeBrowserListParamsSchema, zcodeComputerUseOperationEventSchema, zcodeMcpListResultSchema, zcodeMcpReadResourceResultSchema, zcodeMcpResourceSamplesSchema, zcodeMcpTelemetryEventSchema, zcodeMcpUiAppToolAcceptedResultSchema, zcodeMcpUiCallToolResultSchema, zcodeMcpUiCancelCallResultSchema, zcodeMcpUiCloseInstanceResultSchema, zcodeMcpUiListResourceTemplatesResultSchema, zcodeMcpUiListResourcesResultSchema, zcodeMcpUiOpenInstanceResultSchema, zcodeMcpUiReadResourceResultSchema, zcodeMcpUiRegisterAppToolsResultSchema, zcodeMcpUiResourceSubscriptionResultSchema, zcodeMcpUiSamplingResultSchema, zcodeMcpUiUnregisterAppToolsResultSchema, zcodeOffPeakCreateParamsSchema, zcodeOffPeakListParamsSchema, zcodeOfficialMcpAuthHeadersRequestParamsSchema, zcodePermissionRequestParamsSchema, zcodePluginOperationProgressNotificationSchema, zcodePluginsCancelOperationResultSchema, zcodePluginsConfigureResultSchema, zcodePluginsDescribeResultSchema, zcodePluginsInstallResultSchema, zcodePluginsListResultSchema, zcodePluginsListUiSurfacesResultSchema, zcodePluginsMarketplaceMutationResultSchema, zcodePluginsOverviewResultSchema, zcodePluginsResolveSuggestedReferenceResultSchema, zcodePluginsRestoreBuiltinResultSchema, zcodePluginsSetEnabledResultSchema, and 47 more
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId, type ZCodePromptAttachment, type ZCodeTaskMode
- NO LEDGER ROW: packages/zcode-cua/pip-session.js: type PipSessionEvent
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: mkdirSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/offPeakAgentToolBridge.test.ts, 132, 7
- packages/services/test/officialMcpAuthRemoteRouting.test.ts, 473, 9
- packages/services/test/zcodeAgentService.accountRequestAuth.test.ts, 173, 3
- packages/services/test/zcodeAgentService.dynamicWorkflowPolicy.test.ts, 669, 25
- packages/services/test/zcodeAgentService.mcpTelemetry.test.ts, 133, 2
- packages/services/test/zcodeAgentService.offPeakRpcErrorSanitize.test.ts, 219, 6
- packages/services/test/zcodeAgentService.offPeakToolPolicy.test.ts, 173, 6
- packages/services/test/zcodeAgentService.pluginOperationProgress.test.ts, 90, 1
- packages/services/test/zcodeAgentService.providerRegistry.test.ts, 1343, 17
- packages/services/test/zcodeAgentService.resourceTelemetry.test.ts, 132, 1
- packages/services/test/zcodeAgentService.savedWorkflows.test.ts, 471, 14
- packages/services/test/zcodeAgentService.subagentRuntimeConfig.test.ts, 114, 1
- packages/services/test/zcodeAgentService.toolExecResourceTelemetry.test.ts, 68, 1
- packages/services/test/zcodeAgentService.v4.test.ts, 2328, 41
- packages/services/test/zcodeAgentService.workspaceHookTrust.test.ts, 61, 1

(e) what it does to the world (calls):
- file system 1: mkdirSync 1
- timers 2: setTimeout 2
- environment 1: process.pid 1
- clock 43: Date.now 34, performance.now 9

## packages/services/src/zcode-agent/zcodeV4HostCommand.ts

(a) 164 lines; ledger id 2123; Rust file crates/zc-services/src/zcode_agent/zcode_v4_host_command.rs (skeleton)

(b) exports (kind name line):
- function uuidv7 19
- function getHostV4ClientId 38
- interface CreateHostCommandEnvelopeInput 42
- function createHostCommandEnvelope 61
- class ZCodeV4CommandRejectedError 85; public methods: constructor
- function assertV4CommandAckOk 108
- function sendHostCasCommandV4 128

(c) leans on:
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: COMMANDS_REQUIRING_BASE_REVISION, ROW_TARGETING_COMMANDS, type CommandAck, type CommandEnvelope, type CommandPayloadMap, type CommandType
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomBytes

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 2: Date.now 2

## packages/services/src/zcode-agent/zcodeTaskIndexSyncer.ts

(a) 1955 lines; ledger id 2121; Rust file crates/zc-services/src/zcode_agent/zcode_task_index_syncer.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeTaskIndexTerminalEvent 86
- interface ZCodeTaskIndexReadyEvent 92
- interface ZCodeTaskIndexSyncer 98
- function createZCodeTaskIndexSyncer 265

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, type Event, type IDisposable
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/session/taskIndexRepo.ts -> crates/zc-services/src/session/task_index_repo.rs [skeleton]: TaskIndexRepo
- packages/services/src/session/zcodeTaskListTypes.ts -> crates/zc-services/src/session/zcode_task_list_types.rs [skeleton]: type ZCodeWorkspaceEventSubscriptionParams
- packages/services/src/task-facts/contract.ts -> crates/zc-services/src/task_facts/contract.rs [skeleton]: type TaskFactMutation
- packages/services/src/task-facts/index.ts -> crates/zc-services/src/task_facts/index.rs [skeleton]: createTaskFacts
- packages/services/src/task-facts/repairSubagentTaskIndex.ts -> crates/zc-services/src/task_facts/repair_subagent_task_index.rs [skeleton]: repairSubagentTaskIndex
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: ZCODE_AGENT_RUNTIME_UNAVAILABLE_CODE, type IZCodeAgentService, type ZCodeAgentSessionTarget
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentWorkspaceTarget
- packages/services/src/zcode-agent/zcodeConfigOptions.ts -> crates/zc-services/src/zcode_agent/zcode_config_options.rs [skeleton]: formatTaskMetaModelSelectionFromSnapshot
- packages/services/src/zcode-agent/zcodeV4HostCommand.ts -> crates/zc-services/src/zcode_agent/zcode_v4_host_command.rs [skeleton]: assertV4CommandAckOk, createHostCommandEnvelope
- packages/shared/src/model-selection-types.ts -> crates/zc-shared/src/model_selection_types.rs [ported]: ZCODE_AGENT_PROVIDER_NOT_READY_CODE
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isAuxiliarySessionKind, type ZCodeMessagePart
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: sessionsIndexTopic, type SessionSummary
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type SessionPhase
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: sessionsIndexTopicFrameSchema, type SessionsIndexTopicFrame, type SessionsIndexTopicWireCandidate, type V4SessionsIndexSubscribeResult, type V4WorkspaceConfigSubscribeResult, type WorkspaceConfigTopicFrame, type WorkspaceConfigTopicWireCandidate, workspaceConfigTopicFrameSchema
- packages/shared/src/zcode-protocol-v4/wire-assembler.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_assembler.rs [ported]: TopicWireFrameAssembler
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: workspaceConfigTopic
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionMode, type ZCodeSessionStateSnapshot
- packages/shared/src/zcode-session-visible-content.ts -> crates/zc-shared/src/zcode_session_visible_content.rs [ported]: getZCodeUserVisibleMessages, isZCodeGoalContinuationReminderText, isZCodeModelOnlySyntheticUserMessage
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskGoal, type ZCodeTaskMeta, type ZCodeTaskMode
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: generateTraceId, type ZCodeWorkspaceEvent, type ZCodeWorkspaceTaskListChanged

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97
- packages/services/test/zcodeSessionService.test.ts, 942, 17
- packages/services/test/zcodeTaskIndexSyncer.test.ts, 3367, 59

(e) what it does to the world (calls):
- timers 5: setTimeout 5
- clock 3: Date.now 3

## packages/services/src/zcode-agent/zcodeTaskServiceAdapter.ts

(a) 5845 lines; ledger id 2122; Rust file crates/zc-services/src/zcode_agent/zcode_task_service_adapter.rs (skeleton)

(b) exports (kind name line):
- function createZCodeTaskServiceAdapter 246

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, Event
- NO LEDGER ROW: packages/rpc/src/network-telemetry-middleware.ts: emitNetworkTelemetryObservation, type NetworkObservation
- packages/services/src/cua-permission-broker/index.ts -> crates/zc-services/src/cua_permission_broker/index.rs [skeleton]: type CuaProductMcpServerResolver
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/memoryDiagnostics.ts -> crates/zc-services/src/memory_diagnostics.rs [skeleton]: registerMemoryDiagnosticsProvider
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getLegacyDeletedTaskSessionSnapshotPath, getLegacyTaskSessionSnapshotPath
- packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs [skeleton]: claudeNativeSessionImportRepo
- packages/services/src/session/claude-native/claudeNativeSessionImportService.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_service.rs [skeleton]: importClaudeNativeSessions
- packages/services/src/session/claude-native/importedClaudeHistoryRepair.ts -> crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs [skeleton]: repairImportedClaudeSessionSnapshot
- packages/services/src/session/legacyTaskSessionFile.ts -> crates/zc-services/src/session/legacy_task_session_file.rs [skeleton]: safeParseLegacyTaskSessionFile
- packages/services/src/session/sessionMailbox.ts -> crates/zc-services/src/session/session_mailbox.rs [skeleton]: type SessionMessageDeliveryResult, type SessionMessageSendRequested
- packages/services/src/session/taskIndexRepo.ts -> crates/zc-services/src/session/task_index_repo.rs [skeleton]: TaskIndexRepo
- packages/services/src/session/zcodeTaskListTypes.ts -> crates/zc-services/src/session/zcode_task_list_types.rs [skeleton]: type ZCodeTaskListQuery, type ZCodeTaskListResult, type ZCodeWorkspaceEventSubscriptionParams
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type IZCodeTaskService, type ZCodeArchivedTaskDeletionResult, type ZCodeTaskReadyOutcome, type ZCodeTaskTerminalOutcome
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/services/src/zcode-agent/automationToolPolicy.ts -> crates/zc-services/src/zcode_agent/automation_tool_policy.rs [skeleton]: AUTOMATION_MUTATION_TOOL_NAMES, OFF_PEAK_MUTATION_TOOL_NAMES
- packages/services/src/zcode-agent/botTopicAdmission.ts -> crates/zc-services/src/zcode_agent/bot_topic_admission.rs [skeleton]: createBotTopicAdmission
- packages/services/src/zcode-agent/groupAttachmentUpload.ts -> crates/zc-services/src/zcode_agent/group_attachment_upload.rs [skeleton]: uploadBotGroupAttachments
- packages/services/src/zcode-agent/groupRuntimeSnapshot.ts -> crates/zc-services/src/zcode_agent/group_runtime_snapshot.rs [skeleton]: readBotGroupRuntimeSnapshot, waitBotGroupExecutionEnd
- packages/services/src/zcode-agent/modelTrajectory.ts -> crates/zc-services/src/zcode_agent/model_trajectory.rs [skeleton]: readModelTrajectory
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService, type ZCodeAgentServiceEvent
- packages/services/src/zcode-agent/zcodeAgentConnectionScope.ts -> crates/zc-services/src/zcode_agent/zcode_agent_connection_scope.rs [skeleton]: createZCodeAgentConnectionScope
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentWorkspaceTarget
- packages/services/src/zcode-agent/zcodeConfigOptions.ts -> crates/zc-services/src/zcode_agent/zcode_config_options.rs [skeleton]: MODEL_CONFIG_ID, MODE_CONFIG_ID, THOUGHT_LEVEL_CONFIG_ID, formatModelPickerValue, formatTaskMetaModelSelectionFromSnapshot, getZCodeAgentAvailableModes, normalizeAvailableZCodeMode, settingsToConfigOptions
- packages/services/src/zcode-agent/zcodeTaskIndexSyncer.ts -> crates/zc-services/src/zcode_agent/zcode_task_index_syncer.rs [skeleton]: type ZCodeTaskIndexReadyEvent, type ZCodeTaskIndexSyncer, type ZCodeTaskIndexTerminalEvent
- packages/services/src/zcode-agent/zcodeV4HostCommand.ts -> crates/zc-services/src/zcode_agent/zcode_v4_host_command.rs [skeleton]: assertV4CommandAckOk, createHostCommandEnvelope, sendHostCasCommandV4
- packages/shared/src/background-task-control-merge.ts -> crates/zc-shared/src/background_task_control_merge.rs [ported]: mergeZCodeBackgroundTaskControlItems
- packages/shared/src/background-task-controls.ts -> crates/zc-shared/src/background_task_controls.rs [ported]: parseZCodeBackgroundTaskControlItems, type ZCodeBackgroundTaskControlItem
- packages/shared/src/background-task-notifications.ts -> crates/zc-shared/src/background_task_notifications.rs [ported]: attachZCodeBackgroundTaskNotificationToRaw, collectZCodeBackgroundTaskNotificationsByToolUseId, parseZCodeBackgroundTaskNotificationText, type ZCodeBackgroundTaskNotificationInfo, zcodeBackgroundTaskNotificationToolUpdateStatus
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/custom-model-value.ts -> crates/zc-shared/src/custom_model_value.rs [ported]: decodeCustomModelValue
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: parseModelPickerValue, type ModelSelection
- packages/shared/src/streaming-tool-input-preview.ts -> crates/zc-shared/src/streaming_tool_input_preview.rs [ported]: appendZCodeStreamingToolInputDelta, buildZCodeStreamingToolInputPreview, markZCodeStreamingToolInputPreviewMaterialized, shouldMaterializeZCodeStreamingToolInputPreview
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/tool-plan-adapter.ts -> crates/zc-shared/src/tool_plan_adapter.rs [ported]: extractPlanStepsFromToolInput, extractPlanStepsFromToolOutput, isMainAgentToolProjectionSource
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER
- packages/shared/src/zcode-api-retry-status.ts -> crates/zc-shared/src/zcode_api_retry_status.rs [ported]: isZCodeModelRetryRecoveryProgressPayload, normalizeZCodeApiRetryStatus, zcodeApiRetryFromModelNetworkStatusPayload, zcodeApiRetryFromStreamRecoveryPayload
- packages/shared/src/zcode-network-debug-status.ts -> crates/zc-shared/src/zcode_network_debug_status.rs [ported]: zcodeTaskNetworkDebugStatusFromPayload
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isAuxiliarySessionKind, textFromZCodeMessageParts, type ZCodeMessagePart, type ZCodeMessageWithParts, zcodeContextUsageBreakdownSchema
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandPayloadMap
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: errorAttributionSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeDeliveryKind, type ZCodePermissionRequestParams, type ZCodeSessionEvent, type ZCodeSessionMode, type ZCodeSessionSettingsState, type ZCodeSessionStateSnapshot, type ZCodeStateUpdatedNotification, type ZCodeTaskTokenUsageResult, type ZCodeUserInputRequestParams, type ZCodeUserInputResponse, zcodeSessionSettingsStateSchema
- packages/shared/src/zcode-session-task-status.ts -> crates/zc-shared/src/zcode_session_task_status.rs [ported]: deriveZCodeTaskStatusFromSessionSnapshot
- packages/shared/src/zcode-session-visible-content.ts -> crates/zc-shared/src/zcode_session_visible_content.rs [ported]: getZCodeGoalActiveIterationCount, getZCodeGoalIterationByAssistantMessageId, getZCodeUserVisibleMessages, resolveZCodeVisibleSessionTitle
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type InputId, type TraceId, type ZCodeApiRetryStatus, type ZCodeAssistantMessageFeedback, type ZCodeBackgroundTurnAttribution, type ZCodeConfigOption, type ZCodeContextCompactionTimelineMeta, type ZCodeGoalVerificationTimelineMeta, type ZCodePermissionOption, type ZCodePermissionRequest, type ZCodePersistedMessage, type ZCodePersistedMessagePart, type ZCodePersistedToolCall, type ZCodePlanStep, type ZCodePromptAttachment, type ZCodeProvider, type ZCodeSessionFile, type ZCodeSlashCommand, type ZCodeStreamEvent, type ZCodeTaskClientMode, type ZCodeTaskGoal, type ZCodeTaskGoalStats, type ZCodeTaskMeta, type ZCodeTaskMode, type ZCodeTaskRuntimeCommand, type ZCodeTaskSnapshot, type ZCodeTimelineMeta, type ZCodeTimelineStatus, type ZCodeTimelineTrigger, type ZCodeTodoGroup, type ZCodeTurnSteerCommandKind, type ZCodeTurnSteerSource, type ZCodeUsage
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: createSessionTraceId, generateTraceId, type ZCodeCancelTaskCommandResult, type ZCodeCodexConnectivityCheckResult, type ZCodeEnqueueTaskCommandResult, type ZCodeError, type ZCodeImportSessionsResult, type ZCodeImportableSessionCandidate, type ZCodeSwitchAgentResult, type ZCodeSyncTaskSessionBindingResult, type ZCodeTaskCreateResult, type ZCodeTaskSnapshotBody, type ZCodeTaskSnapshotRefContent, type ZCodeTaskSnapshotToolCallsSlice, type ZCodeWorkspaceEvent, type ZCodeWorkspaceTaskListChanged
- packages/shared/src/zcode-tool-projection-memory.ts -> crates/zc-shared/src/zcode_tool_projection_memory.rs [ported]: createZCodeToolProjectionMemory, finalizeZCodeToolProjectionInput, forgetZCodeToolProjectionMetadata, resolveZCodeToolProjectionMetadata, type ZCodeToolProjectionMemory
- packages/shared/src/zcodePersistedMessageMerge.ts -> crates/zc-shared/src/zcode_persisted_message_merge.rs [ported]: coalesceConsecutiveZCodeAssistants
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, readFileSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97

(e) what it does to the world (calls):
- file system 3: existsSync 2, readFileSync 1
- timers 2: queueMicrotask 2
- environment 2: homedir 1, process.env 1
- clock 40: Date.now 39, new Date() 1
