# Port sheet: (root)/memoryDiagnostics.ts (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 26 (service-order.tsv gives the node 26 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 26.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/memoryDiagnostics.ts (file layer 0)

## packages/services/src/memoryDiagnostics.ts

(a) 26 lines; ledger id 1815; Rust file crates/zc-services/src/memory_diagnostics.rs (skeleton)

(b) exports (kind name line):
- constant memoryDiagnosticsRegistry 14
- function registerMemoryDiagnosticsProvider 17
- function collectServiceMemoryDiagnostics 24

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type IDisposable
- packages/shared/src/memoryDiagnostics.ts -> crates/zc-shared/src/memory_diagnostics.rs [ported]: createMemoryDiagnosticsRegistry, type MemoryDiagnosticsProvider, type MemoryDiagnosticsRegistry

(d) tests that import it (path, lines, cases):
- packages/services/test/fileWatcherService.test.ts, 85, 4

(e) what it does to the world (calls):
- none counted
