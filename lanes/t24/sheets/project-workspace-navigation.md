# Port sheet: project-workspace-navigation (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 175 (service-order.tsv gives the node 175 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 4 skeleton files (crates/zc-services/src/project/contract.rs, crates/zc-services/src/project_catalog/index.rs, crates/zc-services/src/project_storage/contract.rs, crates/zc-services/src/remote_projects/contract.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 7.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/project-workspace-navigation/module.ts (file layer 0)
2. packages/services/src/project-workspace-navigation/contract.ts (file layer 2)
3. packages/services/src/project-workspace-navigation/contract.example.ts (file layer 3)
4. packages/services/src/project-workspace-navigation/index.ts (file layer 4)

## packages/services/src/project-workspace-navigation/contract.ts

(a) 35 lines; ledger id 2214; Rust file crates/zc-services/src/project_workspace_navigation/contract.rs (skeleton)

(b) exports (kind name line):
- interface ProjectNavigationRequest 5
- interface ProjectNavigationResult 12
- interface ProjectNavigationPort 17
- interface ProjectWorkspaceNavigation 33
- interface ProjectDirectories 4; passed on from packages/services/src/project-storage/contract.ts
- type WindowHostRemoteWorkspaceDescriptor 4; passed on from packages/shared/src/validation.ts

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type ProjectDirectories
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService, type RemoteProjectHost
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: type WindowHostRemoteWorkspaceDescriptor

(d) tests that import it (path, lines, cases):
- packages/services/src/project-workspace-navigation/contract.test.ts, 235, 6
- packages/services/test/projectWorkspaceNavigation.test.ts, 126, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-workspace-navigation/contract.example.ts

(a) 4 lines; ledger id 2213; Rust file crates/zc-services/src/project_workspace_navigation/contract_example.rs (skeleton)

(b) exports (kind name line):
- function openProjectExample 2

(c) leans on:
- packages/services/src/project-workspace-navigation/contract.ts -> crates/zc-services/src/project_workspace_navigation/contract.rs [skeleton]: type ProjectWorkspaceNavigation

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- database 1: .prepare 1

## packages/services/src/project-workspace-navigation/index.ts

(a) 129 lines; ledger id 2215; Rust file crates/zc-services/src/project_workspace_navigation/index.rs (skeleton)

(b) exports (kind name line):
- function createProjectWorkspaceNavigation 34
- interface ProjectNavigationRequest 8; passed on from packages/services/src/project-workspace-navigation/contract.ts
- interface ProjectNavigationResult 8; passed on from packages/services/src/project-workspace-navigation/contract.ts
- interface ProjectNavigationPort 8; passed on from packages/services/src/project-workspace-navigation/contract.ts

(c) leans on:
- packages/services/src/project-catalog/index.ts -> crates/zc-services/src/project_catalog/index.rs [skeleton]: readProjectCatalog
- packages/services/src/project-workspace-navigation/contract.ts -> crates/zc-services/src/project_workspace_navigation/contract.rs [skeleton]: type ProjectNavigationPort, type ProjectNavigationRequest, type ProjectNavigationResult, type ProjectWorkspaceNavigation
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: buildRemoteHostWorkspaceIdentity
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/src/project-workspace-navigation/contract.test.ts, 235, 6
- packages/services/test/projectWorkspaceNavigation.test.ts, 126, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-workspace-navigation/module.ts

(a) 7 lines; ledger id 2216; Rust file crates/zc-services/src/project_workspace_navigation/module.rs (skeleton)

(b) exports (kind name line):
- constant projectWorkspaceNavigationModule 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
