# Port sheet: memory (file layers 1 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 513 (service-order.tsv gives the node 513 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/memory/memory.ts (file layer 1)
2. packages/services/src/memory/projectMemoryStableRead.ts (file layer 2)
3. packages/services/src/memory/memoryService.ts (file layer 3)
4. packages/services/src/memory/index.ts (file layer 4)

## packages/services/src/memory/memory.ts

(a) 65 lines; ledger id 1863; Rust file crates/zc-services/src/memory/memory.rs (skeleton)

(b) exports (kind name line):
- constant PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE 5
- constant PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE 7
- interface ProjectMemoryFileSummary 9
- interface ProjectMemoryWorkspaceSummary 18
- interface IMemoryService 25
- constant IMemoryService 65

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/memory.ts -> crates/zc-shared/src/memory.rs [ported]: type Memory, type MemoryConfig

(d) tests that import it (path, lines, cases):
- packages/services/test/memoryService.test.ts, 388, 15
- packages/ui/test/memorySettingsSection.test.ts, 281, 8

(e) what it does to the world (calls):
- none counted

## packages/services/src/memory/projectMemoryStableRead.ts

(a) 97 lines; ledger id 1865; Rust file crates/zc-services/src/memory/project_memory_stable_read.rs (skeleton)

(b) exports (kind name line):
- function readProjectMemoryFileFromStableHandle 10

(c) leans on:
- packages/services/src/memory/memory.ts -> crates/zc-services/src/memory/memory.rs [skeleton]: PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE, PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: BigIntStats, constants
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: FileHandle, lstat, open

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 3: lstat 2, open 1

## packages/services/src/memory/memoryService.ts

(a) 344 lines; ledger id 1864; Rust file crates/zc-services/src/memory/memory_service.rs (skeleton)

(b) exports (kind name line):
- function createMemoryService 134

(c) leans on:
- packages/services/src/memory/memory.ts -> crates/zc-services/src/memory/memory.rs [skeleton]: type IMemoryService, type ProjectMemoryFileSummary, type ProjectMemoryWorkspaceSummary
- packages/services/src/memory/projectMemoryStableRead.ts -> crates/zc-services/src/memory/project_memory_stable_read.rs [skeleton]: readProjectMemoryFileFromStableHandle
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getZCodeDataRootDir
- packages/shared/src/memory.ts -> crates/zc-shared/src/memory.rs [ported]: type Memory, type MemoryConfig
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, mkdir, readFile, readdir, realpath, writeFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, isAbsolute, join, relative, sep

(d) tests that import it (path, lines, cases):
- packages/services/test/memoryService.test.ts, 388, 15

(e) what it does to the world (calls):
- file system 14: lstat 4, mkdir 2, readFile 1, readdir 3, realpath 2, writeFile 2
- environment 3: homedir 1, process.env 2

## packages/services/src/memory/index.ts

(a) 7 lines; ledger id 1862; Rust file crates/zc-services/src/memory/index.rs (skeleton)

(b) exports (kind name line):
- interface IMemoryService 1; passed on from packages/services/src/memory/memory.ts
- constant PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE 1; passed on from packages/services/src/memory/memory.ts
- constant PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE 1; passed on from packages/services/src/memory/memory.ts
- interface ProjectMemoryFileSummary 6; passed on from packages/services/src/memory/memory.ts
- interface ProjectMemoryWorkspaceSummary 6; passed on from packages/services/src/memory/memory.ts
- function createMemoryService 7; passed on from packages/services/src/memory/memoryService.ts

(c) leans on:
- packages/services/src/memory/memory.ts -> crates/zc-services/src/memory/memory.rs [skeleton]: IMemoryService, PROJECT_MEMORY_FILE_CHANGED_ERROR_CODE, PROJECT_MEMORY_PREVIEW_LIMIT_EXCEEDED_ERROR_CODE, type ProjectMemoryFileSummary, type ProjectMemoryWorkspaceSummary
- packages/services/src/memory/memoryService.ts -> crates/zc-services/src/memory/memory_service.rs [skeleton]: createMemoryService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
