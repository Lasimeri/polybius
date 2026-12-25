# Port sheet: (root)/symlinkPointsToTarget.ts (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 34 (service-order.tsv gives the node 34 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 34.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/symlinkPointsToTarget.ts (file layer 0)

## packages/services/src/symlinkPointsToTarget.ts

(a) 34 lines; ledger id 1846; Rust file crates/zc-services/src/symlink_points_to_target.rs (skeleton)

(b) exports (kind name line):
- function symlinkPointsToTarget 5

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, readlink, realpath
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, isAbsolute, join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 5: lstat 1, readlink 2, realpath 2
- environment 1: process.platform 1
