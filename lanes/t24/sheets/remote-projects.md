# Port sheet: remote-projects (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 7, lines: 746 (service-order.tsv gives the node 746 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/project_storage/contract.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 57.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/remote-projects/validation.ts (file layer 0)
2. packages/services/src/remote-projects/module.ts (file layer 0)
3. packages/services/src/remote-projects/contract.ts (file layer 1)
4. packages/services/src/remote-projects/connection-membership.ts (file layer 2)
5. packages/services/src/remote-projects/workspace-settings.ts (file layer 2)
6. packages/services/src/remote-projects/contract.example.ts (file layer 2)
7. packages/services/src/remote-projects/index.ts (file layer 3)

## packages/services/src/remote-projects/contract.ts

(a) 73 lines; ledger id 2145; Rust file crates/zc-services/src/remote_projects/contract.rs (skeleton)

(b) exports (kind name line):
- interface RemoteProjectHost 6
- interface RemoteProjectCache 20
- interface RemoteProjectEntry 25
- interface RemoteProjectDirectory 36
- interface IRemoteProjectService 41
- constant IRemoteProjectService 71

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectRoot
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type RemoteTargetSnapshot, type RemoteWorkspaceSessionEntry

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-background-connection.test.ts, 764, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-device-return.test.ts, 344, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-folder-create.test.ts, 299, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-folder.test.ts, 504, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-chat-remote-project-choice.test.ts, 328, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-existing-remote-project.test.ts, 477, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-project-device-selection.test.ts, 647, 2
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-project-settings-return.test.ts, 237, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-remote-device-cards.test.ts, 250, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-remote-project-handoff.test.ts, 166, 1
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-settings-connection-completion.test.ts, 662, 3
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-web-remote-project-directory.test.ts, 322, 1
- packages/desktop/test/windowProjectDirectoryAttachment.test.ts, 130, 3
- packages/services/src/remote-projects/contract.test.ts, 298, 15
- packages/services/src/remote-projects/url/contract.test.ts, 106, 2
- packages/services/src/remote-projects/workspace-settings/contract.test.ts, 121, 2
- packages/services/test/remoteProjectConnectionMembership.test.ts, 64, 3
- packages/ui/src/project-sidebar/activity/refresh/contract.test.ts, 297, 6
- packages/ui/src/workspace-config-catalog/contract.test.ts, 116, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/connection-membership.ts

(a) 103 lines; ledger id 2143; Rust file crates/zc-services/src/remote_projects/connection_membership.rs (skeleton)

(b) exports (kind name line):
- function remoteProjectHostIdForTarget 11
- function remoteProjectHostIdForProfile 23
- function prepareRemoteServerConnection 28
- function createRemoteProjectConnectionAdmission 80

(c) leans on:
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteWorkspaceIdentity, buildServerRemoteWorkspaceIdentity, remoteHostIdFromWorkspaceIdentity
- packages/shared/src/remoteTarget.ts -> crates/zc-shared/src/remote_target.rs [ported]: stripRemoteTargetSecrets, type RemoteTarget
- packages/shared/src/source-server/contracts.ts -> crates/zc-shared/src/source_server/contracts.rs [ported]: type ConnectionProfile

(d) tests that import it (path, lines, cases):
- packages/services/test/remoteProjectConnectionMembership.test.ts, 64, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/contract.example.ts

(a) 12 lines; ledger id 2144; Rust file crates/zc-services/src/remote_projects/contract_example.rs (skeleton)

(b) exports (kind name line):
- function refreshAddedProject 3

(c) leans on:
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService, type RemoteProjectCache

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/module.ts

(a) 10 lines; ledger id 2147; Rust file crates/zc-services/src/remote_projects/module.rs (skeleton)

(b) exports (kind name line):
- constant remoteProjectsModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/validation.ts

(a) 47 lines; ledger id 2148; Rust file crates/zc-services/src/remote_projects/validation.rs (skeleton)

(b) exports (kind name line):
- constant text 4
- constant targetSchema 5
- constant rootSchema 36
- constant cacheSchema 39

(c) leans on:
- packages/shared/src/remoteAssetInstallMode.ts -> crates/zc-shared/src/remote_asset_install_mode.rs [ported]: REMOTE_ASSET_INSTALL_MODES
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/workspace-settings.ts

(a) 121 lines; ledger id 2149; Rust file crates/zc-services/src/remote_projects/workspace_settings/workspace_settings.rs (skeleton)

(b) exports (kind name line):
- function projectWorkspaceSettings 19

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type VirtualProject
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type RemoteProjectDirectory, type RemoteProjectHost
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings, type PersistedWorkspaceSessionEntry
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteHostWorkspaceIdentity, buildRemoteWorkspaceIdentity, parseRemoteWorkspaceIdentity, remoteHostIdFromWorkspaceIdentity

(d) tests that import it (path, lines, cases):
- packages/services/src/remote-projects/workspace-settings/contract.test.ts, 121, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/remote-projects/index.ts

(a) 380 lines; ledger id 2146; Rust file crates/zc-services/src/remote_projects/index.rs (skeleton)

(b) exports (kind name line):
- function readRemoteProjectDirectory 64
- function createRemoteProjectService 93
- interface IRemoteProjectService 16; passed on from packages/services/src/remote-projects/contract.ts
- function projectWorkspaceSettings 17; passed on from packages/services/src/remote-projects/workspace-settings.ts
- function createRemoteProjectConnectionAdmission 18; passed on from packages/services/src/remote-projects/connection-membership.ts
- function remoteProjectHostIdForProfile 18; passed on from packages/services/src/remote-projects/connection-membership.ts
- function remoteProjectHostIdForTarget 18; passed on from packages/services/src/remote-projects/connection-membership.ts
- function prepareRemoteServerConnection 18; passed on from packages/services/src/remote-projects/connection-membership.ts

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: LEGACY_SINGLE_ROOT_PROJECT_PREFIX
- packages/services/src/remote-projects/connection-membership.ts -> crates/zc-services/src/remote_projects/connection_membership.rs [skeleton]: createRemoteProjectConnectionAdmission, prepareRemoteServerConnection, remoteProjectHostIdForProfile, remoteProjectHostIdForTarget
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: IRemoteProjectService, type IRemoteProjectService, type RemoteProjectDirectory, type RemoteProjectEntry, type RemoteProjectHost
- packages/services/src/remote-projects/validation.ts -> crates/zc-services/src/remote_projects/validation.rs [skeleton]: cacheSchema, rootSchema, targetSchema, text
- packages/services/src/remote-projects/workspace-settings.ts -> crates/zc-services/src/remote_projects/workspace_settings/workspace_settings.rs [skeleton]: projectWorkspaceSettings
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type RemoteTargetSnapshot
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteHostWorkspaceIdentity, parseRemoteWorkspaceIdentity
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:sqlite (types only) [PARTLY crates/zc-shared/src/sqlite_migrations/contract.rs]: DatabaseSync
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-rpn-project-navigation.test.ts, 314, 1
- packages/services/src/remote-projects/contract.test.ts, 298, 15
- packages/services/src/remote-projects/legacy/contract.test.ts, 79, 2
- packages/services/src/remote-projects/url/contract.test.ts, 106, 2
- packages/services/src/remote-projects/workspace-settings/contract.test.ts, 121, 2
- packages/services/test/remoteProjectConnectionState.test.ts, 46, 1

(e) what it does to the world (calls):
- database 27: .prepare 27
- clock 1: Date.now 1
