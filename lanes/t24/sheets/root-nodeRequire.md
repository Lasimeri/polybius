# Port sheet: (root)/nodeRequire.ts (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 16 (service-order.tsv gives the node 16 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 0 skeleton files; 1 outside modules with no replacement (node:module).
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/nodeRequire.ts (file layer 0)

## packages/services/src/nodeRequire.ts

(a) 16 lines; ledger id 1816; Rust file crates/zc-services/src/node_require.rs (skeleton)

(b) exports (kind name line):
- function createNodeRequire 12

(c) leans on:
- outside node:module [NONE FOUND]: createRequire
- outside node:url [STANDS crates/zc-net/src/url.rs]: pathToFileURL

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
