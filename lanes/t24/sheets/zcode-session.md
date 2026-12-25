# Port sheet: zcode-session (file layers 4 to 6)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 867 (service-order.tsv gives the node 867 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 7 skeleton files (crates/zc-services/src/cua_permission_broker/index.rs, crates/zc-services/src/descriptors.rs, crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs, crates/zc-services/src/session/mcp_workspace_scope.rs, crates/zc-services/src/zcode_agent/zcode_agent.rs, crates/zc-services/src/zcode_agent/zcode_config_options.rs, crates/zc-services/src/zcode_agent/zcode_task_index_syncer.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/zcode-session/zcodeSession.ts (file layer 4)
2. packages/services/src/zcode-session/importedClaudeSessionRepair.ts (file layer 5)
3. packages/services/src/zcode-session/zcodeSessionApiRetry.ts (file layer 5)
4. packages/services/src/zcode-session/zcodeSessionDraftRegistry.ts (file layer 5)
5. packages/services/src/zcode-session/zcodeSessionService.ts (file layer 6)

## packages/services/src/zcode-session/zcodeSession.ts

(a) 172 lines; ledger id 2155; Rust file crates/zc-services/src/zcode_session/zcode_session.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeSessionWorkspaceTarget 24
- type ZCodeSessionReadWorkspacePresentationParams 30
- interface ZCodeTaskTarget 32
- interface ZCodeSessionCreateParams 36
- interface ZCodeSessionResumeParams 49
- interface ZCodeSessionListParams 60
- interface ZCodeSessionReadParams 64
- interface ZCodeSessionMessagesParams 70
- interface ZCodeSessionEventsParams 75
- interface ZCodeSessionSetModelParams 80
- interface ZCodeSessionSetThoughtLevelParams 86
- interface ZCodeSessionSetModeParams 92
- interface ZCodeSessionRespondProviderRuntimeHeadersParams 97
- interface ZCodeSessionSubscribeParams 102
- type ZCodeSessionServiceEvent 112
- interface ZCodeSessionInitializeResult 125
- interface ZCodeSessionWorkspaceRuntimeIdentity 135
- interface IZCodeSessionService 142
- constant IZCodeSessionService 170

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type ProviderRuntimeHeadersUiResponse
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: type ZCodeMessageWithParts, type ZCodeSessionInfo
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeDeliveryKind, type ZCodePermissionRequestParams, type ZCodeProviderRuntimeHeadersRequestParams, type ZCodeSessionEvent, type ZCodeSessionImportHistory, type ZCodeSessionMode, type ZCodeSessionPersistence, type ZCodeSessionStateSnapshot, type ZCodeStateUpdatedNotification, type ZCodeUserInputRequestParams, type ZCodeUserInputResponse, type ZCodeWorkspacePresentation
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId

(d) tests that import it (path, lines, cases):
- packages/ui/test/zcodeDraftSkillInvalidation.test.ts, 90, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-session/importedClaudeSessionRepair.ts

(a) 36 lines; ledger id 2154; Rust file crates/zc-services/src/zcode_session/imported_claude_session_repair.rs (skeleton)

(b) exports (kind name line):
- function repairEmptyImportedClaudeSessionSnapshot 12

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/session/claude-native/importedClaudeHistoryRepair.ts -> crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs [skeleton]: repairImportedClaudeSessionSnapshot
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/services/src/zcode-session/zcodeSession.ts -> crates/zc-services/src/zcode_session/zcode_session.rs [skeleton]: type ZCodeSessionReadParams, type ZCodeSessionResumeParams
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionStateSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-session/zcodeSessionApiRetry.ts

(a) 131 lines; ledger id 2156; Rust file crates/zc-services/src/zcode_session/zcode_session_api_retry.rs (skeleton)

(b) exports (kind name line):
- function createZCodeSessionApiRetryRuntimeTracker 12

(c) leans on:
- packages/services/src/zcode-session/zcodeSession.ts -> crates/zc-services/src/zcode_session/zcode_session.rs [skeleton]: type ZCodeSessionServiceEvent, type ZCodeTaskTarget
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-api-retry-status.ts -> crates/zc-shared/src/zcode_api_retry_status.rs [ported]: isZCodeModelRetryRecoveryProgressPayload, normalizeZCodeApiRetryStatus, zcodeApiRetryFromModelNetworkStatusPayload, zcodeApiRetryFromStreamRecoveryPayload
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionApiRetryStatus, type ZCodeSessionStateSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-session/zcodeSessionDraftRegistry.ts

(a) 38 lines; ledger id 2157; Rust file crates/zc-services/src/zcode_session/zcode_session_draft_registry.rs (skeleton)

(b) exports (kind name line):
- function createZCodeDeferredDraftRegistry 15

(c) leans on:
- packages/services/src/zcode-session/zcodeSession.ts -> crates/zc-services/src/zcode_session/zcode_session.rs [skeleton]: type ZCodeSessionWorkspaceTarget, type ZCodeTaskTarget
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionStateSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/zcode-session/zcodeSessionService.ts

(a) 490 lines; ledger id 2158; Rust file crates/zc-services/src/zcode_session/zcode_session_service.rs (skeleton)

(b) exports (kind name line):
- function createZCodeSessionService 47

(c) leans on:
- packages/services/src/cua-permission-broker/index.ts -> crates/zc-services/src/cua_permission_broker/index.rs [skeleton]: type CuaProductMcpServerResolver
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/session/mcpWorkspaceScope.ts -> crates/zc-services/src/session/mcp_workspace_scope.rs [skeleton]: appendWorkspaceToFilesystemMcpServers
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/services/src/zcode-agent/zcodeConfigOptions.ts -> crates/zc-services/src/zcode_agent/zcode_config_options.rs [skeleton]: formatModelPickerValue
- packages/services/src/zcode-agent/zcodeTaskIndexSyncer.ts -> crates/zc-services/src/zcode_agent/zcode_task_index_syncer.rs [skeleton]: type ZCodeTaskIndexSyncer
- packages/services/src/zcode-session/importedClaudeSessionRepair.ts -> crates/zc-services/src/zcode_session/imported_claude_session_repair.rs [skeleton]: repairEmptyImportedClaudeSessionSnapshot
- packages/services/src/zcode-session/zcodeSession.ts -> crates/zc-services/src/zcode_session/zcode_session.rs [skeleton]: type IZCodeSessionService, type ZCodeSessionCreateParams, type ZCodeSessionEventsParams, type ZCodeSessionListParams, type ZCodeSessionMessagesParams, type ZCodeSessionReadParams, type ZCodeSessionReadWorkspacePresentationParams, type ZCodeSessionResumeParams, type ZCodeSessionSetModeParams, type ZCodeSessionSetModelParams, type ZCodeSessionSetThoughtLevelParams, type ZCodeSessionWorkspaceTarget, type ZCodeTaskTarget
- packages/services/src/zcode-session/zcodeSessionApiRetry.ts -> crates/zc-services/src/zcode_session/zcode_session_api_retry.rs [skeleton]: createZCodeSessionApiRetryRuntimeTracker
- packages/services/src/zcode-session/zcodeSessionDraftRegistry.ts -> crates/zc-services/src/zcode_session/zcode_session_draft_registry.rs [skeleton]: createZCodeDeferredDraftRegistry
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionStateSnapshot
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: createSessionTraceId, type ZCodeWorkspaceTaskListChanged

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeSessionService.test.ts, 942, 17

(e) what it does to the world (calls):
- clock 12: Date.now 12
