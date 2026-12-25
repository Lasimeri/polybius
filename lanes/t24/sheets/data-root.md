# Port sheet: data-root (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 915 (service-order.tsv gives the node 915 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 915.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/data-root/types.ts (file layer 0)
2. packages/services/src/data-root/ownership.ts (file layer 1)
3. packages/services/src/data-root/migration.ts (file layer 2)
4. packages/services/src/data-root/initializer.ts (file layer 3)
5. packages/services/src/data-root/index.ts (file layer 4)

## packages/services/src/data-root/types.ts

(a) 75 lines; ledger id 23; Rust file crates/zc-services/src/data_root/types.rs (ported)

(b) exports (kind name line):
- type DataRootStatus 10
- type DataRootNonInteractiveAction 17
- interface DataRootInitOptions 19
- type DataRootInitResult 33
- interface LegacyDataRootCandidate 52
- interface LegacyDataRootCandidateStats 60
- interface DataRootMigrationProgress 66
- type DataRootMigrationResult 73

(c) leans on:
- packages/shared/src/data-root.ts -> crates/zc-shared/src/data_root.rs [ported]: type DataRootManifest, type DataRootManifestCreatedBy

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/data-root/ownership.ts

(a) 147 lines; ledger id 22; Rust file crates/zc-services/src/data_root/ownership.rs (ported)

(b) exports (kind name line):
- function resolveDataRootDir 24
- function readDataRootStatus 36
- function writeDataRootManifestIntoRoot 68
- function writeDataRootManifest 84
- function forfeitDataRootByLabel 106
- function forfeitConflictingDataRoot 127
- function readLegacyDataBaseDirFromSettings 136

(c) leans on:
- packages/services/src/data-root/types.ts -> crates/zc-services/src/data_root/types.rs [ported]: type DataRootStatus
- packages/shared/src/data-root.ts -> crates/zc-shared/src/data_root.rs [ported]: DATA_ROOT_MANIFEST_FILE_NAME, DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID, ZCODE_DATA_ROOT_DIR_NAME, parseDataRootManifest, type DataRootManifest
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/dataRootOwnership.test.ts, 179, 8

(e) what it does to the world (calls):
- file system 12: existsSync 5, mkdirSync 1, readFileSync 2, renameSync 2, rmSync 1, writeFileSync 1
- environment 1: process.pid 1
- clock 1: new Date() 1

## packages/services/src/data-root/migration.ts

(a) 358 lines; ledger id 21; Rust file crates/zc-services/src/data_root/migration.rs (ported)

(b) exports (kind name line):
- function discoverLegacyDataRootCandidates 61
- function collectLegacyCandidateStats 83
- function cleanupStaleMigrationStaging 199
- interface ExecuteDataRootCopyMigrationInput 226
- function executeDataRootCopyMigration 241

(c) leans on:
- packages/services/src/data-root/ownership.ts -> crates/zc-services/src/data_root/ownership.rs [ported]: forfeitConflictingDataRoot, readDataRootStatus, readLegacyDataBaseDirFromSettings, resolveDataRootDir, writeDataRootManifestIntoRoot
- packages/services/src/data-root/types.ts -> crates/zc-services/src/data_root/types.rs [ported]: type DataRootMigrationProgress, type DataRootMigrationResult, type LegacyDataRootCandidate, type LegacyDataRootCandidateStats
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/shared/src/data-root.ts -> crates/zc-shared/src/data_root.rs [ported]: DATA_ROOT_MANIFEST_FILE_NAME, DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID, LEGACY_ZCODE_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME, type DataRootManifest, type DataRootManifestCreatedBy
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, renameSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: chmod, copyFile, mkdir, opendir, rm, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/dataRootMigration.test.ts, 168, 5

(e) what it does to the world (calls):
- file system 19: chmod 1, copyFile 1, existsSync 2, mkdir 1, opendir 3, renameSync 1, rm 5, stat 5
- environment 2: homedir 2
- clock 3: Date.now 1, new Date() 2

## packages/services/src/data-root/initializer.ts

(a) 331 lines; ledger id 1; Rust file crates/zc-services/src/data_root/initializer.rs (ported)

(b) exports (kind name line):
- function getActiveDiagnosticRoot 47
- function releasePendingDiagnosticMode 108
- interface InitializeDataRootInput 114
- function initializeFreshDataRoot 139
- function initializeDataRootInteractive 160
- interface InitializeDataRootNonInteractiveInput 190
- function resolveDataRootActionFromEnv 198
- function initializeDataRootNonInteractive 217
- interface ExecuteDesktopMigrationInput 265
- function executeDesktopDataRootMigration 275
- function executeDesktopFreshStart 287
- function executeDataRootImport 295
- function resetDataRootInitializerForTest 328

(c) leans on:
- packages/services/src/data-root/migration.ts -> crates/zc-services/src/data_root/migration.rs [ported]: cleanupStaleMigrationStaging, discoverLegacyDataRootCandidates, executeDataRootCopyMigration
- packages/services/src/data-root/ownership.ts -> crates/zc-services/src/data_root/ownership.rs [ported]: forfeitConflictingDataRoot, forfeitDataRootByLabel, readDataRootStatus, writeDataRootManifest
- packages/services/src/data-root/types.ts -> crates/zc-services/src/data_root/types.rs [ported]: type DataRootInitResult, type DataRootMigrationProgress, type DataRootNonInteractiveAction, type LegacyDataRootCandidate
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getDataBaseDir, setDataRootPathOverride
- packages/shared/src/data-root.ts -> crates/zc-shared/src/data_root.rs [ported]: DATA_ROOT_MANIFEST_SCHEMA_VERSION, DATA_ROOT_PRODUCT_ID, type DataRootManifest, type DataRootManifestCreatedBy
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: chmodSync, mkdirSync, readdirSync, rmSync, statSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: tmpdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/dataRootInitializer.test.ts, 298, 10

(e) what it does to the world (calls):
- file system 7: chmodSync 2, mkdirSync 2, readdirSync 1, rmSync 1, statSync 1
- environment 3: process.env 1, process.pid 1, tmpdir 1
- clock 2: Date.now 1, new Date() 1

## packages/services/src/data-root/index.ts

(a) 4 lines; ledger id 1910; Rust file crates/zc-services/src/data_root/index.rs (skeleton)

(b) exports (kind name line):
- re-export * of './types.js' 1
- re-export * of './ownership.js' 2
- re-export * of './migration.js' 3
- re-export * of './initializer.js' 4

(c) leans on:
- packages/services/src/data-root/initializer.ts -> crates/zc-services/src/data_root/initializer.rs [ported]: (re-exports all)
- packages/services/src/data-root/migration.ts -> crates/zc-services/src/data_root/migration.rs [ported]: (re-exports all)
- packages/services/src/data-root/ownership.ts -> crates/zc-services/src/data_root/ownership.rs [ported]: (re-exports all)
- packages/services/src/data-root/types.ts -> crates/zc-services/src/data_root/types.rs [ported]: (re-exports all)

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
