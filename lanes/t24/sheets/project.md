# Port sheet: project (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 6, lines: 689 (service-order.tsv gives the node 689 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/project_storage/contract.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 10.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/project/module.ts (file layer 0)
2. packages/services/src/project/contract.ts (file layer 1)
3. packages/services/src/project/autoArchiveScheduler.ts (file layer 2)
4. packages/services/src/project/legacy-single-root.ts (file layer 2)
5. packages/services/src/project/contract.example.ts (file layer 2)
6. packages/services/src/project/index.ts (file layer 3)

## packages/services/src/project/autoArchiveScheduler.ts

(a) 111 lines; ledger id 2137; Rust file crates/zc-services/src/project/auto_archive_scheduler.rs (skeleton)

(b) exports (kind name line):
- constant TASK_AUTO_ARCHIVE_SCAN_INTERVAL_MS 9
- function shouldRescanTaskAutoArchive 17
- interface TaskAutoArchiveSchedulerOptions 21
- interface TaskAutoArchiveScheduler 30
- function createTaskAutoArchiveScheduler 47

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type AutoArchiveInput, type ProjectRepositoryContract, type ProjectTaskRef

(d) tests that import it (path, lines, cases):
- packages/services/test/autoArchiveScheduler.test.ts, 103, 5

(e) what it does to the world (calls):
- timers 1: setInterval 1

## packages/services/src/project/contract.ts

(a) 60 lines; ledger id 2139; Rust file crates/zc-services/src/project/contract.rs (skeleton)

(b) exports (kind name line):
- interface IProjectService 23
- constant IProjectService 60
- constant LEGACY_SINGLE_ROOT_PROJECT_PREFIX 11; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectDirectories 12; passed on from packages/services/src/project-storage/contract.ts
- type ProjectTask 12; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectTaskRef 12; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectTree 12; passed on from packages/services/src/project-storage/contract.ts
- interface SaveProjectInput 12; passed on from packages/services/src/project-storage/contract.ts
- interface VirtualProject 12; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectRoot 12; passed on from packages/services/src/project-storage/contract.ts

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: LEGACY_SINGLE_ROOT_PROJECT_PREFIX, type ProjectDirectories, type ProjectRoot, type ProjectTask, type ProjectTaskRef, type ProjectTree, type SaveProjectInput, type VirtualProject
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileEntry

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteProjectFirstSubscription.test.ts, 154, 1
- packages/desktop/test/windowProjectDirectoryAttachment.test.ts, 130, 3
- packages/services/src/project/contract.test.ts, 283, 10
- packages/services/test/remoteProjectIdentityPreparation.test.ts, 43, 2
- packages/ui/test/projectCreation.test.ts, 837, 30
- packages/ui/test/projectParityRoots.test.ts, 130, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/project/contract.example.ts

(a) 12 lines; ledger id 2138; Rust file crates/zc-services/src/project/contract_example.rs (skeleton)

(b) exports (kind name line):
- function projectExample 3

(c) leans on:
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project/legacy-single-root.ts

(a) 166 lines; ledger id 2141; Rust file crates/zc-services/src/project/legacy_single_root.rs (skeleton)

(b) exports (kind name line):
- function createLegacySingleRootProjectService 26

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: LEGACY_SINGLE_ROOT_PROJECT_PREFIX, type ProjectTask, type VirtualProject
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings, type FileEntry, type SystemInfo
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: remoteHostIdFromWorkspaceIdentity
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: posix, win32

(d) tests that import it (path, lines, cases):
- packages/services/src/project/legacy/contract.test.ts, 195, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/project/index.ts

(a) 330 lines; ledger id 2140; Rust file crates/zc-services/src/project/index.rs (skeleton)

(b) exports (kind name line):
- function createProjectService 75
- function bindRemoteProjectIdentities 281
- interface IProjectService 8; passed on from packages/services/src/project/contract.ts
- function createLegacySingleRootProjectService 9; passed on from packages/services/src/project/legacy-single-root.ts
- function createTaskAutoArchiveScheduler 10; passed on from packages/services/src/project/autoArchiveScheduler.ts
- function shouldRescanTaskAutoArchive 10; passed on from packages/services/src/project/autoArchiveScheduler.ts
- interface ProjectTree 14; passed on from packages/services/src/project-storage/contract.ts
- type ProjectTask 14; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectTaskRef 14; passed on from packages/services/src/project-storage/contract.ts
- interface VirtualProject 14; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectRoot 14; passed on from packages/services/src/project-storage/contract.ts
- interface SaveProjectInput 14; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectDirectories 14; passed on from packages/services/src/project-storage/contract.ts

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectDirectories, type ProjectRepositoryContract, type ProjectRoot, type ProjectTask, type ProjectTaskRef, type ProjectTree, type SaveProjectInput, type VirtualProject
- packages/services/src/project/autoArchiveScheduler.ts -> crates/zc-services/src/project/auto_archive_scheduler.rs [skeleton]: createTaskAutoArchiveScheduler, shouldRescanTaskAutoArchive
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: IProjectService, type IProjectService
- packages/services/src/project/legacy-single-root.ts -> crates/zc-services/src/project/legacy_single_root.rs [skeleton]: createLegacySingleRootProjectService
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileEntry
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, normalize

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteProjectFirstSubscription.test.ts, 154, 1
- packages/services/src/project/contract.test.ts, 283, 10
- packages/services/src/project/preparation-race/contract.test.ts, 82, 3
- packages/services/test/projectWorkspaceNavigation.test.ts, 126, 1
- packages/services/test/remoteProjectIdentityPreparation.test.ts, 43, 2

(e) what it does to the world (calls):
- file system 6: mkdir 2, stat 4
- clock 1: Date.now 1

## packages/services/src/project/module.ts

(a) 10 lines; ledger id 2142; Rust file crates/zc-services/src/project/module.rs (skeleton)

(b) exports (kind name line):
- constant projectModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
