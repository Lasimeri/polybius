# Port sheet: gen-ui (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 9, lines: 380 (service-order.tsv gives the node 380 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/fs/atomic_file_utils.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 91.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/gen-ui/adapters/files.ts (file layer 0)
2. packages/services/src/gen-ui/app/ports.ts (file layer 0)
3. packages/services/src/gen-ui/module.ts (file layer 0)
4. packages/services/src/gen-ui/contract.ts (file layer 1)
5. packages/services/src/gen-ui/adapters/stateStorage.ts (file layer 2)
6. packages/services/src/gen-ui/contract.example.ts (file layer 2)
7. packages/services/src/gen-ui/index.ts (file layer 2)
8. packages/services/src/gen-ui/adapters/service.ts (file layer 3)
9. packages/services/src/gen-ui/node.ts (file layer 4)

## packages/services/src/gen-ui/adapters/files.ts

(a) 70 lines; ledger id 1918; Rust file crates/zc-services/src/gen_ui/adapters/files.rs (skeleton)

(b) exports (kind name line):
- function assertGenUiFragment 11
- function readGenUiDocument 17

(c) leans on:
- packages/shared/src/gen-ui/contract.ts -> crates/zc-shared/src/gen_ui/contract.rs [ported]: GEN_UI_HTML_MAX_BYTES, genUiStateTargetSchema, type GenUiDocument, type GenUiStateTarget
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: constants
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, open, realpath
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, normalize, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- packages/services/src/gen-ui/adapters/files.test.ts, 109, 6

(e) what it does to the world (calls):
- file system 5: lstat 2, open 1, realpath 2

## packages/services/src/gen-ui/app/ports.ts

(a) 15 lines; ledger id 1921; Rust file crates/zc-services/src/gen_ui/app/ports.rs (skeleton)

(b) exports (kind name line):
- interface GenUiStateStorage 9

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/shared/src/gen-ui/contract.ts -> crates/zc-shared/src/gen_ui/contract.rs [ported]: type GenUiScope, type GenUiStateChange, type GenUiStateEntry, type GenUiStateTarget, type GenUiWidgetState

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/adapters/stateStorage.ts

(a) 178 lines; ledger id 1920; Rust file crates/zc-services/src/gen_ui/adapters/state_storage.rs (skeleton)

(b) exports (kind name line):
- function createGenUiStateStorage 30

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/fs/atomicFileUtils.ts -> crates/zc-services/src/fs/atomic_file_utils.rs [skeleton]: atomicWriteText
- packages/services/src/gen-ui/app/ports.ts -> crates/zc-services/src/gen_ui/app/ports.rs [skeleton]: type GenUiStateStorage
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/shared/src/gen-ui/contract.ts -> crates/zc-shared/src/gen_ui/contract.rs [ported]: GEN_UI_STATE_MAX_ENTRIES, buildGenUiScopeKey, genUiScopeSchema, genUiStateTargetSchema, genUiWidgetStateSchema, type GenUiScope, type GenUiStateChange, type GenUiStateTarget
- packages/shared/src/node/atomicFileLock.ts -> crates/zc-shared/src/node/atomic_file_lock.rs [ported]: acquireFileLock
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: FSWatcher, watch
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, readdir, rm, stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/src/gen-ui/adapters/stateStorage.test.ts, 77, 3
- packages/services/src/gen-ui/adapters/stateStorageNotifications.test.ts, 101, 1

(e) what it does to the world (calls):
- file system 6: mkdir 1, readFile 1, readdir 1, rm 1, stat 1, watch 1
- clock 1: Date.now 1

## packages/services/src/gen-ui/contract.ts

(a) 27 lines; ledger id 1923; Rust file crates/zc-services/src/gen_ui/contract.rs (skeleton)

(b) exports (kind name line):
- interface GenUiPrepareParams 13
- interface IGenUiService 19
- constant IGenUiService 27

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/gen-ui/contract.ts -> crates/zc-shared/src/gen_ui/contract.rs [ported]: type GenUiDocument, type GenUiScope, type GenUiStateChange, type GenUiStateEntry, type GenUiStateTarget, type GenUiWidgetState
- packages/shared/src/mcp-apps/contract.ts -> crates/zc-shared/src/mcp_apps/contract.rs [ported]: type PluginSandboxHandle

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteGenUiRouting.test.ts, 111, 3
- packages/ui/test/genUiSessionAdmission.test.ts, 162, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/adapters/service.ts

(a) 72 lines; ledger id 1919; Rust file crates/zc-services/src/gen_ui/adapters/service.rs (skeleton)

(b) exports (kind name line):
- function createGenUiService 21

(c) leans on:
- packages/services/src/gen-ui/adapters/files.ts -> crates/zc-services/src/gen_ui/adapters/files.rs [skeleton]: assertGenUiFragment, readGenUiDocument
- packages/services/src/gen-ui/adapters/stateStorage.ts -> crates/zc-services/src/gen_ui/adapters/state_storage.rs [skeleton]: createGenUiStateStorage
- packages/services/src/gen-ui/contract.ts -> crates/zc-services/src/gen_ui/contract.rs [skeleton]: type IGenUiService
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/gen-ui/contract.ts -> crates/zc-shared/src/gen_ui/contract.rs [ported]: GEN_UI_STATIC_DOMAINS, buildGenUiScopeKey, genUiStateTargetSchema
- packages/shared/src/mcp-apps/contract.ts -> crates/zc-shared/src/mcp_apps/contract.rs [ported]: type PluginSandboxHandle, type PluginSandboxRegisterInput
- packages/shared/src/node/genUiPaths.ts -> crates/zc-shared/src/node/gen_ui_paths.rs [ported]: GEN_UI_OUTPUT_DIRECTORY
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/core/src/runtime/helpers/gen-ui-output.test.ts, 73, 2
- packages/services/src/gen-ui/adapters/service.test.ts, 61, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/contract.example.ts

(a) 9 lines; ledger id 1922; Rust file crates/zc-services/src/gen_ui/contract_example.rs (skeleton)

(b) exports (kind name line):
- constant exampleGenUiPrepare 2

(c) leans on:
- packages/services/src/gen-ui/contract.ts -> crates/zc-services/src/gen_ui/contract.rs [skeleton]: type GenUiPrepareParams

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/index.ts

(a) 2 lines; ledger id 1924; Rust file crates/zc-services/src/gen_ui/index.rs (skeleton)

(b) exports (kind name line):
- interface IGenUiService 1; passed on from packages/services/src/gen-ui/contract.ts
- interface GenUiPrepareParams 2; passed on from packages/services/src/gen-ui/contract.ts

(c) leans on:
- packages/services/src/gen-ui/contract.ts -> crates/zc-services/src/gen_ui/contract.rs [skeleton]: IGenUiService, type GenUiPrepareParams

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/module.ts

(a) 6 lines; ledger id 1925; Rust file crates/zc-services/src/gen_ui/module.rs (skeleton)

(b) exports (kind name line):
- constant genUiServiceModule 1

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/gen-ui/node.ts

(a) 1 lines; ledger id 1926; Rust file crates/zc-services/src/gen_ui/node.rs (skeleton)

(b) exports (kind name line):
- function createGenUiService 1; passed on from packages/services/src/gen-ui/adapters/service.ts

(c) leans on:
- packages/services/src/gen-ui/adapters/service.ts -> crates/zc-services/src/gen_ui/adapters/service.rs [skeleton]: createGenUiService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
