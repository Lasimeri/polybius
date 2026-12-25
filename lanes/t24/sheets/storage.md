# Port sheet: storage (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 14, lines: 1151 (service-order.tsv gives the node 1151 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 1151.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/storage/domain/storageCatalog.ts (file layer 0)
2. packages/services/src/storage/contract.ts (file layer 0)
3. packages/services/src/storage/module.ts (file layer 0)
4. packages/services/src/storage/domain/cleanPlan.ts (file layer 1)
5. packages/services/src/storage/domain/usageAggregate.ts (file layer 1)
6. packages/services/src/storage/contract.example.ts (file layer 1)
7. packages/services/src/storage/app/ports.ts (file layer 2)
8. packages/services/src/storage/adapters/fsWalker.ts (file layer 2)
9. packages/services/src/storage/adapters/volumeProbe.ts (file layer 3)
10. packages/services/src/storage/adapters/fsCleaner.ts (file layer 3)
11. packages/services/src/storage/adapters/rootsResolver.ts (file layer 3)
12. packages/services/src/storage/app/scanJob.ts (file layer 3)
13. packages/services/src/storage/adapters/inProcessScanRunner.ts (file layer 4)
14. packages/services/src/storage/app/storageService.ts (file layer 4)

## packages/services/src/storage/contract.ts

(a) 35 lines; ledger id 1841; Rust file crates/zc-services/src/storage/contract.rs (skeleton)

(b) exports (kind name line):
- interface IStorageService 31
- type StorageCategoryId 9; passed on from packages/shared/src/storage.ts
- interface StorageCategoryUsage 9; passed on from packages/shared/src/storage.ts
- interface StorageCleanRequest 9; passed on from packages/shared/src/storage.ts
- interface StorageCleanResult 9; passed on from packages/shared/src/storage.ts
- type StorageCleanability 9; passed on from packages/shared/src/storage.ts
- interface StorageEntryUsage 9; passed on from packages/shared/src/storage.ts
- interface StorageManagementApi 9; passed on from packages/shared/src/storage.ts
- interface StoragePathError 9; passed on from packages/shared/src/storage.ts
- type StorageRootId 9; passed on from packages/shared/src/storage.ts
- interface StorageRootSpec 9; passed on from packages/shared/src/storage.ts
- interface StorageRootUsage 9; passed on from packages/shared/src/storage.ts
- type StorageScanStatus 9; passed on from packages/shared/src/storage.ts
- interface StorageUsageSnapshot 9; passed on from packages/shared/src/storage.ts
- interface StorageVolume 9; passed on from packages/shared/src/storage.ts
- interface StorageVolumeGroup 9; passed on from packages/shared/src/storage.ts

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageCategoryId, type StorageCategoryUsage, type StorageCleanRequest, type StorageCleanResult, type StorageCleanability, type StorageEntryUsage, type StorageManagementApi, type StoragePathError, type StorageRootId, type StorageRootSpec, type StorageRootUsage, type StorageScanStatus, type StorageUsageSnapshot, type StorageVolume, type StorageVolumeGroup

(d) tests that import it (path, lines, cases):
- packages/services/src/storage/contract.test.ts, 74, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/contract.example.ts

(a) 30 lines; ledger id 1840; Rust file crates/zc-services/src/storage/contract_example.rs (skeleton)

(b) exports (kind name line):
- function useStorageSection 7

(c) leans on:
- packages/services/src/storage/contract.ts -> crates/zc-services/src/storage/contract.rs [skeleton]: type IStorageService
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageUsageSnapshot

(d) tests that import it (path, lines, cases):
- packages/services/src/storage/contract.test.ts, 74, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/domain/storageCatalog.ts

(a) 221 lines; ledger id 1843; Rust file crates/zc-services/src/storage/domain/storage_catalog.rs (skeleton)

(b) exports (kind name line):
- interface StorageCatalogContext 8
- interface StorageClassification 13
- interface StorageCleanScope 20
- function normalizeStorageRelativePath 146
- function classifyStoragePath 160
- function getStorageCategoryCleanability 189
- function isProtectedStoragePath 193
- function getStorageCleanScopes 210

(c) leans on:
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageCategoryId, type StorageCleanability, type StorageRootId

(d) tests that import it (path, lines, cases):
- packages/services/test/storageCatalog.test.ts, 150, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/domain/cleanPlan.ts

(a) 80 lines; ledger id 1842; Rust file crates/zc-services/src/storage/domain/clean_plan.rs (skeleton)

(b) exports (kind name line):
- interface StorageCleanCandidate 12
- interface StorageCleanPlan 18
- constant SUBAGENT_ACTIVE_WINDOW_MS 24
- function planStorageClean 26

(c) leans on:
- packages/services/src/storage/domain/storageCatalog.ts -> crates/zc-services/src/storage/domain/storage_catalog.rs [skeleton]: classifyStoragePath, getStorageCategoryCleanability, isProtectedStoragePath, type StorageCatalogContext
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageCategoryId

(d) tests that import it (path, lines, cases):
- packages/services/test/storageCleanPlan.test.ts, 106, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/app/ports.ts

(a) 51 lines; ledger id 1837; Rust file crates/zc-services/src/storage/app/ports.rs (skeleton)

(b) exports (kind name line):
- interface RootsResolverPort 13
- interface StorageScanProgress 17
- interface StorageScanRunRequest 22
- interface ScanRunnerPort 29
- interface VolumeProbePort 34
- interface StorageDeleteResult 38
- interface FsCleanerPort 44

(c) leans on:
- packages/services/src/storage/domain/cleanPlan.ts -> crates/zc-services/src/storage/domain/clean_plan.rs [skeleton]: type StorageCleanCandidate
- packages/services/src/storage/domain/storageCatalog.ts -> crates/zc-services/src/storage/domain/storage_catalog.rs [skeleton]: type StorageCleanScope
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StoragePathError, type StorageRootSpec, type StorageRootUsage, type StorageVolume

(d) tests that import it (path, lines, cases):
- packages/services/test/storageService.test.ts, 168, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/adapters/rootsResolver.ts

(a) 39 lines; ledger id 1835; Rust file crates/zc-services/src/storage/adapters/roots_resolver.rs (skeleton)

(b) exports (kind name line):
- constant ZCODE_DATA_DIR_NAME 9
- function resolveStorageRoots 11
- function createStorageRootsResolver 31

(c) leans on:
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type RootsResolverPort
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageRootSpec
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/storageRootsResolver.test.ts, 24, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/adapters/volumeProbe.ts

(a) 41 lines; ledger id 1836; Rust file crates/zc-services/src/storage/adapters/volume_probe.rs (skeleton)

(b) exports (kind name line):
- function probeStorageVolume 10
- function createFsVolumeProbe 39

(c) leans on:
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type VolumeProbePort
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageVolume
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat, statfs
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname

(d) tests that import it (path, lines, cases):
- packages/services/test/storageAdapters.test.ts, 215, 8

(e) what it does to the world (calls):
- file system 3: stat 2, statfs 1

## packages/services/src/storage/app/scanJob.ts

(a) 111 lines; ledger id 1838; Rust file crates/zc-services/src/storage/app/scan_job.rs (skeleton)

(b) exports (kind name line):
- interface ScanJob 8
- function isAbortError 14
- function createScanJob 18

(c) leans on:
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type ScanRunnerPort, type StorageScanProgress
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageRootSpec, type StorageUsageSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## packages/services/src/storage/app/storageService.ts

(a) 109 lines; ledger id 1839; Rust file crates/zc-services/src/storage/app/storage_service.rs (skeleton)

(b) exports (kind name line):
- interface StorageServiceDependencies 13
- constant DEFAULT_STORAGE_PROGRESS_THROTTLE_MS 22
- function createStorageService 24

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type FsCleanerPort, type RootsResolverPort, type ScanRunnerPort
- packages/services/src/storage/app/scanJob.ts -> crates/zc-services/src/storage/app/scan_job.rs [skeleton]: createScanJob, type ScanJob
- packages/services/src/storage/contract.ts -> crates/zc-services/src/storage/contract.rs [skeleton]: type IStorageService
- packages/services/src/storage/domain/cleanPlan.ts -> crates/zc-services/src/storage/domain/clean_plan.rs [skeleton]: planStorageClean
- packages/services/src/storage/domain/storageCatalog.ts -> crates/zc-services/src/storage/domain/storage_catalog.rs [skeleton]: getStorageCategoryCleanability, getStorageCleanScopes
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StorageRootId, type StorageRootSpec, type StorageUsageSnapshot

(d) tests that import it (path, lines, cases):
- packages/services/test/storageService.test.ts, 168, 4

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/storage/domain/usageAggregate.ts

(a) 105 lines; ledger id 1844; Rust file crates/zc-services/src/storage/domain/usage_aggregate.rs (skeleton)

(b) exports (kind name line):
- interface StorageScanEntry 17
- interface StorageUsageAccumulator 23
- constant DEFAULT_MAX_ENTRIES_PER_CATEGORY 28
- function createStorageUsageAccumulator 36

(c) leans on:
- packages/services/src/storage/domain/storageCatalog.ts -> crates/zc-services/src/storage/domain/storage_catalog.rs [skeleton]: classifyStoragePath, getStorageCategoryCleanability
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: STORAGE_CATEGORY_IDS, STORAGE_MORE_ENTRIES_PATH, type StorageCategoryId, type StorageCategoryUsage, type StorageEntryUsage, type StorageRootSpec, type StorageRootUsage, type StorageVolume

(d) tests that import it (path, lines, cases):
- packages/services/test/storageAdapters.test.ts, 215, 8
- packages/services/test/storageUsageAggregate.test.ts, 55, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/storage/adapters/fsWalker.ts

(a) 142 lines; ledger id 1833; Rust file crates/zc-services/src/storage/adapters/fs_walker.rs (skeleton)

(b) exports (kind name line):
- interface WalkStorageRootOptions 11
- interface WalkStorageRootResult 22
- function createStorageAbortError 29
- function walkStorageRoot 43

(c) leans on:
- packages/services/src/storage/domain/usageAggregate.ts -> crates/zc-services/src/storage/domain/usage_aggregate.rs [skeleton]: type StorageScanEntry
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StoragePathError
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, opendir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join, relative, sep

(d) tests that import it (path, lines, cases):
- packages/services/test/storageAdapters.test.ts, 215, 8

(e) what it does to the world (calls):
- file system 2: lstat 1, opendir 1
- timers 1: setImmediate 1

## packages/services/src/storage/adapters/fsCleaner.ts

(a) 122 lines; ledger id 1832; Rust file crates/zc-services/src/storage/adapters/fs_cleaner.rs (skeleton)

(b) exports (kind name line):
- function createFsStorageCleaner 76

(c) leans on:
- packages/services/src/storage/adapters/fsWalker.ts -> crates/zc-services/src/storage/adapters/fs_walker.rs [skeleton]: walkStorageRoot
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type FsCleanerPort, type StorageDeleteResult
- packages/services/src/storage/domain/cleanPlan.ts -> crates/zc-services/src/storage/domain/clean_plan.rs [skeleton]: type StorageCleanCandidate
- packages/services/src/storage/domain/storageCatalog.ts -> crates/zc-services/src/storage/domain/storage_catalog.rs [skeleton]: normalizeStorageRelativePath, type StorageCleanScope
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, readdir, rm, rmdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join, relative, sep

(d) tests that import it (path, lines, cases):
- packages/services/test/storageAdapters.test.ts, 215, 8

(e) what it does to the world (calls):
- file system 4: lstat 1, readdir 1, rm 1, rmdir 1

## packages/services/src/storage/adapters/inProcessScanRunner.ts

(a) 55 lines; ledger id 1834; Rust file crates/zc-services/src/storage/adapters/in_process_scan_runner.rs (skeleton)

(b) exports (kind name line):
- interface RunStorageScanOptions 11
- function runStorageScan 22

(c) leans on:
- packages/services/src/storage/adapters/fsWalker.ts -> crates/zc-services/src/storage/adapters/fs_walker.rs [skeleton]: walkStorageRoot
- packages/services/src/storage/adapters/volumeProbe.ts -> crates/zc-services/src/storage/adapters/volume_probe.rs [skeleton]: createFsVolumeProbe
- packages/services/src/storage/app/ports.ts -> crates/zc-services/src/storage/app/ports.rs [skeleton]: type StorageScanProgress, type VolumeProbePort
- packages/services/src/storage/domain/usageAggregate.ts -> crates/zc-services/src/storage/domain/usage_aggregate.rs [skeleton]: createStorageUsageAccumulator
- packages/shared/src/storage.ts -> crates/zc-shared/src/storage.rs [ported]: type StoragePathError, type StorageRootSpec, type StorageRootUsage

(d) tests that import it (path, lines, cases):
- packages/services/test/storageAdapters.test.ts, 215, 8

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/storage/module.ts

(a) 10 lines; ledger id 1845; Rust file crates/zc-services/src/storage/module.rs (skeleton)

(b) exports (kind name line):
- constant storageModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
