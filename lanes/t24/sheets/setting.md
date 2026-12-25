# Port sheet: setting (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 6, lines: 782 (service-order.tsv gives the node 782 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 3 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/fs/atomic_file_utils.rs, crates/zc-services/src/fs/fs_fault_injection.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 261.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/setting/legacyAccountConnectionSettings.ts (file layer 0)
2. packages/services/src/setting/normalizeSettingsPatch.ts (file layer 0)
3. packages/services/src/setting/settingsWriteQueue.ts (file layer 0)
4. packages/services/src/setting/setting.ts (file layer 1)
5. packages/services/src/setting/settingService.ts (file layer 2)
6. packages/services/src/setting/observableSettingService.ts (file layer 2)

## packages/services/src/setting/legacyAccountConnectionSettings.ts

(a) 106 lines; ledger id 1893; Rust file crates/zc-services/src/setting/legacy_account_connection_settings.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface LegacyTeamConnection 13
- function readIncompleteLegacyTeamConnections 20
- function readLegacyAccountConnectionSettingsFile 43
- function needsLegacyAccountConnectionMigration 54
- function migrateLegacyAccountConnectionSettings 64
- function retainLegacyAccountConnectionFields 99

(c) leans on:
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/provider-family-connection-selection.ts -> crates/zc-shared/src/provider_family_connection_selection.rs [ported]: type ProviderFamilyConnectionSelectionSettings
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readFile 1

## packages/services/src/setting/normalizeSettingsPatch.ts

(a) 102 lines; ledger id 1894; Rust file crates/zc-services/src/setting/normalize_settings_patch.rs (skeleton)

(b) exports (kind name line):
- function normalizeSettingsPatch 3

(c) leans on:
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/setting/setting.ts

(a) 27 lines; ledger id 1896; Rust file crates/zc-services/src/setting/setting.rs (skeleton)

(b) exports (kind name line):
- type WorkspaceSettingsProjection 6
- interface ISettingService 11
- constant ISettingService 27

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/manual-review/pending/bot-r3-workspace-identity.test.ts, 285, 1
- packages/desktop/test/sourceServerDirectory.test.ts, 1959, 41
- packages/desktop/test/windowHostAttachmentRpcPolicy.test.ts, 100, 4
- packages/services/test/observableSettingService.test.ts, 32, 1
- packages/services/test/serviceCollectionExposure.test.ts, 21, 1
- packages/ui/test/useTabPersistence.test.ts, 220, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/setting/observableSettingService.ts

(a) 33 lines; ledger id 1895; Rust file crates/zc-services/src/setting/observable_setting_service.rs (skeleton)

(b) exports (kind name line):
- interface SettingServiceUpdatedEvent 4
- interface ObservableSettingService 8
- function createObservableSettingService 16

(c) leans on:
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings

(d) tests that import it (path, lines, cases):
- packages/services/test/observableSettingService.test.ts, 32, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/setting/settingsWriteQueue.ts

(a) 53 lines; ledger id 1898; Rust file crates/zc-services/src/setting/settings_write_queue.rs (skeleton)

(b) exports (kind name line):
- function getSettingsWriteQueueTimeoutMs 4
- function buildSettingsTempFile 15
- function withSettingsWriteQueueTimeout 19

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- environment 2: process.env 1, process.pid 1
- clock 1: Date.now 1

## packages/services/src/setting/settingService.ts

(a) 461 lines; ledger id 1897; Rust file crates/zc-services/src/setting/setting_service.rs (skeleton)

(b) exports (kind name line):
- function createSettingService 208
- function createSettingServiceWithMigrations 213

(c) leans on:
- packages/services/src/fs/atomicFileUtils.ts -> crates/zc-services/src/fs/atomic_file_utils.rs [skeleton]: atomicWriteText, withAtomicFileLock
- packages/services/src/fs/fsFaultInjection.ts -> crates/zc-services/src/fs/fs_fault_injection.rs [skeleton]: maybeThrowInjectedFsFault
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: copyDataDirectory, getAppConfigDir, getDataBaseDir, validateDataBaseDirTarget
- packages/services/src/runtime-tools/nodeEnv.ts -> crates/zc-services/src/runtime_tools/node_env.rs [ported]: isEffectiveDevelopmentNodeEnv
- packages/services/src/setting/legacyAccountConnectionSettings.ts -> crates/zc-services/src/setting/legacy_account_connection_settings.rs [skeleton]: migrateLegacyAccountConnectionSettings, needsLegacyAccountConnectionMigration, readIncompleteLegacyTeamConnections, readLegacyAccountConnectionSettingsFile, retainLegacyAccountConnectionFields, type LegacyTeamConnection
- packages/services/src/setting/normalizeSettingsPatch.ts -> crates/zc-services/src/setting/normalize_settings_patch.rs [skeleton]: normalizeSettingsPatch
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService, type WorkspaceSettingsProjection
- packages/services/src/setting/settingsWriteQueue.ts -> crates/zc-services/src/setting/settings_write_queue.rs [skeleton]: withSettingsWriteQueueTimeout
- packages/shared/src/log-format.ts -> crates/zc-shared/src/log_format.rs [ported]: formatLogPrefix
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings
- packages/shared/src/provider-family-connection-selection.ts -> crates/zc-shared/src/provider_family_connection_selection.rs [ported]: type ProviderFamilyConnectionSelectionSettings
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: formatZodError
- packages/shared/src/validationAppSettings.ts -> crates/zc-shared/src/validation_app_settings.rs [ported]: appSettingsPatchSchema, appSettingsSchema
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, rename
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir

(d) tests that import it (path, lines, cases):
- packages/services/test/providerProvisioningRealStores.test.ts, 524, 11

(e) what it does to the world (calls):
- file system 5: mkdir 2, readFile 2, rename 1
- timers 1: setTimeout 1
- environment 3: homedir 1, process.pid 2
- clock 2: Date.now 1, new Date() 1
