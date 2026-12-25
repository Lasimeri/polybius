# Port sheet: task-groups (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 6, lines: 542 (service-order.tsv gives the node 542 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 20.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/task-groups/migration-v6.ts (file layer 0)
2. packages/services/src/task-groups/module.ts (file layer 0)
3. packages/services/src/task-groups/contract.ts (file layer 1)
4. packages/services/src/task-groups/repository.ts (file layer 2)
5. packages/services/src/task-groups/contract.example.ts (file layer 2)
6. packages/services/src/task-groups/index.ts (file layer 3)

## packages/services/src/task-groups/contract.ts

(a) 50 lines; ledger id 1888; Rust file crates/zc-services/src/task_groups/contract.rs (skeleton)

(b) exports (kind name line):
- type TaskGroupColor 4
- interface TaskGroup 5
- interface GroupTaskRef 12
- type GroupNode 18
- interface TaskGroupStructure 19
- interface MoveGroupNode 24
- type GroupTaskFact 31
- interface ITaskGroupService 37
- constant ITaskGroupService 48

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-folder.test.ts, 504, 1
- packages/services/src/task-groups/contract.test.ts, 200, 11

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-groups/contract.example.ts

(a) 4 lines; ledger id 1887; Rust file crates/zc-services/src/task_groups/contract_example.rs (skeleton)

(b) exports (kind name line):
- function createGroupExample 2

(c) leans on:
- packages/services/src/task-groups/contract.ts -> crates/zc-services/src/task_groups/contract.rs [skeleton]: type ITaskGroupService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-groups/migration-v6.ts

(a) 10 lines; ledger id 1890; Rust file crates/zc-services/src/task_groups/migration_v6.rs (skeleton)

(b) exports (kind name line):
- constant TASK_GROUP_ADMISSIONS_SQL 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/controllerRemoteIdentityMigration.test.ts, 151, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-groups/module.ts

(a) 10 lines; ledger id 1891; Rust file crates/zc-services/src/task_groups/module.rs (skeleton)

(b) exports (kind name line):
- constant taskGroupsModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-groups/repository.ts

(a) 336 lines; ledger id 1892; Rust file crates/zc-services/src/task_groups/repository.rs (skeleton)

(b) exports (kind name line):
- function groupTaskKey 20
- class TaskGroupRepository 35; public methods: admit, constructor, move, read, save, ungroup

(c) leans on:
- packages/services/src/task-groups/contract.ts -> crates/zc-services/src/task_groups/contract.rs [skeleton]: type GroupNode, type GroupTaskFact, type GroupTaskRef, type ITaskGroupService, type MoveGroupNode, type TaskGroup, type TaskGroupStructure
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: CRON_DEFAULT_GROUP_ID, OFF_PEAK_DEFAULT_GROUP_ID
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/task-groups/contract.test.ts, 200, 11
- packages/services/test/taskIndexRepoOffPeakMarker.test.ts, 204, 6

(e) what it does to the world (calls):
- database 28: .prepare 24, .transaction 4
- clock 1: Date.now 1

## packages/services/src/task-groups/index.ts

(a) 132 lines; ledger id 1889; Rust file crates/zc-services/src/task_groups/index.rs (skeleton)

(b) exports (kind name line):
- function createTaskGroupService 35
- class TaskGroupRepository 6; passed on from packages/services/src/task-groups/repository.ts
- function groupTaskKey 6; passed on from packages/services/src/task-groups/repository.ts
- interface ITaskGroupService 7; passed on from packages/services/src/task-groups/contract.ts
- interface TaskGroup 8; passed on from packages/services/src/task-groups/contract.ts
- type TaskGroupColor 8; passed on from packages/services/src/task-groups/contract.ts
- interface TaskGroupStructure 8; passed on from packages/services/src/task-groups/contract.ts
- interface GroupTaskRef 8; passed on from packages/services/src/task-groups/contract.ts
- type GroupNode 8; passed on from packages/services/src/task-groups/contract.ts
- interface MoveGroupNode 8; passed on from packages/services/src/task-groups/contract.ts
- type GroupTaskFact 8; passed on from packages/services/src/task-groups/contract.ts

(c) leans on:
- packages/services/src/task-groups/contract.ts -> crates/zc-services/src/task_groups/contract.rs [skeleton]: ITaskGroupService, type GroupNode, type GroupTaskFact, type GroupTaskRef, type ITaskGroupService, type MoveGroupNode, type TaskGroup, type TaskGroupColor, type TaskGroupStructure
- packages/services/src/task-groups/repository.ts -> crates/zc-services/src/task_groups/repository.rs [skeleton]: TaskGroupRepository, groupTaskKey
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: remoteHostIdFromWorkspaceIdentity
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/task-groups/contract.test.ts, 200, 11

(e) what it does to the world (calls):
- database 2: .prepare 2
