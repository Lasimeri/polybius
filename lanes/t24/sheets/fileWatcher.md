# Port sheet: fileWatcher (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 172 (service-order.tsv gives the node 172 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/memory_diagnostics.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/fileWatcher/fileWatcher.ts (file layer 1)
2. packages/services/src/fileWatcher/fileWatcherService.ts (file layer 2)

## packages/services/src/fileWatcher/fileWatcher.ts

(a) 25 lines; ledger id 1916; Rust file crates/zc-services/src/file_watcher/file_watcher.rs (skeleton)

(b) exports (kind name line):
- interface IFileWatcherService 12
- constant IFileWatcherService 23

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileWatchEvent

(d) tests that import it (path, lines, cases):
- packages/ui/test/usePptxFileWatch.test.ts, 139, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/fileWatcher/fileWatcherService.ts

(a) 147 lines; ledger id 1917; Rust file crates/zc-services/src/file_watcher/file_watcher_service.rs (skeleton)

(b) exports (kind name line):
- function resolveFileWatchChangedPath 23
- function createFileWatcherService 34

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, Event, type Event
- packages/services/src/fileWatcher/fileWatcher.ts -> crates/zc-services/src/file_watcher/file_watcher.rs [skeleton]: type IFileWatcherService
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- packages/services/src/memoryDiagnostics.ts -> crates/zc-services/src/memory_diagnostics.rs [skeleton]: registerMemoryDiagnosticsProvider
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileWatchEvent
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: FSWatcher, watch
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/fileWatcherService.test.ts, 85, 4

(e) what it does to the world (calls):
- file system 2: watch 2
- timers 1: setTimeout 1
