# Port sheet: project-storage (file layers 0 to 7)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 14, lines: 1363 (service-order.tsv gives the node 1363 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 9 skeleton files (crates/zc-services/src/node_require.rs, crates/zc-services/src/session/automation_repo.rs, crates/zc-services/src/session/off_peak_task_repo.rs, crates/zc-services/src/session/task_index_repo.rs, crates/zc-services/src/session/tasks_database/migrations.rs, crates/zc-services/src/session/tasks_database/prepared.rs, crates/zc-services/src/setting/setting_service.rs, crates/zc-services/src/zcode_agent/zcode_agent_process_manager.rs, crates/zc-services/src/zcode_agent/zcode_agent_spawn_cwd.rs); 1 outside modules with no replacement (vitest).
- Lines of files that wait on neither (through this directory's own files too): 1175.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/project-storage/contract.ts (file layer 0)
2. packages/services/src/project-storage/schema.ts (file layer 0)
3. packages/services/src/project-storage/module.ts (file layer 0)
4. packages/services/src/project-storage/legacy-tasks.ts (file layer 1)
5. packages/services/src/project-storage/default-workspace/migration.ts (file layer 1)
6. packages/services/src/project-storage/migration-order/migration.ts (file layer 1)
7. packages/services/src/project-storage/remote-policy.ts (file layer 1)
8. packages/services/src/project-storage/contract.example.ts (file layer 1)
9. packages/services/src/project-storage/migrate-projects.ts (file layer 2)
10. packages/services/src/project-storage/project-repository.ts (file layer 2)
11. packages/services/src/project-storage/index.ts (file layer 3)
12. packages/services/src/project-storage/test-fixture.ts (file layer 4)
13. packages/services/src/project-storage/startup.ts (file layer 5)
14. packages/services/src/project-storage/startup-entry.ts (file layer 7)

## packages/services/src/project-storage/contract.ts

(a) 112 lines; ledger id 2028; Rust file crates/zc-services/src/project_storage/contract.rs (skeleton)

(b) exports (kind name line):
- interface ProjectMigrationContext 5
- interface ProjectStorageContract 18
- interface ProjectRoot 25
- interface VirtualProject 30
- interface ProjectTaskRef 48
- type ProjectTask 53
- interface ProjectTree 59
- constant LEGACY_SINGLE_ROOT_PROJECT_PREFIX 67
- interface SaveProjectInput 68
- interface ProjectDirectories 78
- interface AutoArchiveInput 85
- interface ProjectRepositoryContract 89

(c) leans on:
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings
- packages/shared/src/sqlite-migrations/contract.ts -> crates/zc-shared/src/sqlite_migrations/contract.rs [ported]: type MigrationResult
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-background-connection.test.ts, 764, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-device-return.test.ts, 344, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-folder-create.test.ts, 299, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-folder.test.ts, 504, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-project-choice.test.ts, 328, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-existing-remote-project.test.ts, 477, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-project-device-selection.test.ts, 647, 2
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-virtual-project.test.ts, 1300, 11
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-web-remote-project-directory.test.ts, 322, 1
- packages/desktop/test/e2e/ui-shell/manual-review/pending/project-native-directory-picker.test.ts, 237, 1
- packages/services/src/project-catalog/contract.test.ts, 25, 1
- packages/services/src/project/contract.test.ts, 283, 10
- packages/services/src/project/preparation-race/contract.test.ts, 82, 3
- packages/services/test/autoArchiveScheduler.test.ts, 103, 5
- packages/services/test/botsProjectBinding.test.ts, 304, 8
- packages/ui/src/project-sidebar/activity/contract.test.ts, 56, 1
- packages/ui/src/project-sidebar/activity/refresh/contract.test.ts, 297, 6
- packages/ui/src/project-sidebar/contract.test.ts, 170, 5
- packages/ui/src/workspace-config-catalog/contract.test.ts, 116, 4
- packages/ui/src/workspace-config-catalog/targets/contract.test.ts, 92, 2
- packages/ui/test/archiveManagementEntry.test.ts, 143, 3
- packages/ui/test/automationProjectOptions.test.ts, 54, 2
- packages/ui/test/projectDirectoryProvider.test.ts, 98, 2
- packages/ui/test/projectEditorRoots.test.ts, 337, 10
- packages/ui/test/projectFirstSubmitVisibility.test.ts, 246, 7
- packages/ui/test/projectParityRoots.test.ts, 130, 5
- packages/ui/test/projectSessionMentionEntries.test.ts, 145, 5
- packages/ui/test/useGlobalTaskListRemoteSessionsIndex.test.ts, 1393, 9

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/contract.example.ts

(a) 13 lines; ledger id 2027; Rust file crates/zc-services/src/project_storage/contract_example.rs (skeleton)

(b) exports (kind name line):
- function exampleProjectStorage 7

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectStorageContract
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/default-workspace/migration.ts

(a) 30 lines; ledger id 2029; Rust file crates/zc-services/src/project_storage/default_workspace/migration.rs (skeleton)

(b) exports (kind name line):
- constant DEFAULT_WORKSPACE_CANDIDATES_SQL 6
- function migrateDefaultWorkspaceTasks 15

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectMigrationContext
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 3: .prepare 3
- clock 1: Date.now 1

## packages/services/src/project-storage/migration-order/migration.ts

(a) 41 lines; ledger id 2033; Rust file crates/zc-services/src/project_storage/migration_order/migration.rs (skeleton)

(b) exports (kind name line):
- constant INITIAL_WORKSPACE_ORDER_SQL 4
- function migrateInitialWorkspaceOrder 8

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectMigrationContext
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 3: .prepare 3

## packages/services/src/project-storage/module.ts

(a) 10 lines; ledger id 2034; Rust file crates/zc-services/src/project_storage/module.rs (skeleton)

(b) exports (kind name line):
- constant projectStorageModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/remote-policy.ts

(a) 30 lines; ledger id 2036; Rust file crates/zc-services/src/project_storage/remote_policy.rs (skeleton)

(b) exports (kind name line):
- function assertRemoteProjectRoots 4
- function assertRemoteTaskDirectories 16

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type VirtualProject

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/schema.ts

(a) 87 lines; ledger id 2037; Rust file crates/zc-services/src/project_storage/schema.rs (skeleton)

(b) exports (kind name line):
- constant PROJECT_SCHEMA_SQL 3
- constant TASK_PROJECT_COLUMNS 23
- constant PROJECT_MIGRATION_TABLES 38
- function tableExists 52
- function addProjectSchema 72

(c) leans on:
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/project-storage/contract.test.ts, 286, 9

(e) what it does to the world (calls):
- database 2: .prepare 2

## packages/services/src/project-storage/legacy-tasks.ts

(a) 147 lines; ledger id 2031; Rust file crates/zc-services/src/project_storage/legacy_tasks.rs (skeleton)

(b) exports (kind name line):
- constant HANDOFF_DELETE 9
- constant HANDOFF_TITLE 10
- constant HANDOFF_ORPHAN 11
- constant OWNERSHIP_DECIDED 12
- function hostForWorkspace 14
- function ensureHost 22
- function uniqueRootProject 32
- function initializeLegacyTaskIdentity 44
- function reconcileLegacy 109
- function admitTaskIdentity 131

(c) leans on:
- packages/services/src/project-storage/schema.ts -> crates/zc-services/src/project_storage/schema.rs [skeleton]: tableExists
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: parseRemoteWorkspaceIdentity, remoteHostIdFromWorkspaceIdentity
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/project-storage/default-workspace/contract.test.ts, 85, 2

(e) what it does to the world (calls):
- database 7: .prepare 7

## packages/services/src/project-storage/migrate-projects.ts

(a) 214 lines; ledger id 2032; Rust file crates/zc-services/src/project_storage/migrate_projects.rs (skeleton)

(b) exports (kind name line):
- function migrateProjects 93

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectMigrationContext
- packages/services/src/project-storage/legacy-tasks.ts -> crates/zc-services/src/project_storage/legacy_tasks.rs [skeleton]: OWNERSHIP_DECIDED, ensureHost, hostForWorkspace, initializeLegacyTaskIdentity, uniqueRootProject
- packages/services/src/project-storage/schema.ts -> crates/zc-services/src/project_storage/schema.rs [skeleton]: addProjectSchema, tableExists
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteWorkspaceIdentity, buildServerRemoteWorkspaceIdentity
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: posix, win32
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- packages/services/src/project-storage/default-workspace/contract.test.ts, 85, 2
- packages/services/src/project-storage/migration-order/contract.test.ts, 193, 4

(e) what it does to the world (calls):
- database 15: .prepare 15
- clock 1: Date.now 1

## packages/services/src/project-storage/project-repository.ts

(a) 420 lines; ledger id 2035; Rust file crates/zc-services/src/project_storage/project_repository.rs (skeleton)

(b) exports (kind name line):
- class ProjectRepository 154; public methods: archiveInactive, constructor, deleteProject, initializeProjectRoot, moveTask, readTree, reorderProjects, reserveCreatedTask, resolveSessionDirectories, saveProject

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type AutoArchiveInput, type ProjectDirectories, type ProjectRepositoryContract, type ProjectTask, type ProjectTaskRef, type ProjectTree, type SaveProjectInput, type VirtualProject
- packages/services/src/project-storage/legacy-tasks.ts -> crates/zc-services/src/project_storage/legacy_tasks.rs [skeleton]: OWNERSHIP_DECIDED, ensureHost
- packages/services/src/project-storage/remote-policy.ts -> crates/zc-services/src/project_storage/remote_policy.rs [skeleton]: assertRemoteProjectRoots, assertRemoteTaskDirectories
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: isRemoteWorkspaceIdentity
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: generateTraceId
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 18: .prepare 18
- clock 4: Date.now 4

## packages/services/src/project-storage/index.ts

(a) 71 lines; ledger id 2030; Rust file crates/zc-services/src/project_storage/index.rs (skeleton)

(b) exports (kind name line):
- constant projectStorage 24
- interface ProjectMigrationContext 20; passed on from packages/services/src/project-storage/contract.ts
- interface ProjectStorageContract 20; passed on from packages/services/src/project-storage/contract.ts

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectMigrationContext, type ProjectStorageContract
- packages/services/src/project-storage/default-workspace/migration.ts -> crates/zc-services/src/project_storage/default_workspace/migration.rs [skeleton]: DEFAULT_WORKSPACE_CANDIDATES_SQL, migrateDefaultWorkspaceTasks
- packages/services/src/project-storage/legacy-tasks.ts -> crates/zc-services/src/project_storage/legacy_tasks.rs [skeleton]: admitTaskIdentity, reconcileLegacy
- packages/services/src/project-storage/migrate-projects.ts -> crates/zc-services/src/project_storage/migrate_projects.rs [skeleton]: migrateProjects
- packages/services/src/project-storage/migration-order/migration.ts -> crates/zc-services/src/project_storage/migration_order/migration.rs [skeleton]: INITIAL_WORKSPACE_ORDER_SQL, migrateInitialWorkspaceOrder
- packages/services/src/project-storage/project-repository.ts -> crates/zc-services/src/project_storage/project_repository.rs [skeleton]: ProjectRepository
- packages/services/src/project-storage/schema.ts -> crates/zc-services/src/project_storage/schema.rs [skeleton]: PROJECT_MIGRATION_TABLES, PROJECT_SCHEMA_SQL, TASK_PROJECT_COLUMNS
- packages/shared/src/sqlite-migrations/index.ts -> crates/zc-shared/src/sqlite_migrations/index.rs [ported]: sqliteMigrations

(d) tests that import it (path, lines, cases):
- packages/services/src/remote-projects/contract.test.ts, 298, 15
- packages/services/src/remote-projects/legacy/contract.test.ts, 79, 2
- packages/services/src/remote-projects/url/contract.test.ts, 106, 2
- packages/services/src/remote-projects/workspace-settings/contract.test.ts, 121, 2
- packages/services/test/remoteProjectConnectionState.test.ts, 46, 1
- packages/services/test/taskIndexRepoUnreadCompareAndClear.test.ts, 293, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/startup.ts

(a) 126 lines; ledger id 2039; Rust file crates/zc-services/src/project_storage/startup.rs (skeleton)

(b) exports (kind name line):
- type TasksStoragePhase 19
- function prepareTasksIndexStorage 29

(c) leans on:
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/session/automationRepo.ts -> crates/zc-services/src/session/automation_repo.rs [skeleton]: AutomationRepo
- packages/services/src/session/offPeakTaskRepo.ts -> crates/zc-services/src/session/off_peak_task_repo.rs [skeleton]: OffPeakTaskRepo
- packages/services/src/session/taskIndexRepo.ts -> crates/zc-services/src/session/task_index_repo.rs [skeleton]: TaskIndexRepo
- packages/services/src/session/tasksDatabase/migrations.ts -> crates/zc-services/src/session/tasks_database/migrations.rs [skeleton]: inspectTasksMigrationKind, runTasksDatabaseMigrations
- packages/services/src/session/tasksDatabase/prepared.ts -> crates/zc-services/src/session/tasks_database/prepared.rs [skeleton]: markTasksStorageMigrated, markTasksStoragePrepared
- packages/shared/src/database-startup.ts -> crates/zc-shared/src/database_startup.rs [ported]: type DatabaseMigrationFacts
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/test/tasksStartupPreparation.test.ts, 219, 8

(e) what it does to the world (calls):
- file system 1: mkdir 1
- timers 1: setTimeout 1
- clock 2: Date.now 2

## packages/services/src/project-storage/startup-entry.ts

(a) 7 lines; ledger id 2038; Rust file crates/zc-services/src/project_storage/startup_entry.rs (skeleton)

(b) exports (kind name line):
- function prepareTasksIndexStorage 1; passed on from packages/services/src/project-storage/startup.ts
- function markTasksStoragePrepared 2; passed on from packages/services/src/session/tasksDatabase/prepared.ts
- function getTasksIndexDatabasePath 3; passed on from packages/services/src/paths.ts
- function resolveDefaultZCodeAgentCommand 4; passed on from packages/services/src/zcode-agent/zcodeAgentProcessManager.ts
- function resolveZCodeAgentSpawnCwd 5; passed on from packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts
- function createSettingService 7; passed on from packages/services/src/setting/settingService.ts

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getTasksIndexDatabasePath
- packages/services/src/project-storage/startup.ts -> crates/zc-services/src/project_storage/startup.rs [skeleton]: prepareTasksIndexStorage
- packages/services/src/session/tasksDatabase/prepared.ts -> crates/zc-services/src/session/tasks_database/prepared.rs [skeleton]: markTasksStoragePrepared
- packages/services/src/setting/settingService.ts -> crates/zc-services/src/setting/setting_service.rs [skeleton]: createSettingService
- packages/services/src/zcode-agent/zcodeAgentProcessManager.ts -> crates/zc-services/src/zcode_agent/zcode_agent_process_manager.rs [skeleton]: resolveDefaultZCodeAgentCommand
- packages/services/src/zcode-agent/zcodeAgentSpawnCwd.ts -> crates/zc-services/src/zcode_agent/zcode_agent_spawn_cwd.rs [skeleton]: resolveZCodeAgentSpawnCwd

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-storage/test-fixture.ts

(a) 55 lines; ledger id 2040; Rust file crates/zc-services/src/project_storage/test_fixture.rs (skeleton)

(b) exports (kind name line):
- constant port 8
- function fixture 16

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectStorageContract
- packages/services/src/project-storage/index.ts -> crates/zc-services/src/project_storage/index.rs [skeleton]: projectStorage
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdtemp, rm
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: tmpdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside node:sqlite [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync
- outside vitest [NONE FOUND]: afterEach

(d) tests that import it (path, lines, cases):
- packages/services/src/project-storage/contract.test.ts, 286, 9
- packages/services/src/project-storage/default-workspace/contract.test.ts, 85, 2
- packages/services/src/project-storage/downgrade/contract.test.ts, 136, 6
- packages/services/src/project-storage/legacy-provider/contract.test.ts, 70, 1
- packages/services/src/project-storage/migration-order/contract.test.ts, 193, 4
- packages/services/src/project-storage/project-order/contract.test.ts, 65, 2
- packages/services/src/project-storage/remote-single-root/contract.test.ts, 76, 3
- packages/services/src/project-storage/repository/contract.test.ts, 298, 11
- packages/services/src/project-storage/shared-owner/contract.test.ts, 41, 2
- packages/services/test/zcodeAgentService.v4.test.ts, 2328, 41

(e) what it does to the world (calls):
- file system 2: mkdtemp 1, rm 1
- database 2: .prepare 1, DatabaseSync 1
- environment 1: tmpdir 1
