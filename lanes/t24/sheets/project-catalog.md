# Port sheet: project-catalog (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 88 (service-order.tsv gives the node 88 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 3 skeleton files (crates/zc-services/src/project/contract.rs, crates/zc-services/src/project_storage/contract.rs, crates/zc-services/src/remote_projects/contract.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 14.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/project-catalog/selection-id.ts (file layer 0)
2. packages/services/src/project-catalog/module.ts (file layer 0)
3. packages/services/src/project-catalog/contract.ts (file layer 2)
4. packages/services/src/project-catalog/index.ts (file layer 3)
5. packages/services/src/project-catalog/contract.example.ts (file layer 4)

## packages/services/src/project-catalog/contract.ts

(a) 14 lines; ledger id 2167; Rust file crates/zc-services/src/project_catalog/contract.rs (skeleton)

(b) exports (kind name line):
- interface ProjectCatalogPort 7
- interface ProjectCatalogSnapshot 11
- interface VirtualProject 6; passed on from packages/services/src/project-storage/contract.ts
- interface RemoteProjectDirectory 6; passed on from packages/services/src/remote-projects/contract.ts

(c) leans on:
- packages/services/src/project-storage/contract.ts -> crates/zc-services/src/project_storage/contract.rs [skeleton]: type VirtualProject
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService, type RemoteProjectDirectory

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-catalog/module.ts

(a) 10 lines; ledger id 2169; Rust file crates/zc-services/src/project_catalog/module.rs (skeleton)

(b) exports (kind name line):
- constant projectCatalogModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-catalog/selection-id.ts

(a) 4 lines; ledger id 2170; Rust file crates/zc-services/src/project_catalog/selection_id.rs (skeleton)

(b) exports (kind name line):
- function projectSelectionId 2

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/src/project-catalog/contract.test.ts, 25, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-catalog/index.ts

(a) 55 lines; ledger id 2168; Rust file crates/zc-services/src/project_catalog/index.rs (skeleton)

(b) exports (kind name line):
- function readProjectCatalog 5
- interface ProjectCatalogPort 2; passed on from packages/services/src/project-catalog/contract.ts
- interface ProjectCatalogSnapshot 2; passed on from packages/services/src/project-catalog/contract.ts
- function projectSelectionId 3; passed on from packages/services/src/project-catalog/selection-id.ts

(c) leans on:
- packages/services/src/project-catalog/contract.ts -> crates/zc-services/src/project_catalog/contract.rs [skeleton]: type ProjectCatalogPort, type ProjectCatalogSnapshot
- packages/services/src/project-catalog/selection-id.ts -> crates/zc-services/src/project_catalog/selection_id.rs [skeleton]: projectSelectionId

(d) tests that import it (path, lines, cases):
- packages/services/src/project-catalog/contract.test.ts, 25, 1
- packages/ui/src/workspace-config-catalog/contract.test.ts, 116, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/project-catalog/contract.example.ts

(a) 5 lines; ledger id 2166; Rust file crates/zc-services/src/project_catalog/contract_example.rs (skeleton)

(b) exports (kind name line):
- function example 3

(c) leans on:
- packages/services/src/project-catalog/contract.ts -> crates/zc-services/src/project_catalog/contract.rs [skeleton]: type ProjectCatalogPort
- packages/services/src/project-catalog/index.ts -> crates/zc-services/src/project_catalog/index.rs [skeleton]: readProjectCatalog

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
