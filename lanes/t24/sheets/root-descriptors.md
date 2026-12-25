# Port sheet: (root)/descriptors.ts (file layer 0)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 16 (service-order.tsv gives the node 16 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 16.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/descriptors.ts (file layer 0)

## packages/services/src/descriptors.ts

(a) 16 lines; ledger id 1812; Rust file crates/zc-services/src/descriptors.rs (skeleton)

(b) exports (kind name line):
- interface ServiceDescriptor 8
- function createServiceDescriptor 14

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/serviceCollectionConnectionOverride.test.ts, 26, 1
- packages/services/test/telemetryRegistration.test.ts, 58, 1

(e) what it does to the world (calls):
- none counted
