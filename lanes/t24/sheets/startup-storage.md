# Port sheet: startup-storage (file layers 0 to 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 71 (service-order.tsv gives the node 71 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 0 skeleton files; 1 outside modules with no replacement (node:util).
- Lines of files that wait on neither (through this directory's own files too): 34.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/startup-storage/contract.ts (file layer 0)
2. packages/services/src/startup-storage/module.ts (file layer 0)
3. packages/services/src/startup-storage/index.ts (file layer 1)
4. packages/services/src/startup-storage/contract.example.ts (file layer 1)

## packages/services/src/startup-storage/contract.ts

(a) 16 lines; ledger id 1829; Rust file crates/zc-services/src/startup_storage/contract.rs (skeleton)

(b) exports (kind name line):
- interface AgentStorageMigrationInput 3
- interface StartupStorageContract 13

(c) leans on:
- packages/shared/src/sqlite-migrations/contract.ts -> crates/zc-shared/src/sqlite_migrations/contract.rs [ported]: type MigrationResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/startup-storage/contract.example.ts

(a) 8 lines; ledger id 1828; Rust file crates/zc-services/src/startup_storage/contract_example.rs (skeleton)

(b) exports (kind name line):
- function exampleStartupStorage 2

(c) leans on:
- packages/services/src/startup-storage/contract.ts -> crates/zc-services/src/startup_storage/contract.rs [skeleton]: type AgentStorageMigrationInput, type StartupStorageContract

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/startup-storage/index.ts

(a) 37 lines; ledger id 1830; Rust file crates/zc-services/src/startup_storage/index.rs (skeleton)

(b) exports (kind name line):
- constant startupStorage 11
- interface StartupStorageContract 8; passed on from packages/services/src/startup-storage/contract.ts
- interface AgentStorageMigrationInput 8; passed on from packages/services/src/startup-storage/contract.ts

(c) leans on:
- packages/services/src/startup-storage/contract.ts -> crates/zc-services/src/startup_storage/contract.rs [skeleton]: type AgentStorageMigrationInput, type StartupStorageContract
- packages/shared/src/sqlite-migrations/contract.ts -> crates/zc-shared/src/sqlite_migrations/contract.rs [ported]: STORAGE_MIGRATION_COMMAND, storageMigrationReportSchema
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: execFile
- outside node:util [NONE FOUND]: promisify

(d) tests that import it (path, lines, cases):
- packages/services/src/startup-storage/contract.test.ts, 52, 3

(e) what it does to the world (calls):
- environment 1: process.env 1

## packages/services/src/startup-storage/module.ts

(a) 10 lines; ledger id 1831; Rust file crates/zc-services/src/startup_storage/module.rs (skeleton)

(b) exports (kind name line):
- constant startupStorageModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
