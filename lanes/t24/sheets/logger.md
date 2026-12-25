# Port sheet: logger (file layer 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 65 (service-order.tsv gives the node 65 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 65.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/logger/serviceLogger.ts (file layer 1)

## packages/services/src/logger/serviceLogger.ts

(a) 65 lines; ledger id 19; Rust file crates/zc-services/src/logger/service_logger.rs (ported)

(b) exports (kind name line):
- interface ServiceLogger 11
- function createServiceLogger 18

(c) leans on:
- packages/services/src/runtime-tools/nodeEnv.ts -> crates/zc-services/src/runtime_tools/node_env.rs [ported]: isEffectiveDevelopmentNodeEnv
- packages/shared/src/log-format.ts -> crates/zc-shared/src/log_format.rs [ported]: formatLogPrefix
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId

(d) tests that import it (path, lines, cases):
- packages/services/test/serviceLogger.test.ts, 64, 3

(e) what it does to the world (calls):
- environment 1: process.pid 1
