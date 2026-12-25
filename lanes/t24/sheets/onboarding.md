# Port sheet: onboarding (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 487 (service-order.tsv gives the node 487 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/fs/atomic_file_utils.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 163.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/onboarding/localUsageEvidence.ts (file layer 0)
2. packages/services/src/onboarding/onboardingRecord.ts (file layer 1)
3. packages/services/src/onboarding/onboardingRecordService.ts (file layer 2)

## packages/services/src/onboarding/localUsageEvidence.ts

(a) 163 lines; ledger id 1947; Rust file crates/zc-services/src/onboarding/local_usage_evidence.rs (skeleton)

(b) exports (kind name line):
- interface ResolveAgentSessionDbPathOptions 66
- function resolveAgentSessionDbPath 82
- function hasAnyAgentSessionRow 121
- interface CreateHasExistingLocalTaskOptions 144
- type HasExistingLocalTask 153
- function createHasExistingLocalTask 155

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile, readdir, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/test/localUsageEvidence.test.ts, 285, 21

(e) what it does to the world (calls):
- file system 3: readFile 1, readdir 1, stat 1
- database 3: .prepare 2, DatabaseSync 1
- environment 2: homedir 1, process.env 1

## packages/services/src/onboarding/onboardingRecord.ts

(a) 78 lines; ledger id 1948; Rust file crates/zc-services/src/onboarding/onboarding_record.rs (skeleton)

(b) exports (kind name line):
- interface OnboardingSettingsSyncPatch 11
- interface IOnboardingRecordService 19
- interface CreateOnboardingRecordServiceOptions 60
- type OnboardingRecordServiceFactory 65
- constant IOnboardingRecordService 69
- type OnboardingDecision 73; passed on from packages/shared/src/onboardingRecord.ts
- type OnboardingRecordEntry 73; passed on from packages/shared/src/onboardingRecord.ts
- type OnboardingRecordEntryInput 73; passed on from packages/shared/src/onboardingRecord.ts
- type OnboardingRecordFile 73; passed on from packages/shared/src/onboardingRecord.ts

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/onboardingRecord.ts -> crates/zc-shared/src/onboarding_record.rs [ported]: type OnboardingDecision, type OnboardingRecordEntry, type OnboardingRecordEntryInput, type OnboardingRecordFile
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings

(d) tests that import it (path, lines, cases):
- packages/ui/test/useOnboardingTrigger.test.ts, 137, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/onboarding/onboardingRecordService.ts

(a) 246 lines; ledger id 1949; Rust file crates/zc-services/src/onboarding/onboarding_record_service.rs (skeleton)

(b) exports (kind name line):
- function createOnboardingRecordService 53

(c) leans on:
- packages/services/src/fs/atomicFileUtils.ts -> crates/zc-services/src/fs/atomic_file_utils.rs [skeleton]: atomicWriteText
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/onboarding/onboardingRecord.ts -> crates/zc-services/src/onboarding/onboarding_record.rs [skeleton]: type CreateOnboardingRecordServiceOptions, type IOnboardingRecordService, type OnboardingSettingsSyncPatch
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/onboardingRecord.ts -> crates/zc-shared/src/onboarding_record.rs [ported]: onboardingDecisionSchema, onboardingRecordEntrySchema, onboardingRecordFileSchema, type OnboardingRecordEntry, type OnboardingRecordEntryInput, type OnboardingRecordFile
- packages/shared/src/validationAppSettings.ts -> crates/zc-shared/src/validation_app_settings.rs [ported]: appSettingsOccupationEnum
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, rm
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteStartupProfile.test.ts, 70, 3

(e) what it does to the world (calls):
- file system 5: mkdir 3, readFile 1, rm 1
- clock 2: new Date() 2
