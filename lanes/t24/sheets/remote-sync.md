# Port sheet: remote-sync (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 35 (service-order.tsv gives the node 35 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 35.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/remote-sync/remoteSyncWriteAccess.ts (file layer 0)

## packages/services/src/remote-sync/remoteSyncWriteAccess.ts

(a) 35 lines; ledger id 1827; Rust file crates/zc-services/src/remote_sync/remote_sync_write_access.rs (skeleton)

(b) exports (kind name line):
- function checkRemoteSyncDirectoryWriteAccess 6
- function checkRemoteSyncDirectoriesWriteAccess 25

(c) leans on:
- packages/shared/src/remote-sync.ts -> crates/zc-shared/src/remote_sync.rs [ported]: type RemoteSyncWriteAccessResult
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, rm, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 4: mkdir 1, rm 2, writeFile 1
- environment 1: process.pid 1
