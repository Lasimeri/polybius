# Port sheet: (root)/paths.ts (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 297 (service-order.tsv gives the node 297 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 297.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/paths.ts (file layer 0)

## packages/services/src/paths.ts

(a) 297 lines; ledger id 20; Rust file crates/zc-services/src/paths.rs (ported)

(b) exports (kind name line):
- constant ZCODE_WINDOWS_APP_INSTALL_DIR_ENV 15
- function isDataBaseDirEnvOverrideActive 27
- interface DataBaseDirTargetValidationOptions 31
- type DataBaseDirTargetValidationResult 37
- function setDataBaseDir 46
- function getDataBaseDir 53
- function setDataRootPathOverride 68
- function getZCodeDataRootDir 73
- function getConversationWorkspaceDir 79
- function getAppConfigDir 84
- function validateDataBaseDirTarget 168
- function getExportLogStageDir 192
- function getExportLogDir 196
- function getFeedbackRootDir 200
- function getFeedbackAttachmentDir 204
- function getFeedbackLogArchiveDir 208
- function getGitCheckpointIndexRootDir 212
- function getTasksIndexDatabasePath 217
- function getWorkspaceHash 227
- function getLegacyTaskSessionSnapshotPath 240
- function getLegacyDeletedTaskSessionSnapshotPath 249
- function getProviderWorkspaceConfigDir 262
- function copyDataDirectory 273

(c) leans on:
- packages/shared/src/data-root.ts -> crates/zc-shared/src/data_root.rs [ported]: ZCODE_DATA_ROOT_DIR_NAME
- packages/shared/src/env-names.ts -> crates/zc-shared/src/env_names.rs [ported]: readExternalEnvVar
- packages/shared/src/settings-errors.ts -> crates/zc-shared/src/settings_errors.rs [ported]: DATA_BASE_DIR_FORBIDDEN_WINDOWS_INSTALL_DIR_ERROR_CODE
- packages/shared/src/zcode-agent-runtime.ts -> crates/zc-shared/src/zcode_agent_runtime.rs [ported]: ZCODE_AGENT_RUNTIME
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: lstatSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: cp
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, join, win32
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/bot-automation-result-delivery.test.ts, 166, 1
- packages/desktop/test/e2e/bots/bot-runtime-authority.test.ts, 88, 2
- packages/desktop/test/remoteStartupProfile.test.ts, 70, 3
- packages/services/src/zcode-agent/genUiOutputEnv.test.ts, 37, 1
- packages/services/test/appCaCert.test.ts, 41, 2
- packages/services/test/botsChannelRuntime.test.ts, 880, 21
- packages/services/test/botsService.feishuRuntimeLock.test.ts, 68, 1
- packages/services/test/botsService.telegramPolling.test.ts, 147, 2
- packages/services/test/claudeNativeSessionImportFlow.test.ts, 336, 3
- packages/services/test/compactLogArchive.test.ts, 423, 7
- packages/services/test/credentialCacheRecovery.test.ts, 150, 6
- packages/services/test/dataBaseDirDefault.test.ts, 18, 1
- packages/services/test/dataBaseDirEnvLock.test.ts, 24, 2
- packages/services/test/dataRootInitializer.test.ts, 298, 10
- packages/services/test/legacyProviderUpgrade.test.ts, 181, 1
- packages/services/test/memoryService.test.ts, 388, 15
- packages/services/test/providerProvisioningRealStores.test.ts, 524, 11
- packages/services/test/providerRuntimeResolver.test.ts, 215, 10
- packages/services/test/sourceServerWorkspaceAliasRepo.concurrent.test.ts, 261, 5
- packages/services/test/sourceServerWorkspaceAliasRepo.test.ts, 2184, 33
- packages/services/test/taskIndexRepoOffPeakMarker.test.ts, 204, 6
- packages/services/test/taskIndexRepoUnreadCompareAndClear.test.ts, 293, 7
- packages/services/test/taskIndexRepoWorkspaceIdentity.test.ts, 287, 6
- packages/services/test/zcodeAgentService.v4.test.ts, 2328, 41
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97
- packages/services/test/zcodeSessionService.test.ts, 942, 17
- packages/services/test/zcodeTaskIndexSyncer.test.ts, 3367, 59

(e) what it does to the world (calls):
- file system 2: cp 1, lstatSync 1
- environment 6: homedir 1, process.env 4, process.platform 1
