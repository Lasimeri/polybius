# Port sheet: device (file layer 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 212 (service-order.tsv gives the node 212 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 212.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/device/deviceMid.ts (file layer 1)

## packages/services/src/device/deviceMid.ts

(a) 212 lines; ledger id 1859; Rust file crates/zc-services/src/device/device_mid.rs (skeleton)

(b) exports (kind name line):
- interface EnsureDeviceMidOptions 157
- function ensureDeviceMidInLockedState 173
- function ensureDeviceMid 195

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/uuid.ts -> crates/zc-shared/src/uuid.rs [ported]: createUuid
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, open, readFile, stat, unlink, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 9: mkdir 2, open 1, readFile 2, stat 1, unlink 2, writeFile 1
- child processes 1: process.kill 1
- timers 1: setTimeout 1
- environment 1: process.pid 1
- clock 2: Date.now 2
