# Port sheet: fs (file layers 0 to 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 530 (service-order.tsv gives the node 530 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 530.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/fs/fsFaultInjection.ts (file layer 0)
2. packages/services/src/fs/atomicFileUtils.ts (file layer 1)

## packages/services/src/fs/fsFaultInjection.ts

(a) 342 lines; ledger id 1814; Rust file crates/zc-services/src/fs/fs_fault_injection.rs (skeleton)

(b) exports (kind name line):
- constant ZCODE_E2E_FS_FAULTS_ENV 1
- constant ZCODE_E2E_FS_FAULTS_ALLOW_ENV 2
- type FsFaultOperation 4
- interface FsFaultRuleConfig 19
- interface FsFaultCheckInput 30
- interface FsFaultHit 35
- interface InjectedFsFaultError 44
- interface FsFaultInjector 48
- function createInjectedFsFaultError 204
- function isInjectedFsFaultError 221
- function createFsFaultInjector 230
- function parseFsFaultRulesFromEnvValue 281
- function createFsFaultInjectorFromEnv 304
- function getProcessFsFaultInjector 323
- function maybeThrowInjectedFsFault 331
- function setFsFaultInjectorForTests 335
- function resetProcessFsFaultInjectorForTests 339

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/atomicFileUtils.test.ts, 520, 17
- packages/services/test/fsFaultInjection.test.ts, 143, 5

(e) what it does to the world (calls):
- environment 1: process.env 1
- clock 1: new Date() 1

## packages/services/src/fs/atomicFileUtils.ts

(a) 188 lines; ledger id 1813; Rust file crates/zc-services/src/fs/atomic_file_utils.rs (skeleton)

(b) exports (kind name line):
- interface AtomicWriteTextOptions 13
- function withAtomicFileLock 24
- function atomicWriteText 128
- function atomicWriteJson 182

(c) leans on:
- packages/services/src/fs/fsFaultInjection.ts -> crates/zc-services/src/fs/fs_fault_injection.rs [skeleton]: isInjectedFsFaultError, maybeThrowInjectedFsFault
- packages/shared/src/node/atomicFileLock.ts -> crates/zc-shared/src/node/atomic_file_lock.rs [ported]: acquireFileLock
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readdir, rename, rm, stat, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join
- outside node:timers/promises [STANDS crates/zc-rt/src/ctx.rs]: setTimeout

(d) tests that import it (path, lines, cases):
- packages/services/test/atomicFileUtils.test.ts, 520, 17

(e) what it does to the world (calls):
- file system 7: mkdir 1, readdir 1, rename 1, rm 2, stat 1, writeFile 1
- timers 1: sleep 1
- environment 1: process.pid 1
- clock 2: Date.now 2
