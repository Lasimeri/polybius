# Port sheet: session (file layers 0 to 5)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 46, lines: 14450 (service-order.tsv gives the node 14450 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 10 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/model_provider/account_provider_request_auth_service.rs, crates/zc-services/src/model_provider/account_request_auth_service.rs, crates/zc-services/src/node_require.rs, crates/zc-services/src/project_storage/contract.rs, crates/zc-services/src/project_storage/index.rs, crates/zc-services/src/providers/api/request_id_headers.rs, crates/zc-services/src/providers/source_headers.rs, crates/zc-services/src/task_groups/migration_v6.rs, crates/zc-services/src/task_groups/repository.rs); 2 outside modules with no replacement (node:module, node:readline).
- Lines of files that wait on neither (through this directory's own files too): 3669.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/session/zcodeTaskListTypes.ts (file layer 0)
2. packages/services/src/session/automationCronValidation.ts (file layer 0)
3. packages/services/src/session/legacyTaskSessionFile.ts (file layer 0)
4. packages/services/src/session/sessionTitle.ts (file layer 0)
5. packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts (file layer 0)
6. packages/services/src/session/claude-native/jsonLineRecord.ts (file layer 0)
7. packages/services/src/session/sessionMailbox.ts (file layer 0)
8. packages/services/src/session/offPeakWorkspaceIdentityMigration.ts (file layer 0)
9. packages/services/src/session/taskChangeSummary.ts (file layer 0)
10. packages/services/src/session/automationIntervalCarrier.ts (file layer 0)
11. packages/services/src/session/claude-native/importedClaudeTaskFileFilter.ts (file layer 0)
12. packages/services/src/session/mcpWorkspaceScope.ts (file layer 0)
13. packages/services/src/session/offPeakResidentExecutions.ts (file layer 0)
14. packages/services/src/session/sessionModeOptions.ts (file layer 0)
15. packages/services/src/session/sessionRealtimePort.ts (file layer 0)
16. packages/services/src/session/tasksDatabase/controller-remote-schema-v4.ts (file layer 0)
17. packages/services/src/session/tasksDatabase/official-glm-selection-v3.ts (file layer 0)
18. packages/services/src/session/tasksDatabase/provider-selection-v2.ts (file layer 0)
19. packages/services/src/session/tasksDatabase/schema-v1.ts (file layer 0)
20. packages/services/src/session/tasksDatabase/source-server-schema-v5.ts (file layer 0)
21. packages/services/src/session/continuousStreamCoalescer.ts (file layer 0)
22. packages/services/src/session/fileChangeTracker.ts (file layer 0)
23. packages/services/src/session/toolPlanAdapter.ts (file layer 0)
24. packages/services/src/session/zcodeTaskService.ts (file layer 1)
25. packages/services/src/session/tasksDatabase/migrations.ts (file layer 1)
26. packages/services/src/session/offPeakTask.ts (file layer 1)
27. packages/services/src/session/automationCron.ts (file layer 1)
28. packages/services/src/session/claude-native/buildImportedClaudeTaskFile.ts (file layer 1)
29. packages/services/src/session/claude-native/sessionHistoryJsonl.ts (file layer 1)
30. packages/services/src/session/claude-native/claudeNativeSessionHeadParser.ts (file layer 1)
31. packages/services/src/session/claude-native/persistImportedClaudeTask.ts (file layer 1)
32. packages/services/src/session/tasksDatabase/prepared.ts (file layer 2)
33. packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts (file layer 2)
34. packages/services/src/session/claude-native/claudeNativeSessionImportParser.ts (file layer 2)
35. packages/services/src/session/offPeakMockGateway.ts (file layer 2)
36. packages/services/src/session/sourceServerWorkspaceAliasRepo.ts (file layer 2)
37. packages/services/src/session/controllerRemoteIdentityMigration.ts (file layer 2)
38. packages/services/src/session/automationRepo.ts (file layer 3)
39. packages/services/src/session/offPeakTaskRepo.ts (file layer 3)
40. packages/services/src/session/claude-native/importedClaudeHistoryRepair.ts (file layer 3)
41. packages/services/src/session/offPeakRuntimeModel.ts (file layer 3)
42. packages/services/src/session/taskIndexRepo.ts (file layer 4)
43. packages/services/src/session/automationService.ts (file layer 4)
44. packages/services/src/session/offPeakServerClient.ts (file layer 4)
45. packages/services/src/session/claude-native/claudeNativeSessionImportService.ts (file layer 5)
46. packages/services/src/session/offPeakTaskService.ts (file layer 5)

## packages/services/src/session/automationCronValidation.ts

(a) 85 lines; ledger id 2042; Rust file crates/zc-services/src/session/automation_cron_validation.rs (skeleton)

(b) exports (kind name line):
- function isValidCronExpr 5
- class InvalidAutomationScheduleRuleError 16; public methods: constructor
- function assertValidAutomationScheduleRule 40

(c) leans on:
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomationScheduleRule
- outside croner [STANDS crates/zc-libs/src/cron.rs]: Cron

(d) tests that import it (path, lines, cases):
- packages/services/test/automationCron.test.ts, 382, 28
- packages/services/test/automationRepo.test.ts, 1907, 69

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/automationCron.ts

(a) 350 lines; ledger id 2041; Rust file crates/zc-services/src/session/automation_cron.rs (skeleton)

(b) exports (kind name line):
- function scheduleRuleDefinition 16
- class StaleOneShotAutomationScheduleError 30; public methods: constructor
- function isOneShotAutomation 44
- function computeNextRunAt 59
- function buildRelativeDelaySchedule 69
- function computeInitialAutomationNextRunAt 90
- function computeScheduleRuleNextRunAt 133
- function inferMinuteIntervalScheduleRule 223
- function buildIntervalScheduleRule 291
- function computeAutomationNextRunAt 343
- function isValidCronExpr 5; passed on from packages/services/src/session/automationCronValidation.ts

(c) leans on:
- packages/services/src/session/automationCronValidation.ts -> crates/zc-services/src/session/automation_cron_validation.rs [skeleton]: isValidCronExpr
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomation, type ZCodeAutomationScheduleRule
- outside croner [STANDS crates/zc-libs/src/cron.rs]: Cron

(d) tests that import it (path, lines, cases):
- packages/services/test/automationCron.test.ts, 382, 28
- packages/services/test/automationRepo.test.ts, 1907, 69

(e) what it does to the world (calls):
- clock 3: Date.now 3

## packages/services/src/session/automationIntervalCarrier.ts

(a) 72 lines; ledger id 2043; Rust file crates/zc-services/src/session/automation_interval_carrier.rs (skeleton)

(b) exports (kind name line):
- class InvalidAutomationIntervalCarrierError 11; public methods: constructor
- function assertValidAutomationIntervalCarrier 25
- function forceIntervalCarrierRecurring 68

(c) leans on:
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ZCodeAutomationIntervalUnit, type ZCodeAutomationScheduleRule, type ZCodeAutomationUpdateParams

(d) tests that import it (path, lines, cases):
- packages/services/test/automationRepo.test.ts, 1907, 69

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts

(a) 18 lines; ledger id 2047; Rust file crates/zc-services/src/session/claude_native/claude_native_imported_session_types.rs (skeleton)

(b) exports (kind name line):
- type ClaudeNativeImportSourceProvider 4
- interface ClaudeNativeImportedSessionSource 6

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePersistedMessage, type ZCodeTaskPersistStatus

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/importedClaudeTaskFileFilter.ts

(a) 56 lines; ledger id 2053; Rust file crates/zc-services/src/session/claude_native/imported_claude_task_file_filter.rs (skeleton)

(b) exports (kind name line):
- constant DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS 3
- function filterImportedClaudeTaskFilePaths 50

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/jsonLineRecord.ts

(a) 14 lines; ledger id 2054; Rust file crates/zc-services/src/session/claude_native/json_line_record.rs (skeleton)

(b) exports (kind name line):
- type JsonLineRecord 1
- function isObjectRecord 3
- function readTrimmedString 7

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/sessionHistoryJsonl.ts

(a) 53 lines; ledger id 2056; Rust file crates/zc-services/src/session/claude_native/session_history_jsonl.rs (skeleton)

(b) exports (kind name line):
- function readJsonLinesFile 15
- function readJsonLinesFileHead 21

(c) leans on:
- packages/services/src/session/claude-native/jsonLineRecord.ts -> crates/zc-services/src/session/claude_native/json_line_record.rs [skeleton]: type JsonLineRecord
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: createReadStream
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:readline [NONE FOUND]: createInterface

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: createReadStream 1, readFile 1

## packages/services/src/session/continuousStreamCoalescer.ts

(a) 226 lines; ledger id 2057; Rust file crates/zc-services/src/session/continuous_stream_coalescer.rs (skeleton)

(b) exports (kind name line):
- function createContinuousStreamCoalescer 91

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeStreamEvent

(d) tests that import it (path, lines, cases):
- packages/services/test/continuousStreamCoalescer.test.ts, 232, 9

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/session/fileChangeTracker.ts

(a) 241 lines; ledger id 2059; Rust file crates/zc-services/src/session/file_change_tracker.rs (skeleton)

(b) exports (kind name line):
- class SessionFileChangeTracker 51; public methods: deserialize, getAllChangedFiles, getChangesAfterTurn, getChangesForTurn, getCurrentTurnIndex, getFileStateForTurn, getRewindOperations, getTurnCount, newTurn, record, restoreCurrentTurnIndex, serialize, setFileStateForTurn, truncateAfterTurn

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/fileChangeTracker.test.ts, 208, 14

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/legacyTaskSessionFile.ts

(a) 22 lines; ledger id 2060; Rust file crates/zc-services/src/session/legacy_task_session_file.rs (skeleton)

(b) exports (kind name line):
- type LegacyTaskSessionFile 4
- function parseLegacyTaskSessionFile 16
- function safeParseLegacyTaskSessionFile 20

(c) leans on:
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: zcodeSessionFileSchema, zcodeTaskMetaSchema
- packages/shared/src/zcode-task-mode-schema.ts -> crates/zc-shared/src/zcode_task_mode_schema.rs [ported]: zcodeTaskModeSchema
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeSessionFile, type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/persistImportedClaudeTask.ts

(a) 58 lines; ledger id 2055; Rust file crates/zc-services/src/session/claude_native/persist_imported_claude_task.rs (skeleton)

(b) exports (kind name line):
- function buildSearchableTextFromMessages 12
- function writeImportedClaudeTaskSnapshot 44

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getLegacyTaskSessionSnapshotPath
- packages/services/src/session/legacyTaskSessionFile.ts -> crates/zc-services/src/session/legacy_task_session_file.rs [skeleton]: parseLegacyTaskSessionFile, type LegacyTaskSessionFile
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeSessionFile
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, rename, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname

(d) tests that import it (path, lines, cases):
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3

(e) what it does to the world (calls):
- file system 3: mkdir 1, rename 1, writeFile 1
- environment 1: process.pid 1
- clock 1: Date.now 1

## packages/services/src/session/mcpWorkspaceScope.ts

(a) 57 lines; ledger id 2061; Rust file crates/zc-services/src/session/mcp_workspace_scope.rs (skeleton)

(b) exports (kind name line):
- function appendWorkspaceToFilesystemMcpServers 20

(c) leans on:
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: normalize

(d) tests that import it (path, lines, cases):
- packages/services/test/mcpWorkspaceScope.test.ts, 89, 3

(e) what it does to the world (calls):
- file system 1: existsSync 1
- environment 1: process.platform 1

## packages/services/src/session/offPeakMockGateway.ts

(a) 893 lines; ledger id 2062; Rust file crates/zc-services/src/session/off_peak_mock_gateway.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface OffPeakMockGatewayOptions 20
- interface OffPeakMockGatewayDeps 41
- function isOffPeakMockEnabled 67
- interface OffPeakMockGatewayHandle 130
- function startOffPeakMockGateway 141

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- outside node:http [STANDS crates/zc-net/src/server.rs]: IncomingMessage, Server, ServerResponse, createServer

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- network 2: createServer 1, fetch 1
- environment 4: process.env 4
- clock 6: Date.now 6

## packages/services/src/session/offPeakResidentExecutions.ts

(a) 252 lines; ledger id 2063; Rust file crates/zc-services/src/session/off_peak_resident_executions.rs (skeleton)

(b) exports (kind name line):
- class OffPeakResidentExecutions 36; public methods: cancel, constructor, deliverTicket, discardTicket, dispose, handle, has, isUserOwned, register, retakeGuard, retryPendingTickets

(c) leans on:
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: type OffPeakControlParams, type OffPeakControlResult, type OffPeakLifecycleNotification, type OffPeakOutcome

(d) tests that import it (path, lines, cases):
- packages/services/test/offPeakResidentExecutions.test.ts, 93, 4
- packages/services/test/offPeakTicketHandoff.test.ts, 130, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/offPeakRuntimeModel.ts

(a) 362 lines; ledger id 2064; Rust file crates/zc-services/src/session/off_peak_runtime_model.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- class OffPeakPermanentDispatchError 19; public methods: constructor
- class OffPeakCredentialsUnavailableError 29; public methods: constructor
- class OffPeakCodingPlanUnavailableError 41; public methods: constructor
- class OffPeakModelUnavailableError 49; public methods: constructor
- interface OffPeakCredentialSnapshot 63
- function resolveOffPeakCredentials 136
- function buildOffPeakPlanIdentityHeaders 233
- function buildOffPeakRequestAuth 254
- function resolveOffPeakCodingPlanSupport 272
- function resolveOffPeakMockUpstream 301
- function createOffPeakOriginResolver 328

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- packages/services/src/model-provider/accountProviderRequestAuthService.ts -> crates/zc-services/src/model_provider/account_provider_request_auth_service.rs [skeleton]: AccountRequestCredentialUnavailableError
- packages/services/src/model-provider/accountRequestAuthService.ts -> crates/zc-services/src/model_provider/account_request_auth_service.rs [skeleton]: type IAccountRequestAuthService
- packages/services/src/session/offPeakMockGateway.ts -> crates/zc-services/src/session/off_peak_mock_gateway.rs [skeleton]: isOffPeakMockEnabled, startOffPeakMockGateway
- packages/shared/src/model-provider-types.ts -> crates/zc-shared/src/model_provider_types.rs [ported]: BUILTIN_MODEL_PROVIDER_IDS
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: resolveOffPeakProviderId, type OffPeakCodingPlanKind, type OffPeakCodingPlanSupport, type OffPeakCodingPlanUnsupportedReason
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAccountAccess
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: buildRuntimeZCodeApiUrl

(d) tests that import it (path, lines, cases):
- packages/desktop/test/offPeakDispatchPlan.test.ts, 45, 4

(e) what it does to the world (calls):
- environment 2: process.env 2

## packages/services/src/session/offPeakServerClient.ts

(a) 286 lines; ledger id 2065; Rust file crates/zc-services/src/session/off_peak_server_client.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant offPeakTicketStateSchema 20
- type OffPeakTicketState 28
- interface OffPeakTakeTicketResult 94
- interface OffPeakTicketStatusEntry 103
- interface OffPeakBatchStatusResult 110
- class OffPeakServerError 116; public methods: constructor
- interface OffPeakServerClientDeps 129
- interface OffPeakServerClient 140
- function createOffPeakServerClient 147

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- packages/services/src/providers/api/requestIdHeaders.ts -> crates/zc-services/src/providers/api/request_id_headers.rs [skeleton]: REQUEST_ID_HEADER_NAME, withRequestIdHeader
- packages/services/src/providers/sourceHeaders.ts -> crates/zc-services/src/providers/source_headers.rs [skeleton]: buildZCodeSourceHeaders
- packages/services/src/session/offPeakRuntimeModel.ts -> crates/zc-services/src/session/off_peak_runtime_model.rs [skeleton]: buildOffPeakPlanIdentityHeaders, type OffPeakCredentialSnapshot
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: type OffPeakTakeNumberAvailability
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## packages/services/src/session/offPeakTask.ts

(a) 47 lines; ledger id 2066; Rust file crates/zc-services/src/session/off_peak_task.rs (skeleton)

(b) exports (kind name line):
- interface OffPeakUpdateTaskParams 16
- interface IOffPeakTaskService 24
- constant IOffPeakTaskService 45

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: type OffPeakCodingPlanSupport, type OffPeakTakeNumberAvailability, type OffPeakTaskCreateResult, type ZCodeOffPeakTask, type ZCodeOffPeakTaskCreateParams

(d) tests that import it (path, lines, cases):
- packages/ui/test/offPeakEligibilityRefresh.test.ts, 129, 3
- packages/ui/test/offPeakTaskStore.test.ts, 286, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/offPeakWorkspaceIdentityMigration.ts

(a) 34 lines; ledger id 2069; Rust file crates/zc-services/src/session/off_peak_workspace_identity_migration.rs (skeleton)

(b) exports (kind name line):
- function cancelConflictingOffPeakBindings 7

(c) leans on:
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: OFF_PEAK_TERMINAL_STATUSES
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 2: .prepare 2

## packages/services/src/session/sessionMailbox.ts

(a) 16 lines; ledger id 2070; Rust file crates/zc-services/src/session/session_mailbox.rs (skeleton)

(b) exports (kind name line):
- interface SessionMessageSendRequested 1
- interface SessionMessageDeliveryResult 10

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/sessionModeOptions.ts

(a) 99 lines; ledger id 2071; Rust file crates/zc-services/src/session/session_mode_options.rs (skeleton)

(b) exports (kind name line):
- function resolveProviderModeIdFromConfigOptions 71

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeConfigOption, type ZCodeProvider, type ZCodeTaskMode

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/sessionRealtimePort.ts

(a) 45 lines; ledger id 2072; Rust file crates/zc-services/src/session/session_realtime_port.rs (skeleton)

(b) exports (kind name line):
- interface SessionRealtimePort 15

(c) leans on:
- packages/shared/src/task-realtime.ts -> crates/zc-shared/src/task_realtime.rs [ported]: type TaskOwnerCommandDelivery, type TaskOwnerCommandRequest, type TaskOwnerCommandResult, type TaskRealtimeDeliveredEvent, type TaskRealtimeEvent, type TaskRealtimeHostDeliveryKind, type TaskRunLeaseAcquireRequest, type TaskRunLeaseResult, type TaskRunLeaseTarget, type TaskStreamMirrorPublishOp, type TaskStreamMirrorTarget

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/sessionTitle.ts

(a) 18 lines; ledger id 2073; Rust file crates/zc-services/src/session/session_title.rs (skeleton)

(b) exports (kind name line):
- function deriveSessionTitle 3

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptAttachment

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/buildImportedClaudeTaskFile.ts

(a) 72 lines; ledger id 2046; Rust file crates/zc-services/src/session/claude_native/build_imported_claude_task_file.rs (skeleton)

(b) exports (kind name line):
- function buildImportedClaudeTaskId 12
- function buildImportedClaudeTaskFile 35

(c) leans on:
- packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts -> crates/zc-services/src/session/claude_native/claude_native_imported_session_types.rs [skeleton]: type ClaudeNativeImportedSessionSource
- packages/services/src/session/claude-native/importedClaudeTaskFileFilter.ts -> crates/zc-services/src/session/claude_native/imported_claude_task_file_filter.rs [skeleton]: DEFAULT_IMPORTED_CLAUDE_TASK_FILTER_PATHS, filterImportedClaudeTaskFilePaths
- packages/services/src/session/legacyTaskSessionFile.ts -> crates/zc-services/src/session/legacy_task_session_file.rs [skeleton]: type LegacyTaskSessionFile
- packages/services/src/session/sessionTitle.ts -> crates/zc-services/src/session/session_title.rs [skeleton]: deriveSessionTitle
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: generateTraceId
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/claudeNativeSessionHeadParser.ts

(a) 224 lines; ledger id 2048; Rust file crates/zc-services/src/session/claude_native/claude_native_session_head_parser.rs (skeleton)

(b) exports (kind name line):
- function hasClaudeNativeSidechainMarker 90
- function extractClaudeNativeSessionHeadInfo 199

(c) leans on:
- packages/services/src/session/claude-native/jsonLineRecord.ts -> crates/zc-services/src/session/claude_native/json_line_record.rs [skeleton]: isObjectRecord, readTrimmedString, type JsonLineRecord
- packages/services/src/session/sessionTitle.ts -> crates/zc-services/src/session/session_title.rs [skeleton]: deriveSessionTitle

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/claude-native/claudeNativeSessionImportParser.ts

(a) 596 lines; ledger id 2049; Rust file crates/zc-services/src/session/claude_native/claude_native_session_import_parser.rs (skeleton)

(b) exports (kind name line):
- function hasClaudeNativeSidechainMarker 92
- function stripClaudeNativeSyntheticNoResponsePlaceholderText 122
- function extractClaudeNativeSessionHeadInfo 236
- function parseClaudeNativeSessionRecords 266
- interface ClaudeNativeVisibleAssistantTurn 367
- interface ClaudeNativeUnknownCommandWarning 375
- function selectClaudeNativeVisibleAssistantTurnAfter 392
- function parseClaudeNativeVisibleAssistantTurns 424
- function readClaudeNativeVisibleAssistantTurnsFile 481
- function parseClaudeNativeUnknownCommandWarnings 512
- function selectClaudeNativeUnknownCommandWarningAfter 554
- function readClaudeNativeUnknownCommandWarningsFile 568
- function parseClaudeNativeSessionFile 575

(c) leans on:
- packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts -> crates/zc-services/src/session/claude_native/claude_native_imported_session_types.rs [skeleton]: type ClaudeNativeImportedSessionSource
- packages/services/src/session/claude-native/jsonLineRecord.ts -> crates/zc-services/src/session/claude_native/json_line_record.rs [skeleton]: isObjectRecord, readTrimmedString, type JsonLineRecord
- packages/services/src/session/claude-native/sessionHistoryJsonl.ts -> crates/zc-services/src/session/claude_native/session_history_jsonl.rs [skeleton]: readJsonLinesFile
- packages/services/src/session/sessionTitle.ts -> crates/zc-services/src/session/session_title.rs [skeleton]: deriveSessionTitle
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat

(d) tests that import it (path, lines, cases):
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3

(e) what it does to the world (calls):
- file system 1: stat 1
- clock 4: Date.now 4

## packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts

(a) 298 lines; ledger id 2050; Rust file crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs (skeleton)

(b) exports (kind name line):
- class ClaudeNativeSessionImportRepo 48; public methods: copySessionFileToWorkspace, findImportableSession, scanImportableSessions
- constant claudeNativeSessionImportRepo 298

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir, getDataBaseDir, getWorkspaceHash
- packages/services/src/session/claude-native/claudeNativeSessionHeadParser.ts -> crates/zc-services/src/session/claude_native/claude_native_session_head_parser.rs [skeleton]: extractClaudeNativeSessionHeadInfo, hasClaudeNativeSidechainMarker
- packages/services/src/session/claude-native/sessionHistoryJsonl.ts -> crates/zc-services/src/session/claude_native/session_history_jsonl.rs [skeleton]: readJsonLinesFileHead
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: type ZCodeImportableSessionCandidate
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: copyFile, mkdir, readdir, rename, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join, normalize, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 8: copyFile 1, mkdir 1, readdir 2, rename 1, stat 3
- environment 4: homedir 1, process.env 1, process.pid 1, process.platform 1
- clock 1: Date.now 1

## packages/services/src/session/claude-native/importedClaudeHistoryRepair.ts

(a) 214 lines; ledger id 2052; Rust file crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs (skeleton)

(b) exports (kind name line):
- interface ImportedClaudeHistoryRepairTarget 17
- interface ImportedClaudeHistoryRepairResult 23
- interface ImportedClaudeSessionRepairTarget 31
- interface ImportedClaudeSessionRepairCreateParams 35
- function shouldRepairImportedClaudeSnapshot 63
- function resolveImportedClaudeHistoryForRepair 157
- function repairImportedClaudeSessionSnapshot 179

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getLegacyDeletedTaskSessionSnapshotPath, getLegacyTaskSessionSnapshotPath
- packages/services/src/session/claude-native/buildImportedClaudeTaskFile.ts -> crates/zc-services/src/session/claude_native/build_imported_claude_task_file.rs [skeleton]: buildImportedClaudeTaskId
- packages/services/src/session/claude-native/claudeNativeSessionImportParser.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_parser.rs [skeleton]: parseClaudeNativeSessionFile
- packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs [skeleton]: claudeNativeSessionImportRepo
- packages/services/src/session/legacyTaskSessionFile.ts -> crates/zc-services/src/session/legacy_task_session_file.rs [skeleton]: safeParseLegacyTaskSessionFile
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionImportHistory, type ZCodeSessionImportMessage, type ZCodeSessionStateSnapshot
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, readFileSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: existsSync 1, readFileSync 1

## packages/services/src/session/taskChangeSummary.ts

(a) 138 lines; ledger id 2075; Rust file crates/zc-services/src/session/task_change_summary.rs (skeleton)

(b) exports (kind name line):
- function buildPerTurnChangeSummaries 21
- function buildTaskChangeSummary 82

(c) leans on:
- packages/shared/src/lineChangeStat.ts -> crates/zc-shared/src/line_change_stat.rs [ported]: computeLineChangeStat
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePersistedFileChange, type ZCodeTaskChangeSummary, type ZCodeTaskChangedFileSummary, type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- packages/services/test/taskChangeSummary.test.ts, 211, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/tasksDatabase/controller-remote-schema-v4.ts

(a) 17 lines; ledger id 2077; Rust file crates/zc-services/src/session/tasks_database/controller_remote_schema_v4.rs (skeleton)

(b) exports (kind name line):
- constant CONTROLLER_REMOTE_SCHEMA_SQL 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/tasksDatabase/official-glm-selection-v3.ts

(a) 35 lines; ledger id 2079; Rust file crates/zc-services/src/session/tasks_database/official_glm_selection_v3.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant OFFICIAL_GLM_SELECTION_MIGRATION_SQL 3

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/tasksDatabase/provider-selection-v2.ts

(a) 99 lines; ledger id 2081; Rust file crates/zc-services/src/session/tasks_database/provider_selection_v2.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function importLegacyAutomationSelections 74

(c) leans on:
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 3: .prepare 3

## packages/services/src/session/tasksDatabase/schema-v1.ts

(a) 187 lines; ledger id 2082; Rust file crates/zc-services/src/session/tasks_database/schema_v1.rs (skeleton)

(b) exports (kind name line):
- constant TASK_INDEX_SCHEMA 2
- constant AUTOMATION_SCHEMA 80
- constant OFF_PEAK_SCHEMA 147

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/database-rollback-readability.test.ts, 242, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/tasksDatabase/source-server-schema-v5.ts

(a) 213 lines; ledger id 2083; Rust file crates/zc-services/src/session/tasks_database/source_server_schema_v5.rs (skeleton)

(b) exports (kind name line):
- constant SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT 90
- function adoptSourceServerWorkspaceSchema 100

(c) leans on:
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 5: .prepare 5
- clock 2: Date.now 2

## packages/services/src/session/tasksDatabase/migrations.ts

(a) 309 lines; ledger id 2078; Rust file crates/zc-services/src/session/tasks_database/migrations.rs (skeleton)

(b) exports (kind name line):
- type TasksDatabaseMigrationScope 123
- function runTasksDatabaseMigrations 172
- function areTasksDatabaseMigrationsApplied 257
- function inspectTasksMigrationKind 271

(c) leans on:
- packages/services/src/session/tasksDatabase/controller-remote-schema-v4.ts -> crates/zc-services/src/session/tasks_database/controller_remote_schema_v4.rs [skeleton]: CONTROLLER_REMOTE_SCHEMA_SQL
- packages/services/src/session/tasksDatabase/official-glm-selection-v3.ts -> crates/zc-services/src/session/tasks_database/official_glm_selection_v3.rs [skeleton]: OFFICIAL_GLM_SELECTION_MIGRATION_SQL
- packages/services/src/session/tasksDatabase/provider-selection-v2.ts -> crates/zc-services/src/session/tasks_database/provider_selection_v2.rs [skeleton]: importLegacyAutomationSelections
- packages/services/src/session/tasksDatabase/schema-v1.ts -> crates/zc-services/src/session/tasks_database/schema_v1.rs [skeleton]: AUTOMATION_SCHEMA, OFF_PEAK_SCHEMA, TASK_INDEX_SCHEMA
- packages/services/src/session/tasksDatabase/source-server-schema-v5.ts -> crates/zc-services/src/session/tasks_database/source_server_schema_v5.rs [skeleton]: SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT, adoptSourceServerWorkspaceSchema
- packages/services/src/task-groups/migration-v6.ts -> crates/zc-services/src/task_groups/migration_v6.rs [skeleton]: TASK_GROUP_ADMISSIONS_SQL
- packages/shared/src/database-startup.ts -> crates/zc-shared/src/database_startup.rs [ported]: databaseMigrationIdSchema, type DatabaseMigrationFacts
- packages/shared/src/sqlite-migrations/contract.ts -> crates/zc-shared/src/sqlite_migrations/contract.rs [ported]: type SqliteMigration
- packages/shared/src/sqlite-migrations/index.ts -> crates/zc-shared/src/sqlite_migrations/index.rs [ported]: sqliteMigrations
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/task-groups/contract.test.ts, 200, 11
- packages/services/test/controllerRemoteIdentityMigration.test.ts, 151, 2
- packages/services/test/remoteSchemaMigrations.test.ts, 351, 9
- packages/services/test/tasksDatabaseMigration.test.ts, 276, 7
- packages/services/test/tasksDatabaseRollback.test.ts, 111, 1
- packages/services/test/tasksStartupPreparation.test.ts, 219, 8
- packages/services/test/workspaceIdentityOffPeakMigration.test.ts, 189, 3

(e) what it does to the world (calls):
- database 10: .prepare 10

## packages/services/src/session/controllerRemoteIdentityMigration.ts

(a) 318 lines; ledger id 2058; Rust file crates/zc-services/src/session/controller_remote_identity_migration.rs (skeleton)

(b) exports (kind name line):
- interface ControllerRemoteIdentityMigrationOptions 24
- interface ControllerRemoteIdentityMigrationReport 32
- function migrateControllerRemoteWorkspaceIdentity 230

(c) leans on:
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/session/offPeakWorkspaceIdentityMigration.ts -> crates/zc-services/src/session/off_peak_workspace_identity_migration.rs [skeleton]: cancelConflictingOffPeakBindings
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: runTasksDatabaseMigrations
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/test/controllerRemoteIdentityMigration.test.ts, 151, 2
- packages/services/test/remoteSchemaMigrations.test.ts, 351, 9
- packages/services/test/workspaceIdentityOffPeakMigration.test.ts, 189, 3

(e) what it does to the world (calls):
- file system 1: mkdir 1
- database 25: .prepare 25
- clock 1: Date.now 1

## packages/services/src/session/sourceServerWorkspaceAliasRepo.ts

(a) 2354 lines; ledger id 2074; Rust file crates/zc-services/src/session/source_server_workspace_alias_repo.rs (skeleton)

(b) exports (kind name line):
- interface SourceServerWorkspaceAliasRepoOptions 25
- constant WORKSPACE_MIGRATION_PHASES 34
- type WorkspaceMigrationPhase 44
- interface ResolveCanonicalWorkspaceKeyInput 59
- interface ResolveCanonicalWorkspaceKeyResult 64
- class SourceServerWorkspaceIdentityConflictError 70; public methods: constructor
- class SourceServerWorkspaceConfigConflictError 83; public methods: constructor
- class SourceServerWorkspaceMigrationPlanDivergedError 97; public methods: constructor
- class SourceServerWorkspaceSessionGenerationChangedError 110; public methods: constructor
- class SourceServerWorkspaceAliasRepo 290; public methods: abandonFailedWorkspace, constructor, getAbandonedPathCount, getFailedPathCount, listMigrationReports, resolveCanonicalWorkspaceKey, retryFailedWorkspace

(c) leans on:
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getDataBaseDir, getTasksIndexDatabasePath, getWorkspaceHash
- packages/services/src/session/offPeakWorkspaceIdentityMigration.ts -> crates/zc-services/src/session/off_peak_workspace_identity_migration.rs [skeleton]: cancelConflictingOffPeakBindings
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: runTasksDatabaseMigrations
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: isRemoteWorkspaceIdentity, parseRemoteWorkspaceIdentity
- packages/shared/src/source-server/contracts.ts -> crates/zc-shared/src/source_server/contracts.rs [ported]: type SourceServerMigrationReport, type SourceServerMigrationReportRow
- packages/shared/src/source-server/errorCodes.ts -> crates/zc-shared/src/source_server/error_codes.rs [ported]: WORKSPACE_CONFIG_FILE_CONFLICT_ERROR_CODE, WORKSPACE_MIGRATION_PLAN_DIVERGED_ERROR_CODE, WORKSPACE_SESSION_GENERATION_CHANGED_ERROR_CODE, WORKSPACE_TASK_IDENTITY_CONFLICT_ERROR_CODE
- packages/shared/src/sqlite-migrations/legacy.ts -> crates/zc-shared/src/sqlite_migrations/legacy.rs [ported]: runSessionDatabaseIdentityMigration
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, readdir, rename, rm, stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/test/remoteSchemaMigrations.test.ts, 351, 9
- packages/services/test/sourceServerWorkspaceAliasRepo.concurrent.test.ts, 261, 5
- packages/services/test/sourceServerWorkspaceAliasRepo.projections.test.ts, 356, 9
- packages/services/test/sourceServerWorkspaceAliasRepo.test.ts, 2184, 33
- packages/services/test/workspaceIdentityOffPeakMigration.test.ts, 189, 3

(e) what it does to the world (calls):
- file system 22: mkdir 4, readFile 3, readdir 3, rename 3, rm 4, stat 5
- database 73: .prepare 73
- clock 1: Date.now 1

## packages/services/src/session/tasksDatabase/prepared.ts

(a) 18 lines; ledger id 2080; Rust file crates/zc-services/src/session/tasks_database/prepared.rs (skeleton)

(b) exports (kind name line):
- function markTasksStorageMigrated 6
- function markTasksStoragePrepared 9
- function isTasksStorageMigrated 13
- function isTasksStoragePrepared 16

(c) leans on:
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: areTasksDatabaseMigrationsApplied
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/test/tasksStartupPreparation.test.ts, 219, 8

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/automationRepo.ts

(a) 1499 lines; ledger id 2044; Rust file crates/zc-services/src/session/automation_repo.rs (skeleton)

(b) exports (kind name line):
- constant DISPATCH_RETRY_BASE_MS 40
- constant DISPATCH_RETRY_CAP_MS 41
- constant DISPATCH_MAX_ATTEMPTS 42
- constant CLAIM_STALE_MS 44
- class AutomationCreateLimitError 47; public methods: constructor
- interface ClaimedManualAutomationRun 114
- function computeRetryAt 227
- class AutomationRepo 242; public methods: claimDue, claimManualRuns, close, constructor, create, delete, deleteRun, ensureReady, ensureRunClaimed, fixRunModelSelection, get, getBotDeliveryTarget, getModelSelectionForDispatch, getRun, getScheduledRunCount, hasTaskBinding, list, listRuns, markDispatchFailed, markDispatched, markManualRunDispatched, markRunDispatch, markRunOutcome, pruneRuns, recordSkippedRun, releaseClaim, releaseManualClaim, restart, runNow, setEnabled, skipAndReschedule, touchManualClaim, update, upsertRunClaimed

(c) leans on:
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getTasksIndexDatabasePath
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: runTasksDatabaseMigrations
- packages/services/src/session/tasksDatabase/prepared.ts -> crates/zc-services/src/session/tasks_database/prepared.rs [skeleton]: isTasksStorageMigrated, isTasksStoragePrepared
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: AUTOMATION_CREATE_LIMIT, AUTOMATION_CREATE_LIMIT_ERROR_CODE, type ZCodeAutomation, type ZCodeAutomationCreateParams, type ZCodeAutomationDispatchStatus, type ZCodeAutomationLifecycleStatus, type ZCodeAutomationRun, type ZCodeAutomationRunDispatchStatus, type ZCodeAutomationRunOutcome, type ZCodeAutomationTrigger, type ZCodeAutomationUpdateParams
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget, zcodeAutomationBotDeliveryTargetSchema
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema, type ModelSelection
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-task-mode-schema.ts -> crates/zc-shared/src/zcode_task_mode_schema.rs [ported]: zcodeTaskModeSchema
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir
- outside node:module [NONE FOUND]: createRequire
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/bot-automation-result-delivery.test.ts, 166, 1
- packages/services/test/automationRepo.test.ts, 1907, 69
- packages/services/test/tasksDatabaseRollback.test.ts, 111, 1

(e) what it does to the world (calls):
- file system 1: mkdir 1
- database 45: .prepare 45
- clock 15: Date.now 15

## packages/services/src/session/automationService.ts

(a) 416 lines; ledger id 2045; Rust file crates/zc-services/src/session/automation_service.rs (skeleton)

(b) exports (kind name line):
- interface AutomationWorkspaceScope 28
- class InvalidCronExprError 43; public methods: constructor
- class InvalidAutomationMaxRunsUpdateError 51; public methods: constructor
- class InvalidAutomationRelativeDelayError 59; public methods: constructor
- class AutomationService 71; public methods: constructor, create, delete, deleteRun, get, hasTaskBinding, list, listRuns, restart, runNow, setEnabled, update
- class InvalidAutomationScheduleRuleError 2; passed on from packages/services/src/session/automationCronValidation.ts
- class InvalidAutomationIntervalCarrierError 16; passed on from packages/services/src/session/automationIntervalCarrier.ts

(c) leans on:
- packages/services/src/session/automationCron.ts -> crates/zc-services/src/session/automation_cron.rs [skeleton]: buildIntervalScheduleRule, buildRelativeDelaySchedule, computeAutomationNextRunAt, computeInitialAutomationNextRunAt, inferMinuteIntervalScheduleRule, scheduleRuleDefinition
- packages/services/src/session/automationCronValidation.ts -> crates/zc-services/src/session/automation_cron_validation.rs [skeleton]: InvalidAutomationScheduleRuleError, assertValidAutomationScheduleRule, isValidCronExpr
- packages/services/src/session/automationIntervalCarrier.ts -> crates/zc-services/src/session/automation_interval_carrier.rs [skeleton]: InvalidAutomationIntervalCarrierError, assertValidAutomationIntervalCarrier, forceIntervalCarrierRecurring
- packages/services/src/session/automationRepo.ts -> crates/zc-services/src/session/automation_repo.rs [skeleton]: AutomationRepo
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ProjectExecutionSnapshot, type ZCodeAutomation, type ZCodeAutomationCreateParams, type ZCodeAutomationRun, type ZCodeAutomationUpdateParams
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey

(d) tests that import it (path, lines, cases):
- packages/services/test/automationRepo.test.ts, 1907, 69

(e) what it does to the world (calls):
- clock 3: Date.now 3

## packages/services/src/session/offPeakTaskRepo.ts

(a) 843 lines; ledger id 2067; Rust file crates/zc-services/src/session/off_peak_task_repo.rs (skeleton)

(b) exports (kind name line):
- constant OFF_PEAK_CLAIM_STALE_MS 34
- function isOffPeakBoundSessionConflict 161
- class OffPeakTaskRepo 170; public methods: claimDue, close, constructor, countActive, countNonTerminal, create, delete, ensureReady, get, hasActiveBoundTask, invalidateModelSelection, list, listNonTerminal, listUnsettledTerminal, markHistoryDeleted, markRunning, markSettled, markTerminal, recoverInterrupted, releaseClaim, requeueForContinuation, setPaused, updateEditableFields, updateSchedulingSnapshot

(c) leans on:
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getTasksIndexDatabasePath
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: runTasksDatabaseMigrations
- packages/services/src/session/tasksDatabase/prepared.ts -> crates/zc-services/src/session/tasks_database/prepared.rs [skeleton]: isTasksStorageMigrated, isTasksStoragePrepared
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: OFF_PEAK_TERMINAL_STATUSES, type ZCodeOffPeakTask, type ZCodeOffPeakTaskCreateParams, type ZCodeOffPeakTaskStatus
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMode
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir
- outside node:module [NONE FOUND]: createRequire
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/test/offPeakTaskRepo.test.ts, 669, 22
- packages/services/test/taskIndexRepoOffPeakMarker.test.ts, 204, 6
- packages/services/test/tasksDatabaseRollback.test.ts, 111, 1

(e) what it does to the world (calls):
- file system 1: mkdir 1
- database 26: .prepare 26
- clock 9: Date.now 9

## packages/services/src/session/offPeakTaskService.ts

(a) 790 lines; ledger id 2068; Rust file crates/zc-services/src/session/off_peak_task_service.rs (skeleton)

(b) exports (kind name line):
- constant OFF_PEAK_SYNC_MIN_INTERVAL_MS 32
- constant OFF_PEAK_SYNC_MAX_INTERVAL_MS 33
- interface OffPeakTaskServiceDeps 36
- function classifyOffPeakCreateFailure 96
- class OffPeakTaskService 129; public methods: cancelTask, constructor, continueTask, createTask, deleteHistory, deleteTask, disposeAll, get, getCodingPlanSupport, getTakeNumberAvailability, handleTicketExpiredDuringRun, list, pauseTask, runSyncCycle, startSync, stopSync, updateTask, validateDispatchModelSelection

(c) leans on:
- packages/provider/src/registry.ts -> crates/zc-provider/src/registry.rs [ported]: type ModelSelectionValidation
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- packages/services/src/session/offPeakResidentExecutions.ts -> crates/zc-services/src/session/off_peak_resident_executions.rs [skeleton]: OffPeakResidentExecutions
- packages/services/src/session/offPeakServerClient.ts -> crates/zc-services/src/session/off_peak_server_client.rs [skeleton]: OffPeakServerError, type OffPeakServerClient
- packages/services/src/session/offPeakTask.ts -> crates/zc-services/src/session/off_peak_task.rs [skeleton]: type IOffPeakTaskService, type OffPeakUpdateTaskParams
- packages/services/src/session/offPeakTaskRepo.ts -> crates/zc-services/src/session/off_peak_task_repo.rs [skeleton]: isOffPeakBoundSessionConflict, type OffPeakTaskRepo
- packages/shared/src/automation-types.ts -> crates/zc-shared/src/automation_types.rs [ported]: type ProjectExecutionSnapshot
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: isOffPeakTerminalStatus, type OffPeakCodingPlanSupport, type OffPeakTaskCreateErrorCategory, type OffPeakTaskCreateFailureStage, type OffPeakTaskCreateResult, type ZCodeOffPeakTask, type ZCodeOffPeakTaskCreateParams
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside zod [STANDS crates/zc-schema/src/schema.rs]: ZodError

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## packages/services/src/session/toolPlanAdapter.ts

(a) 5 lines; ledger id 2084; Rust file crates/zc-services/src/session/tool_plan_adapter.rs (skeleton)

(b) exports (kind name line):
- function extractPlanStepsFromToolInput 1; passed on from packages/shared/src/tool-plan-adapter.ts
- function extractPlanStepsFromToolOutput 1; passed on from packages/shared/src/tool-plan-adapter.ts
- function isTodoPlanToolName 1; passed on from packages/shared/src/tool-plan-adapter.ts

(c) leans on:
- packages/shared/src/tool-plan-adapter.ts -> crates/zc-shared/src/tool_plan_adapter.rs [ported]: extractPlanStepsFromToolInput, extractPlanStepsFromToolOutput, isTodoPlanToolName

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/zcodeTaskListTypes.ts

(a) 123 lines; ledger id 2085; Rust file crates/zc-services/src/session/zcode_task_list_types.rs (skeleton)

(b) exports (kind name line):
- type ZCodeTaskListKind 3
- type ZCodeTaskListSortBy 4
- interface ZCodeTaskListWorkspaceScope 6
- interface ZCodeTaskListQuery 12
- type ZCodeTaskListItem 20
- interface ZCodeTaskListResult 25
- type ZCodeTaskGroupColor 31
- interface ZCodeTaskGroup 40
- interface ZCodeGroupedTaskRef 48
- type ZCodeGroupedTaskViewTopLevelNodeRef 54
- type ZCodeGroupedTaskViewNode 58
- interface ZCodeGroupedTaskView 71
- interface ZCodeGroupedTaskViewQuery 75
- interface ZCodeGroupedTaskViewStructureMember 86
- type ZCodeGroupedTaskViewStructureTopOrder 99
- interface ZCodeGroupedTaskViewStructure 103
- interface ZCodeGroupedTaskViewOrderInput 111
- interface ZCodeWorkspaceEventSubscriptionParams 120

(c) leans on:
- packages/shared/src/workspacePurpose.ts -> crates/zc-shared/src/workspace_purpose.rs [ported]: type WorkspacePurpose
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- packages/ui/test/buildGroupedTaskViewFromSessions.test.ts, 254, 8
- packages/ui/test/groupDragOverlay.test.ts, 48, 2
- packages/ui/test/groupedTaskViewStreamingStability.test.ts, 526, 3
- packages/ui/test/useGlobalTaskListSessionsIndex.test.ts, 448, 6
- packages/ui/test/useGroupedTaskView.test.ts, 1114, 40

(e) what it does to the world (calls):
- none counted

## packages/services/src/session/taskIndexRepo.ts

(a) 1401 lines; ledger id 2076; Rust file crates/zc-services/src/session/task_index_repo.rs (skeleton)

(b) exports (kind name line):
- class TaskIndexRepo 319; public methods: applyCliDeletion, applyCliFacts, clearTaskUnreadIfMatches, close, constructor, deleteArchivedTask, ensureReady, getOrganizationDatabase, getProjectRepository, getTaskMeta, listDeletedTaskIds, listReconciliationRows, listTaskMetas, markCliOrphan, queryTaskList, removeSubagentIndexRow, updateTaskPresentation, updateTaskState

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getTasksIndexDatabasePath, getZCodeDataRootDir
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectMigrationContext
- packages/services/src/project-storage/index.ts -> crates/zc-services/src/project_storage/index.rs [skeleton]: projectStorage
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: runTasksDatabaseMigrations
- packages/services/src/session/tasksDatabase/prepared.ts -> crates/zc-services/src/session/tasks_database/prepared.rs [skeleton]: isTasksStorageMigrated, isTasksStoragePrepared
- packages/services/src/session/zcodeTaskListTypes.ts -> crates/zc-services/src/session/zcode_task_list_types.rs [skeleton]: type ZCodeTaskListItem, type ZCodeTaskListQuery, type ZCodeTaskListResult
- packages/services/src/task-groups/repository.ts -> crates/zc-services/src/task_groups/repository.rs [skeleton]: TaskGroupRepository
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: isRemoteWorkspaceIdentity
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: zcodeTaskMetaSchema
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: normalizeAgentProviderToZCodeAgent
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider, type ZCodeTaskMeta
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3
- packages/services/test/projectWorkspaceNavigation.test.ts, 126, 1
- packages/services/test/sourceServerWorkspaceAliasRepo.concurrent.test.ts, 261, 5
- packages/services/test/sourceServerWorkspaceAliasRepo.projections.test.ts, 356, 9
- packages/services/test/sourceServerWorkspaceAliasRepo.test.ts, 2184, 33
- packages/services/test/taskIndexRepoOffPeakMarker.test.ts, 204, 6
- packages/services/test/taskIndexRepoUnreadCompareAndClear.test.ts, 293, 7
- packages/services/test/taskIndexRepoWorkspaceIdentity.test.ts, 287, 6
- packages/services/test/tasksStartupPreparation.test.ts, 219, 8
- packages/services/test/zcodeAgentService.v4.test.ts, 2328, 41
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97
- packages/services/test/zcodeTaskIndexSyncer.test.ts, 3367, 59

(e) what it does to the world (calls):
- file system 1: mkdir 1
- database 24: .prepare 24

## packages/services/src/session/claude-native/claudeNativeSessionImportService.ts

(a) 169 lines; ledger id 2051; Rust file crates/zc-services/src/session/claude_native/claude_native_session_import_service.rs (skeleton)

(b) exports (kind name line):
- function importClaudeNativeSessions 42

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/session/claude-native/buildImportedClaudeTaskFile.ts -> crates/zc-services/src/session/claude_native/build_imported_claude_task_file.rs [skeleton]: buildImportedClaudeTaskFile
- packages/services/src/session/claude-native/claudeNativeImportedSessionTypes.ts -> crates/zc-services/src/session/claude_native/claude_native_imported_session_types.rs [skeleton]: type ClaudeNativeImportedSessionSource
- packages/services/src/session/claude-native/claudeNativeSessionImportParser.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_parser.rs [skeleton]: parseClaudeNativeSessionFile
- packages/services/src/session/claude-native/claudeNativeSessionImportRepo.ts -> crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs [skeleton]: claudeNativeSessionImportRepo
- packages/services/src/session/claude-native/persistImportedClaudeTask.ts -> crates/zc-services/src/session/claude_native/persist_imported_claude_task.rs [skeleton]: buildSearchableTextFromMessages, writeImportedClaudeTaskSnapshot
- packages/services/src/session/taskIndexRepo.ts -> crates/zc-services/src/session/task_index_repo.rs [skeleton]: type TaskIndexRepo
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: type ZCodeImportSessionsResult
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, rm
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: constants
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: normalize, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97

(e) what it does to the world (calls):
- file system 2: access 1, rm 1
- environment 1: process.platform 1

## packages/services/src/session/zcodeTaskService.ts

(a) 808 lines; ledger id 2086; Rust file crates/zc-services/src/session/zcode_task_service.rs (skeleton)

(b) exports (kind name line):
- interface ZCodeTaskSnapshotWithEtagResult 53
- interface ZCodeArchivedTaskDeletionResult 60
- type ZCodeModelTrajectoryContentPart 67
- interface ZCodeModelTrajectoryMessage 76
- interface ZCodeModelTrajectoryUsage 82
- type ZCodeModelTrajectoryCallSourceKind 90
- interface ZCodeModelTrajectoryCallSource 97
- interface ZCodeModelTrajectoryRecord 107
- interface ZCodeModelTrajectory 143
- interface ZCodeTaskTerminalOutcome 164
- interface ZCodeTaskReadyOutcome 174
- interface IZCodeTaskService 185
- constant IZCodeTaskService 806
- type ZCodeTaskListKind 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts
- interface ZCodeTaskListQuery 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts
- interface ZCodeTaskListResult 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts
- type ZCodeTaskListSortBy 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts
- interface ZCodeTaskListWorkspaceScope 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts
- interface ZCodeWorkspaceEventSubscriptionParams 154; passed on from packages/services/src/session/zcodeTaskListTypes.ts

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/session/sessionMailbox.ts -> crates/zc-services/src/session/session_mailbox.rs [skeleton]: type SessionMessageDeliveryResult, type SessionMessageSendRequested
- packages/services/src/session/zcodeTaskListTypes.ts -> crates/zc-services/src/session/zcode_task_list_types.rs [skeleton]: (whole module), type ZCodeTaskListKind, type ZCodeTaskListQuery, type ZCodeTaskListResult, type ZCodeTaskListSortBy, type ZCodeTaskListWorkspaceScope, type ZCodeWorkspaceEventSubscriptionParams
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type ZCodeAgentMcpServer
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: type ZCodePermissionResponse
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandPayloadMap
- packages/shared/src/zcode-protocol-v4/index.ts -> crates/zc-shared/src/zcode_protocol_v4/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionCompactResult, type ZCodeSessionGoalAction, type ZCodeSessionGoalResult, type ZCodeTaskTokenUsageResult
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId, type ZCodeAssistantMessageFeedback, type ZCodeBackgroundTurnAttribution, type ZCodeConfigOption, type ZCodePromptAttachment, type ZCodeProvider, type ZCodeSessionFile, type ZCodeStreamEvent, type ZCodeTaskClientMode, type ZCodeTaskMeta, type ZCodeTaskMode, type ZCodeTaskSnapshot
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: type ZCodeCancelTaskCommandResult, type ZCodeCodexConnectivityCheckResult, type ZCodeEnqueueTaskCommandResult, type ZCodeError, type ZCodeImportSessionsResult, type ZCodeImportableSessionCandidate, type ZCodeSwitchAgentResult, type ZCodeSyncTaskSessionBindingResult, type ZCodeTaskCreateResult, type ZCodeTaskSnapshotBody, type ZCodeTaskSnapshotRefContent, type ZCodeTaskSnapshotToolCallsSlice, type ZCodeWorkspaceEvent

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/manual-review/pending/bot-r3-workspace-identity.test.ts, 285, 1
- packages/desktop/test/e2e/bots/manual-review/pending/feishu-topic-runtime.test.ts, 172, 1
- packages/desktop/test/windowHostArchivedTaskDeletion.test.ts, 175, 3
- packages/desktop/test/windowHostControllerAttachmentIdentity.test.ts, 124, 2
- packages/desktop/test/windowHostControllerService.test.ts, 849, 13
- packages/desktop/test/windowHostControllerTaskMeta.test.ts, 195, 5
- packages/desktop/test/windowHostControllerUnreadSignal.test.ts, 341, 11
- packages/services/src/bot-project-runtime/contract.test.ts, 158, 5
- packages/ui/test/archivedTaskDeletion.test.ts, 105, 5

(e) what it does to the world (calls):
- none counted
