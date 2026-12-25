# Port sheet: bots (file layers 0 to 5)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 39, lines: 15315 (service-order.tsv gives the node 20208 lines); files of the node in no ledger row: 7.
- MISSING TODAY: 16 skeleton files (crates/zc-services/src/bot_project_runtime/contract.rs, crates/zc-services/src/broadcast/broadcast.rs, crates/zc-services/src/descriptors.rs, crates/zc-services/src/memory_diagnostics.rs, crates/zc-services/src/model_provider/provider_facade_services.rs, crates/zc-services/src/project/contract.rs, crates/zc-services/src/project_catalog/contract.rs, crates/zc-services/src/project_catalog/index.rs, crates/zc-services/src/project_catalog/selection_id.rs, crates/zc-services/src/remote_projects/contract.rs, crates/zc-services/src/session/session_mode_options.rs, crates/zc-services/src/session/session_title.rs, crates/zc-services/src/session/task_change_summary.rs, crates/zc-services/src/session/zcode_task_service.rs, crates/zc-services/src/setting/setting.rs, crates/zc-services/src/zcode_agent/zcode_agent.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 4609.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/bots/config.ts (file layer 0)
2. packages/services/src/bots/botsDeliveryLog.ts (file layer 0)
3. packages/services/src/bots/messages.ts (file layer 0)
4. packages/services/src/bots/topicResource.ts (file layer 0)
5. packages/services/src/bots/commandOrder.ts (file layer 0)
6. packages/services/src/bots/providers/providerRequest.ts (file layer 0)
7. packages/services/src/bots/workspaceHelpers.ts (file layer 0)
8. packages/services/src/bots/channelMentionResolver.ts (file layer 0)
9. packages/services/src/bots/commandParser.ts (file layer 0)
10. packages/services/src/bots/groupAdminAttention.ts (file layer 0)
11. packages/services/src/bots/groupDeliveryThrottle.ts (file layer 0)
12. packages/services/src/bots/groupQueueCard.ts (file layer 0)
13. packages/services/src/bots/groupReply.ts (file layer 0)
14. packages/services/src/bots/groupSessions.ts (file layer 0)
15. packages/services/src/bots/modelSelectionHelpers.ts (file layer 0)
16. packages/services/src/bots/providers/groupInputReaction.ts (file layer 0)
17. packages/services/src/bots/taskStreamHub.ts (file layer 0)
18. packages/services/src/bots/topicContinuation.ts (file layer 0)
19. packages/services/src/bots/topicHistory.ts (file layer 0)
20. packages/services/src/bots/topicHistoryAttachment.ts (file layer 0)
21. packages/services/src/bots/topicPreparationState.ts (file layer 0)
22. packages/services/src/bots/providers/groupMemberDirectory.ts (file layer 0)
23. packages/services/src/bots/providers/types.ts (file layer 1)
24. packages/services/src/bots/astrbotBridgePort.ts (file layer 1)
25. packages/services/src/bots/astrbotSelectionPayload.ts (file layer 1)
26. packages/services/src/bots/botConfigHelpers.ts (file layer 1)
27. packages/services/src/bots/channelReply.ts (file layer 1)
28. packages/services/src/bots/channelRuntime.ts (file layer 1)
29. packages/services/src/bots/groupResultDelivery.ts (file layer 1)
30. packages/services/src/bots/replyFormatter.ts (file layer 1)
31. packages/services/src/bots/statusFormatting.ts (file layer 1)
32. packages/services/src/bots/storageMigration.ts (file layer 1)
33. packages/services/src/bots/repo.ts (file layer 2)
34. packages/services/src/bots/providers/astrbotProvider.ts (file layer 2)
35. packages/services/src/bots/providers/telegramProvider.ts (file layer 2)
36. packages/services/src/bots/providers/webhookProvider.ts (file layer 2)
37. packages/services/src/bots/telegramChannelRuntime.ts (file layer 2)
38. packages/services/src/bots/bots.ts (file layer 4)
39. packages/services/src/bots/botsService.ts (file layer 5)

## packages/services/src/bots/botsDeliveryLog.ts

(a) 118 lines; ledger id 2178; Rust file crates/zc-services/src/bots/bots_delivery_log.rs (skeleton)

(b) exports (kind name line):
- constant BOTS_DELIVERY_WINDOW 14
- interface BotsDeliveryRecord 16
- interface BotsDeliveryReplay 22
- class BotsDeliveryLog 27; public methods: ack, ackById, append, constructor, drop, replay, resolveResume

(c) leans on:
- packages/shared/src/bots/bridge.ts -> crates/zc-shared/src/bots/bridge.rs [ported]: BOTS_BRIDGE_PROTOCOL_VERSION, type BotsBridgeDeliveryFrame, type BotsBridgeDeliveryPayload, type BotsBridgeResumeCursor

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/astrbotBridgePort.ts

(a) 50 lines; ledger id 2174; Rust file crates/zc-services/src/bots/astrbot_bridge_port.rs (skeleton)

(b) exports (kind name line):
- interface AstrBotBridgeTransport 18
- interface IAstrBotBridgeService 22
- constant IAstrBotBridgeService 48

(c) leans on:
- packages/services/src/bots/botsDeliveryLog.ts -> crates/zc-services/src/bots/bots_delivery_log.rs [skeleton]: type BotsDeliveryReplay
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/bots/bridge.ts -> crates/zc-shared/src/bots/bridge.rs [ported]: type BotsBridgeCommandFrame, type BotsBridgeDeliveryFrame, type BotsBridgeResumeCursor, type BotsBridgeServerFrame
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/channelMentionResolver.ts

(a) 100 lines; ledger id 2180; Rust file crates/zc-services/src/bots/channel_mention_resolver.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function resolveChannelMentionNames 16

(c) leans on:
- packages/shared/src/channel-mention.ts -> crates/zc-shared/src/channel_mention.rs [ported]: channelMentionSchema, resolveChannelReplyParts, type ChannelContentPart, type ChannelReplyHostRequest, type ChannelReplyResult
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/channelMentionResolver.test.ts, 67, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/channelReply.ts

(a) 225 lines; ledger id 2181; Rust file crates/zc-services/src/bots/channel_reply.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function replyToBotChannel 120

(c) leans on:
- packages/services/src/bots/channelMentionResolver.ts -> crates/zc-services/src/bots/channel_mention_resolver.rs [skeleton]: resolveChannelMentionNames
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotGroupDelivery, type BotsConfigFile, type BotsStateFile
- packages/shared/src/channel-mention.ts -> crates/zc-shared/src/channel_mention.rs [ported]: channelContentText, channelReplyHostRequestSchema, resolveChannelReplyParts, type ChannelReplyHostRequest, type ChannelReplyResult
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/channelReply.test.ts, 431, 17

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/bots/channelRuntime.ts

(a) 285 lines; ledger id 2182; Rust file crates/zc-services/src/bots/channel_runtime.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant BOT_RUNTIME_LOCK_RETRY_MS 7
- constant BOT_RUNTIME_LOCK_LEASE_MS 8
- interface BotRuntimeLogger 12
- interface BotRuntimeStatusSink 18
- function createBotConnectionFingerprint 23
- function assertBotCallbackSucceeded 27
- function createLatestRuntimeRefreshQueue 39
- function isBotRuntimeLockConflictError 74
- function acquireTelegramPollingLock 235
- function acquireWeixinPollingLock 242
- function acquireFeishuWebSocketLock 249
- function waitFor 255
- function waitForAbort 278

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotProviderCallbackResult, type BotRuntimeInfo
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomBytes
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, rename, rm, stat, utimes, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/bot-runtime-authority.test.ts, 88, 2
- packages/services/test/botsChannelRuntime.test.ts, 880, 21

(e) what it does to the world (calls):
- file system 10: mkdir 2, readFile 1, rename 1, rm 1, stat 2, utimes 1, writeFile 2
- child processes 1: process.kill 1
- timers 3: setInterval 1, setTimeout 2
- environment 1: process.pid 1
- clock 3: Date.now 2, new Date() 1

## packages/services/src/bots/commandOrder.ts

(a) 12 lines; ledger id 2183; Rust file crates/zc-services/src/bots/command_order.rs (skeleton)

(b) exports (kind name line):
- constant BOT_MENU_COMMAND_ORDER 12

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotCommandPolicy

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/commandParser.ts

(a) 117 lines; ledger id 2184; Rust file crates/zc-services/src/bots/command_parser.rs (skeleton)

(b) exports (kind name line):
- function parseBotCommand 19

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotCommand

(d) tests that import it (path, lines, cases):
- packages/services/test/botsCommandParser.test.ts, 82, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/config.ts

(a) 94 lines; ledger id 2185; Rust file crates/zc-services/src/bots/config.rs (skeleton)

(b) exports (kind name line):
- constant BOTS_CONFIG_FILE 15
- constant BOTS_LEGACY_CONFIG_FILE 16
- constant BOTS_LEGACY_STATE_FILE 17
- constant BOTS_V2_STATE_FILE 18
- constant BOTS_STATE_FILE 19
- constant BOTS_LEGACY_MODEL_CACHE_FILE 20
- constant BOTS_MODEL_CACHE_FILE 21
- function createDefaultBotsConfig 24
- function createDefaultBotCommands 31
- function normalizeBotCommandPolicy 35
- function normalizeBotCurrentOptions 53
- function normalizeBotDraftOptions 72
- function getDefaultBotReplyGranularity 82
- function buildBotCredentialKey 88
- function buildBotWebhookSecretKey 92
- constant BOT_BIND_CODE_TTL_MS 12; passed on from packages/shared/src/bots.ts

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: BOT_BIND_CODE_TTL_MS, DEFAULT_BOT_COMMANDS, DEFAULT_BOT_REPLY_GRANULARITY, normalizeBotReplyGranularity, type BotCommandPolicy, type BotCurrentOptions, type BotDraftOptions, type BotProvider, type BotsConfigFile
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/groupAdminAttention.ts

(a) 53 lines; ledger id 2186; Rust file crates/zc-services/src/bots/group_admin_attention.rs (skeleton)

(b) exports (kind name line):
- class BotAdminRequiredError 4; public methods: constructor
- class BotReplyError 14; public methods: constructor
- function createGroupAdminAttention 21

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotActor, type BotOutboundMessage

(d) tests that import it (path, lines, cases):
- packages/services/test/botAdminAttention.test.ts, 33, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/groupDeliveryThrottle.ts

(a) 12 lines; ledger id 2187; Rust file crates/zc-services/src/bots/group_delivery_throttle.rs (skeleton)

(b) exports (kind name line):
- function createGroupDeliveryThrottle 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botGroupDeliveryThrottle.test.ts, 16, 1

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2

## packages/services/src/bots/groupQueueCard.ts

(a) 50 lines; ledger id 2188; Rust file crates/zc-services/src/bots/group_queue_card.rs (skeleton)

(b) exports (kind name line):
- function createGroupQueueCardSync 6

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotGroupInputProgress, type BotGroupInputStatus

(d) tests that import it (path, lines, cases):
- packages/services/test/groupQueueCard.test.ts, 69, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/groupReply.ts

(a) 12 lines; ledger id 2189; Rust file crates/zc-services/src/bots/group_reply.rs (skeleton)

(b) exports (kind name line):
- function getUnavailableReplyFallback 6

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotOutboundMessage

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/groupResultDelivery.ts

(a) 92 lines; ledger id 2190; Rust file crates/zc-services/src/bots/group_result_delivery.rs (skeleton)

(b) exports (kind name line):
- function createGroupResultDelivery 15

(c) leans on:
- packages/services/src/bots/groupReply.ts -> crates/zc-services/src/bots/group_reply.rs [skeleton]: getUnavailableReplyFallback
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotGroupDelivery
- outside node:timers/promises [STANDS crates/zc-rt/src/ctx.rs]: setTimeout

(d) tests that import it (path, lines, cases):
- packages/services/test/botGroupDelivery.test.ts, 285, 8
- packages/services/test/channelReply.test.ts, 431, 17

(e) what it does to the world (calls):
- clock 4: Date.now 4

## packages/services/src/bots/groupSessions.ts

(a) 37 lines; ledger id 2191; Rust file crates/zc-services/src/bots/group_sessions.rs (skeleton)

(b) exports (kind name line):
- function getBotConversationKey 4
- function getBotStateKey 17
- function isGroupOwnerCommand 26
- function canAnswerGroupQuestion 30

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotActor, type BotContextState

(d) tests that import it (path, lines, cases):
- packages/services/test/botsGroupSessions.test.ts, 134, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/messages.ts

(a) 300 lines; ledger id 2192; Rust file crates/zc-services/src/bots/messages.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- type BotMessageLocale 3
- type BotMessageId 282
- function normalizeBotMessageLocale 284
- function formatBotMessage 290

(c) leans on:
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/astrbotSelectionPayload.ts

(a) 136 lines; ledger id 2175; Rust file crates/zc-services/src/bots/astrbot_selection_payload.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function buildAstrBotSelectionDeliveryPayload 111

(c) leans on:
- packages/services/src/bots/messages.ts -> crates/zc-services/src/bots/messages.rs [skeleton]: formatBotMessage
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type SelectionPrompt
- packages/shared/src/bots/bridge.ts -> crates/zc-shared/src/bots/bridge.rs [ported]: type BotsBridgeDeliveryPayload
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/modelSelectionHelpers.ts

(a) 11 lines; ledger id 2193; Rust file crates/zc-services/src/bots/model_selection_helpers.rs (skeleton)

(b) exports (kind name line):
- function resolveTaskModel 5
- function getNativeModelProviderId 9

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/providers/groupInputReaction.ts

(a) 45 lines; ledger id 2195; Rust file crates/zc-services/src/bots/providers/group_input_reaction.rs (skeleton)

(b) exports (kind name line):
- type GroupInputReaction 1
- function createGroupInputReactionUpdater 11

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/groupInputReaction.test.ts, 50, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/providers/groupMemberDirectory.ts

(a) 46 lines; ledger id 2196; Rust file crates/zc-services/src/bots/providers/group_member_directory.rs (skeleton)

(b) exports (kind name line):
- interface GroupMemberPage 1
- function createGroupMemberDirectory 7

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botsGroupMemberDirectory.test.ts, 43, 3

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/bots/providers/providerRequest.ts

(a) 80 lines; ledger id 2197; Rust file crates/zc-services/src/bots/providers/provider_request.rs (skeleton)

(b) exports (kind name line):
- interface BotProviderJsonResponse 3
- interface BotProviderResponse 10
- function fetchBotProvider 47
- function fetchBotProviderJson 60

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botsProviderRequest.test.ts, 99, 4

(e) what it does to the world (calls):
- network 1: fetch 1
- timers 1: setTimeout 1

## packages/services/src/bots/replyFormatter.ts

(a) 429 lines; ledger id 2201; Rust file crates/zc-services/src/bots/reply_formatter.rs (skeleton)

(b) exports (kind name line):
- interface BotReplyToolCallState 11
- type BotAssistantReplyBlock 28
- function formatBotToolCallSummaryLine 249
- function extractBotAssistantResponseMessages 296
- function formatBotToolCallReply 313
- function formatBotPermissionRequestSummary 320
- function isBotToolCallReplyTerminal 344
- function updateBotReplyToolCalls 373
- function formatBotAssistantReplyBlocks 406

(c) leans on:
- packages/services/src/bots/messages.ts -> crates/zc-services/src/bots/messages.rs [skeleton]: normalizeBotMessageLocale
- packages/shared/src/permission-request-preview.ts -> crates/zc-shared/src/permission_request_preview.rs [ported]: getPermissionRequestPreview
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale
- packages/shared/src/tool-call-summary.ts -> crates/zc-shared/src/tool_call_summary.rs [ported]: getCompactToolCallSummary
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePermissionRequest, type ZCodeStreamEvent, type ZCodeTaskChangeSummary

(d) tests that import it (path, lines, cases):
- packages/services/test/botsReplyFormatter.test.ts, 290, 14

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/statusFormatting.ts

(a) 202 lines; ledger id 2203; Rust file crates/zc-services/src/bots/status_formatting.rs (skeleton)

(b) exports (kind name line):
- function taskStatus 14
- function formatTaskRunningDuration 18
- function formatStatusTaskLine 60
- function readTaskWorkedDurationMs 64
- function readLatestAssistantTurnChangeSummary 93
- function normalizeStatusProgressText 113
- function truncateLiveStatusProgressText 121
- function formatStatusStreamToolProgress 159
- function readLatestTaskProgress 173

(c) leans on:
- packages/services/src/session/taskChangeSummary.ts -> crates/zc-services/src/session/task_change_summary.rs [skeleton]: buildPerTurnChangeSummaries
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePersistedToolCall, type ZCodeSessionFile, type ZCodeStreamEvent, type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/bots/storageMigration.ts

(a) 89 lines; ledger id 2204; Rust file crates/zc-services/src/bots/storage_migration.rs (skeleton)

(b) exports (kind name line):
- function importLegacyBotConfig 52
- function importLegacyBotState 71

(c) leans on:
- packages/services/src/bots/config.ts -> crates/zc-services/src/bots/config.rs [skeleton]: normalizeBotCurrentOptions, normalizeBotDraftOptions
- packages/shared/src/custom-model-value.ts -> crates/zc-shared/src/custom_model_value.rs [ported]: decodeCustomModelValue
- packages/shared/src/legacy-model-provider-identity.ts -> crates/zc-shared/src/legacy_model_provider_identity.rs [ported]: migrateLegacyModelProviderId, migrateLegacyOfficialGlmModelId
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema, type ModelSelection
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER

(d) tests that import it (path, lines, cases):
- packages/services/test/botsStorageMigration.test.ts, 82, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/repo.ts

(a) 101 lines; ledger id 2202; Rust file crates/zc-services/src/bots/repo.rs (skeleton)

(b) exports (kind name line):
- class BotsRepo 35; public methods: readConfig, readState, updateContext, writeConfig, writeState

(c) leans on:
- packages/services/src/bots/config.ts -> crates/zc-services/src/bots/config.rs [skeleton]: BOTS_CONFIG_FILE, BOTS_LEGACY_CONFIG_FILE, BOTS_LEGACY_STATE_FILE, BOTS_STATE_FILE, BOTS_V2_STATE_FILE, createDefaultBotsConfig
- packages/services/src/bots/storageMigration.ts -> crates/zc-services/src/bots/storage_migration.rs [skeleton]: importLegacyBotConfig, importLegacyBotState
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: botsConfigFileSchema, botsStateFileSchema, type BotContextState, type BotsConfigFile, type BotsStateFile
- packages/shared/src/node/privateFilePersistence.ts -> crates/zc-shared/src/node/private_file_persistence.rs [ported]: atomicWritePrivateTextFile, withFileLock
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readFile 1

## packages/services/src/bots/taskStreamHub.ts

(a) 51 lines; ledger id 2205; Rust file crates/zc-services/src/bots/task_stream_hub.rs (skeleton)

(b) exports (kind name line):
- function createBotTaskStreamHub 6

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botTaskStreamHub.test.ts, 54, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/topicContinuation.ts

(a) 112 lines; ledger id 2207; Rust file crates/zc-services/src/bots/topic_continuation.rs (skeleton)

(b) exports (kind name line):
- function createTopicContinuation 17

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/botTopicContinuation.test.ts, 127, 8

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/topicHistory.ts

(a) 93 lines; ledger id 2208; Rust file crates/zc-services/src/bots/topic_history.rs (skeleton)

(b) exports (kind name line):
- class TopicHistoryPermissionError 4; public methods: none
- function readTopicHistory 14

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotTopicHistoryBatch, type BotTopicHistoryRequest, type BotTopicMessage

(d) tests that import it (path, lines, cases):
- packages/services/test/botTopicHistory.test.ts, 129, 8
- packages/services/test/botsFeishuProvider.test.ts, 3535, 81
- packages/services/test/botsService.groups.test.ts, 2578, 90

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/topicHistoryAttachment.ts

(a) 73 lines; ledger id 2209; Rust file crates/zc-services/src/bots/topic_history_attachment.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function createTopicHistoryAttachment 6
- function botGroupCommandId 69

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotTopicHistoryBatch
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePromptFileAttachment
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/topicHistoryAttachment.test.ts, 51, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/topicPreparationState.ts

(a) 76 lines; ledger id 2210; Rust file crates/zc-services/src/bots/topic_preparation_state.rs (skeleton)

(b) exports (kind name line):
- type TopicPreparationStatus 3
- function createTopicPreparationState 6

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotInboundMessage

(d) tests that import it (path, lines, cases):
- packages/services/test/botTopicPreparationState.test.ts, 41, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/topicResource.ts

(a) 163 lines; ledger id 2211; Rust file crates/zc-services/src/bots/topic_resource.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface TopicResourceRequest 10
- interface TopicResourceMessage 23
- interface TopicResourceDependencies 31
- function readAuthorizedTopicResource 48
- function authorizeTopicResource 84

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotInboundAttachment, type BotsConfigFile, type BotsStateFile
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace

(d) tests that import it (path, lines, cases):
- packages/services/test/botTopicResource.test.ts, 241, 10

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/bots.ts

(a) 228 lines; ledger id 2177; Rust file crates/zc-services/src/bots/bots.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface BotCreateBindCodeParams 19
- interface BotSaveBotParams 25
- interface BotTestResult 31
- interface BotBindCodeResult 38
- interface BotListWorkspaceRefsParams 43
- interface BotUserConfigOptionsParams 47
- interface BotAutomationRunWatchParams 53
- interface BotWeixinRegistrationBeginResult 62
- interface BotWeixinRegistrationPollParams 69
- type BotWeixinRegistrationPollResult 73
- interface BotFeishuRegistrationBeginParams 88
- interface BotFeishuRegistrationBeginResult 92
- interface BotFeishuRegistrationPollParams 102
- type BotFeishuRegistrationPollResult 108
- interface IBotsService 129
- constant IBotsService 215
- interface BotRemoteWorkspaceResolution 218
- type BotRemoteWorkspaceResolver 225

(c) leans on:
- packages/services/src/bots/topicResource.ts -> crates/zc-services/src/bots/topic_resource.rs [skeleton]: (whole module)
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type ZCodeAgentAppRuntimePreferences
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotContextState, type BotInboundMessage, type BotOutboundMessage, type BotProvider, type BotProviderCallbackResult, type BotServiceStatus, type BotWorkspaceRef, type BotsConfigFile, type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeConfigOption, type ZCodeProvider

(d) tests that import it (path, lines, cases):
- packages/desktop/test/connectDesktopSourceServer.test.ts, 162, 5
- packages/desktop/test/windowTopicResourceRelay.test.ts, 98, 3
- packages/server/test/botsHttp.test.ts, 136, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/providers/types.ts

(a) 141 lines; ledger id 2199; Rust file crates/zc-services/src/bots/providers/types.rs (skeleton)

(b) exports (kind name line):
- interface BotTypingTarget 11
- interface BotProviderDownloadedAttachment 17
- type BotStreamingReplyCardBlock 22
- interface BotStreamingReplyCardState 34
- interface BotStreamingReplyCardHandle 41
- type BotTransientInteractionCardHandle 45
- interface BotProviderAcknowledgeResult 47
- type BotTaskLifecyclePhase 55
- interface BotProviderAdapter 57

(c) leans on:
- packages/services/src/bots/providers/groupInputReaction.ts -> crates/zc-services/src/bots/providers/group_input_reaction.rs [skeleton]: (whole module)
- packages/services/src/bots/topicResource.ts -> crates/zc-services/src/bots/topic_resource.rs [skeleton]: (whole module)
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotActor, type BotConfig, type BotInboundAttachment, type BotInboundMessage, type BotOutboundMessage, type BotProviderCallbackResult
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/providers/astrbotProvider.ts

(a) 335 lines; ledger id 2194; Rust file crates/zc-services/src/bots/providers/astrbot_provider.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface AstrBotProviderOptions 64
- interface AstrBotProvider 70
- function createAstrBotBotProvider 74

(c) leans on:
- packages/services/src/bots/astrbotBridgePort.ts -> crates/zc-services/src/bots/astrbot_bridge_port.rs [skeleton]: type AstrBotBridgeTransport, type IAstrBotBridgeService
- packages/services/src/bots/astrbotSelectionPayload.ts -> crates/zc-services/src/bots/astrbot_selection_payload.rs [skeleton]: buildAstrBotSelectionDeliveryPayload
- packages/services/src/bots/botsDeliveryLog.ts -> crates/zc-services/src/bots/bots_delivery_log.rs [skeleton]: BotsDeliveryLog, type BotsDeliveryReplay
- packages/services/src/bots/providers/types.ts -> crates/zc-services/src/bots/providers/types.rs [skeleton]: type BotProviderAdapter, type BotTaskLifecyclePhase
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotActor, type BotInboundMessage, type BotOutboundMessage
- packages/shared/src/bots/bridge.ts -> crates/zc-shared/src/bots/bridge.rs [ported]: BOTS_BRIDGE_PROTOCOL_VERSION, botsBridgeCommandFrameSchema, type BotsBridgeCommandFrame, type BotsBridgeDeliveryFrame, type BotsBridgeDeliveryPayload, type BotsBridgeResumeCursor, type BotsBridgeServerFrame, type BotsBridgeStreamState
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/bots/providers/telegramProvider.ts

(a) 560 lines; ledger id 2198; Rust file crates/zc-services/src/bots/providers/telegram_provider.rs (skeleton)

(b) exports (kind name line):
- function createTelegramBotProvider 329

(c) leans on:
- packages/services/src/bots/commandOrder.ts -> crates/zc-services/src/bots/command_order.rs [skeleton]: BOT_MENU_COMMAND_ORDER
- packages/services/src/bots/providers/providerRequest.ts -> crates/zc-services/src/bots/providers/provider_request.rs [skeleton]: fetchBotProvider, fetchBotProviderJson
- packages/services/src/bots/providers/types.ts -> crates/zc-services/src/bots/providers/types.rs [skeleton]: type BotProviderAdapter
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotInboundAttachment, type BotInboundMessage, type BotOutboundMessage, type SelectionPrompt

(d) tests that import it (path, lines, cases):
- packages/services/test/botsTelegramProvider.test.ts, 567, 19

(e) what it does to the world (calls):
- network 2: fetch 2
- timers 1: setTimeout 1

## packages/services/src/bots/providers/webhookProvider.ts

(a) 241 lines; ledger id 2200; Rust file crates/zc-services/src/bots/providers/webhook_provider.rs (skeleton)

(b) exports (kind name line):
- function createWebhookBotProvider 131

(c) leans on:
- packages/services/src/bots/providers/types.ts -> crates/zc-services/src/bots/providers/types.rs [skeleton]: type BotProviderAdapter
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotInboundAttachment, type BotInboundMessage, type BotOutboundMessage, type BotStructuredElicitationResponse, type SelectionPrompt

(d) tests that import it (path, lines, cases):
- packages/services/test/botsWebhookProvider.test.ts, 180, 4

(e) what it does to the world (calls):
- network 1: fetch 1
- timers 1: setTimeout 1
- clock 2: Date.now 2

## packages/services/src/bots/telegramChannelRuntime.ts

(a) 407 lines; ledger id 2206; Rust file crates/zc-services/src/bots/telegram_channel_runtime.rs (skeleton)

(b) exports (kind name line):
- function createTelegramChannelRuntime 47

(c) leans on:
- packages/services/src/bots/channelRuntime.ts -> crates/zc-services/src/bots/channel_runtime.rs [skeleton]: BOT_RUNTIME_LOCK_RETRY_MS, acquireTelegramPollingLock, assertBotCallbackSucceeded, createBotConnectionFingerprint, createLatestRuntimeRefreshQueue, type BotRuntimeLogger, type BotRuntimeStatusSink, waitFor
- packages/services/src/bots/providers/providerRequest.ts -> crates/zc-services/src/bots/providers/provider_request.rs [skeleton]: fetchBotProvider, fetchBotProviderJson
- packages/services/src/bots/providers/types.ts -> crates/zc-services/src/bots/providers/types.rs [skeleton]: type BotProviderAdapter
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type BotConfig, type BotProviderCallbackResult, type BotsConfigFile

(d) tests that import it (path, lines, cases):
- packages/services/test/botsChannelRuntime.test.ts, 880, 21

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/workspaceHelpers.ts

(a) 121 lines; ledger id 2212; Rust file crates/zc-services/src/bots/workspace_helpers.rs (skeleton)

(b) exports (kind name line):
- function getWorkspaceKey 3
- function getWorkspaceLabel 7
- function createWorkspaceRef 11
- function normalizeAllowedWorkspaces 28
- function isWorkspaceAllowed 36
- function filterAllowedWorkspaces 43
- function normalizeConfiguredAllowedWorkspaces 71
- function firstAllowedWorkspace 88
- function resolveWorkspaceByValue 100

(c) leans on:
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: ALL_BOT_WORKSPACES, type BotConfig, type BotWorkspaceRef

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/botConfigHelpers.ts

(a) 127 lines; ledger id 2176; Rust file crates/zc-services/src/bots/bot_config_helpers.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function getContextKey 16
- function findBot 20
- function findCallbackBot 24
- function findAuthorizedBot 39
- function findBoundUser 64
- function normalizeBotConfig 68
- function isUserCommandAllowed 90
- function normalizeConfigBots 122

(c) leans on:
- packages/services/src/bots/config.ts -> crates/zc-services/src/bots/config.rs [skeleton]: normalizeBotCommandPolicy, normalizeBotCurrentOptions
- packages/services/src/bots/workspaceHelpers.ts -> crates/zc-services/src/bots/workspace_helpers.rs [skeleton]: normalizeAllowedWorkspaces
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: normalizeBotReplyGranularity, type BotActor, type BotCommandPolicy, type BotConfig, type BotProvider, type BotsConfigFile

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bots/botsService.ts

(a) 9891 lines; ledger id 2179; Rust file crates/zc-services/src/bots/bots_service.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function createBotsService 747

(c) leans on:
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: type ModelSelectionView
- packages/provider/src/model-selection-config.ts -> crates/zc-provider/src/model_selection_config.rs [ported]: completeNewModelSelection
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type IDisposable
- packages/services/src/bot-project-runtime/contract.ts -> crates/zc-services/src/bot_project_runtime/contract.rs [skeleton]: type BotRemoteRuntimeService
- packages/services/src/bots/botConfigHelpers.ts -> crates/zc-services/src/bots/bot_config_helpers.rs [skeleton]: findAuthorizedBot, findBot, findBoundUser, findCallbackBot, isUserCommandAllowed, normalizeBotConfig, normalizeConfigBots
- packages/services/src/bots/bots.ts -> crates/zc-services/src/bots/bots.rs [skeleton]: type BotAutomationRunWatchParams, type BotBindCodeResult, type BotCreateBindCodeParams, type BotListWorkspaceRefsParams, type BotSaveBotParams, type BotTestResult, type BotUserConfigOptionsParams, type IBotsService
- packages/services/src/bots/channelReply.ts -> crates/zc-services/src/bots/channel_reply.rs [skeleton]: replyToBotChannel
- packages/services/src/bots/commandOrder.ts -> crates/zc-services/src/bots/command_order.rs [skeleton]: BOT_MENU_COMMAND_ORDER
- packages/services/src/bots/commandParser.ts -> crates/zc-services/src/bots/command_parser.rs [skeleton]: parseBotCommand
- packages/services/src/bots/config.ts -> crates/zc-services/src/bots/config.rs [skeleton]: buildBotCredentialKey, buildBotWebhookSecretKey, getDefaultBotReplyGranularity, normalizeBotCommandPolicy, normalizeBotCurrentOptions
- NO LEDGER ROW (banned by path): packages/services/src/bots/feishuChannelRuntime.ts: createFeishuChannelRuntime
- packages/services/src/bots/groupAdminAttention.ts -> crates/zc-services/src/bots/group_admin_attention.rs [skeleton]: BotAdminRequiredError, BotReplyError, createGroupAdminAttention
- packages/services/src/bots/groupDeliveryThrottle.ts -> crates/zc-services/src/bots/group_delivery_throttle.rs [skeleton]: createGroupDeliveryThrottle
- packages/services/src/bots/groupQueueCard.ts -> crates/zc-services/src/bots/group_queue_card.rs [skeleton]: createGroupQueueCardSync
- packages/services/src/bots/groupResultDelivery.ts -> crates/zc-services/src/bots/group_result_delivery.rs [skeleton]: createGroupResultDelivery
- packages/services/src/bots/groupSessions.ts -> crates/zc-services/src/bots/group_sessions.rs [skeleton]: canAnswerGroupQuestion, getBotConversationKey, getBotStateKey, isGroupOwnerCommand
- packages/services/src/bots/messages.ts -> crates/zc-services/src/bots/messages.rs [skeleton]: formatBotMessage, type BotMessageId
- packages/services/src/bots/modelSelectionHelpers.ts -> crates/zc-services/src/bots/model_selection_helpers.rs [skeleton]: getNativeModelProviderId
- NO LEDGER ROW (banned by path): packages/services/src/bots/providers/feishuAppRegistration.ts: beginFeishuAppRegistration, pollFeishuAppRegistration
- NO LEDGER ROW (banned by path): packages/services/src/bots/providers/feishuProvider.ts: createFeishuBotProvider, splitFeishuText
- packages/services/src/bots/providers/telegramProvider.ts -> crates/zc-services/src/bots/providers/telegram_provider.rs [skeleton]: createTelegramBotProvider
- packages/services/src/bots/providers/types.ts -> crates/zc-services/src/bots/providers/types.rs [skeleton]: type BotProviderAdapter, type BotStreamingReplyCardBlock, type BotStreamingReplyCardHandle, type BotTransientInteractionCardHandle, type BotTypingTarget
- packages/services/src/bots/providers/webhookProvider.ts -> crates/zc-services/src/bots/providers/webhook_provider.rs [skeleton]: createWebhookBotProvider
- NO LEDGER ROW (banned by path): packages/services/src/bots/providers/weixinProvider.ts: createWeixinBotProvider
- NO LEDGER ROW (banned by path): packages/services/src/bots/providers/weixinRegistration.ts: beginWeixinRegistration, pollWeixinRegistration
- packages/services/src/bots/replyFormatter.ts -> crates/zc-services/src/bots/reply_formatter.rs [skeleton]: extractBotAssistantResponseMessages, formatBotAssistantReplyBlocks, formatBotPermissionRequestSummary, formatBotToolCallReply, formatBotToolCallSummaryLine, isBotToolCallReplyTerminal, type BotAssistantReplyBlock, type BotReplyToolCallState, updateBotReplyToolCalls
- packages/services/src/bots/repo.ts -> crates/zc-services/src/bots/repo.rs [skeleton]: BotsRepo
- packages/services/src/bots/statusFormatting.ts -> crates/zc-services/src/bots/status_formatting.rs [skeleton]: formatStatusStreamToolProgress, formatStatusTaskLine, formatTaskRunningDuration, normalizeStatusProgressText, readLatestAssistantTurnChangeSummary, readLatestTaskProgress, readTaskWorkedDurationMs, taskStatus, truncateLiveStatusProgressText
- packages/services/src/bots/taskStreamHub.ts -> crates/zc-services/src/bots/task_stream_hub.rs [skeleton]: createBotTaskStreamHub
- packages/services/src/bots/telegramChannelRuntime.ts -> crates/zc-services/src/bots/telegram_channel_runtime.rs [skeleton]: createTelegramChannelRuntime
- packages/services/src/bots/topicContinuation.ts -> crates/zc-services/src/bots/topic_continuation.rs [skeleton]: createTopicContinuation
- packages/services/src/bots/topicHistory.ts -> crates/zc-services/src/bots/topic_history.rs [skeleton]: TopicHistoryPermissionError
- packages/services/src/bots/topicHistoryAttachment.ts -> crates/zc-services/src/bots/topic_history_attachment.rs [skeleton]: botGroupCommandId, createTopicHistoryAttachment
- packages/services/src/bots/topicPreparationState.ts -> crates/zc-services/src/bots/topic_preparation_state.rs [skeleton]: createTopicPreparationState
- packages/services/src/bots/topicResource.ts -> crates/zc-services/src/bots/topic_resource.rs [skeleton]: authorizeTopicResource, readAuthorizedTopicResource
- NO LEDGER ROW (banned by path): packages/services/src/bots/weixinChannelRuntime.ts: createWeixinChannelRuntime
- packages/services/src/bots/workspaceHelpers.ts -> crates/zc-services/src/bots/workspace_helpers.rs [skeleton]: createWorkspaceRef, filterAllowedWorkspaces, firstAllowedWorkspace, getWorkspaceKey, getWorkspaceLabel, isWorkspaceAllowed, normalizeAllowedWorkspaces, normalizeConfiguredAllowedWorkspaces, resolveWorkspaceByValue
- packages/services/src/broadcast/broadcast.ts -> crates/zc-services/src/broadcast/broadcast.rs [skeleton]: type IBroadcastService
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/memoryDiagnostics.ts -> crates/zc-services/src/memory_diagnostics.rs [skeleton]: registerMemoryDiagnosticsProvider
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: type IModelSelectionService
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/services/src/project-catalog/contract.ts -> crates/zc-services/src/project_catalog/contract.rs [skeleton]: type ProjectCatalogSnapshot
- packages/services/src/project-catalog/index.ts -> crates/zc-services/src/project_catalog/index.rs [skeleton]: readProjectCatalog
- packages/services/src/project-catalog/selection-id.ts -> crates/zc-services/src/project_catalog/selection_id.rs [skeleton]: projectSelectionId
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService
- packages/services/src/session/sessionModeOptions.ts -> crates/zc-services/src/session/session_mode_options.rs [skeleton]: resolveProviderModeIdFromConfigOptions
- packages/services/src/session/sessionTitle.ts -> crates/zc-services/src/session/session_title.rs [skeleton]: deriveSessionTitle
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type IZCodeTaskService
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/shared/src/assistant-message-parts.ts -> crates/zc-shared/src/assistant_message_parts.rs [ported]: appendAssistantMessagePart, type ZCodeAssistantMessagePart
- packages/shared/src/assistant-presentation.ts -> crates/zc-shared/src/assistant_presentation.rs [ported]: buildZCodeAssistantPresentation
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: ALL_BOT_WORKSPACES, BOT_BIND_CODE_TTL_MS, BOT_TASK_BROADCAST_CHANNEL, BOT_TASK_STREAM_BROADCAST_CHANNEL, getSupportedBotReplyGranularities, isFeishuBotProvider, normalizeBotReplyGranularity, type BotActor, type BotCommand, type BotConfig, type BotContextState, type BotDraftOptions, type BotGroupDelivery, type BotGroupInputProgress, type BotGroupInputStatus, type BotInboundAttachment, type BotInboundMessage, type BotOutboundMessage, type BotPendingElicitation, type BotProvider, type BotProviderCallbackResult, type BotReplyGranularity, type BotRuntimeInfo, type BotStructuredElicitationResponse, type BotTaskBroadcastPayload, type BotTaskStreamBroadcastPayload, type BotWorkspaceRef, type BotsConfigFile, type SelectionPrompt, type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/conversationSelection.ts -> crates/zc-shared/src/conversation_selection.rs [ported]: CONVERSATION_SELECTION_MAX_TEXT_LENGTH
- packages/shared/src/custom-model-value.ts -> crates/zc-shared/src/custom_model_value.rs [ported]: decodeCustomModelValue, encodeCustomModelValue
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/permission-request-preview.ts -> crates/zc-shared/src/permission_request_preview.rs [ported]: getPermissionRequestPreview
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteHostWorkspaceIdentity, parseRemoteWorkspaceIdentity, remoteHostIdFromWorkspaceIdentity
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER, normalizeAgentProviderToZCodeAgent
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TaskStreamMirrorableEvent, type ZCodeConfigOption, type ZCodeElicitationQuestion, type ZCodeElicitationRequest, type ZCodePermissionOption, type ZCodePermissionRequest, type ZCodePromptAttachment, type ZCodeProvider, type ZCodeStreamEvent, type ZCodeTaskMeta, type ZCodeTaskMode
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: generateTraceId
- outside node:buffer [PARTLY crates/zc-libs/src/codec.rs]: Buffer
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomBytes, randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/feishu-streaming-card-lifecycle.test.ts, 323, 1

(e) what it does to the world (calls):
- file system 3: mkdir 1, readFile 1, writeFile 1
- network 1: fetch 1
- timers 7: setInterval 2, setTimeout 5
- clock 35: Date.now 35
