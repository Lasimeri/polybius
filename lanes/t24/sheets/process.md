# Port sheet: process (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 10, lines: 2254 (service-order.tsv gives the node 2254 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 2254.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/process/processTreeTypes.ts (file layer 0)
2. packages/services/src/process/runtimeProcessLifecycle.ts (file layer 0)
3. packages/services/src/process/processResourceSampler.ts (file layer 0)
4. packages/services/src/process/processTreeSnapshot.ts (file layer 1)
5. packages/services/src/process/windowsProcessListAsync.ts (file layer 1)
6. packages/services/src/process/processTreeWaiter.ts (file layer 1)
7. packages/services/src/process/windowsTaskkillRunner.ts (file layer 1)
8. packages/services/src/process/processTreeSnapshotAsync.ts (file layer 2)
9. packages/services/src/process/processTreeOwnership.ts (file layer 3)
10. packages/services/src/process/processTreeTerminator.ts (file layer 4)

## packages/services/src/process/processResourceSampler.ts

(a) 467 lines; ledger id 1817; Rust file crates/zc-services/src/process/process_resource_sampler.rs (skeleton)

(b) exports (kind name line):
- interface ProcessResourceRow 30
- type ProcessResourceTableReader 40
- function parseCpuTimeText 76
- function parseDarwinProcessTable 99
- function parseLinuxProcStat 116
- function parseLinuxVmRssKb 150
- function parseWindowsProcessTable 156
- interface CreateProcessResourceTableReaderOptions 179
- function createProcessResourceTableReader 187
- interface ProcessResourceSample 262
- interface ProcessResourceSampler 271
- interface CreateProcessResourceSamplerOptions 275
- function createProcessResourceSampler 281
- interface HostResourceUsageAgent 332
- interface AttributeHostProcessTreeOptions 340
- function attributeHostProcessTree 419

(c) leans on:
- packages/shared/src/process-names.ts -> crates/zc-shared/src/process_names.rs [ported]: formatZCodeAgentProcessName
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type HostResourceUsageProcess
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProcessChildProcess
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: execFile
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile, readdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: .cpus, default

(d) tests that import it (path, lines, cases):
- packages/desktop/test/hostResourceUsage.test.ts, 136, 4
- packages/services/test/processResourceSampler.test.ts, 245, 12

(e) what it does to the world (calls):
- file system 2: readFile 1, readdir 1
- child processes 1: nodeExecFile 1
- environment 2: os.cpus 1, process.platform 1
- clock 1: Date.now 1

## packages/services/src/process/processTreeTypes.ts

(a) 72 lines; ledger id 1822; Rust file crates/zc-services/src/process/process_tree_types.rs (skeleton)

(b) exports (kind name line):
- interface ProcessTreeTerminatorLogger 3
- interface WindowsTaskkillRequest 8
- interface WindowsTaskkillResult 14
- type WindowsTaskkillRunner 19
- interface ProcessTreeTerminatorOptions 23
- interface ProcessIdentity 44
- interface ProcessTreeOwnershipResolution 51
- interface ProcessTreeTerminationResult 57
- interface ProcessTreeSnapshot 61
- interface ProcessTreeTerminatorWaitOptions 69

(c) leans on:
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type TraceId

(d) tests that import it (path, lines, cases):
- packages/services/test/processTreeTerminator.test.ts, 607, 10

(e) what it does to the world (calls):
- none counted

## packages/services/src/process/processTreeSnapshot.ts

(a) 344 lines; ledger id 1819; Rust file crates/zc-services/src/process/process_tree_snapshot.rs (skeleton)

(b) exports (kind name line):
- function filterCurrentProcessIdentities 222
- function captureProcessTreeSnapshot 244
- function captureProcessGroupSnapshot 285
- function captureExitedRootDescendantsSnapshot 310

(c) leans on:
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeSnapshot, type ProcessTreeTerminatorOptions
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: ChildProcess, spawnSync
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: readFileSync

(d) tests that import it (path, lines, cases):
- packages/services/test/processTreeTerminator.test.ts, 607, 10

(e) what it does to the world (calls):
- file system 1: readFileSync 1
- child processes 2: spawnSync 2
- timers 1: queueMicrotask 1
- environment 7: process.platform 7

## packages/services/src/process/processTreeWaiter.ts

(a) 248 lines; ledger id 1823; Rust file crates/zc-services/src/process/process_tree_waiter.rs (skeleton)

(b) exports (kind name line):
- function waitForProcessTreeTermination 55

(c) leans on:
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeOwnershipResolution, type ProcessTreeTerminationResult, type ProcessTreeTerminatorOptions, type ProcessTreeTerminatorWaitOptions
- outside node:child_process (types only) [PARTLY crates/zc-rt/src/child.rs]: ChildProcess

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- child processes 1: process.kill 1
- timers 3: setInterval 1, setTimeout 2
- environment 1: process.platform 1
- clock 1: Date.now 1

## packages/services/src/process/runtimeProcessLifecycle.ts

(a) 88 lines; ledger id 1824; Rust file crates/zc-services/src/process/runtime_process_lifecycle.rs (skeleton)

(b) exports (kind name line):
- interface RuntimeProcessSpawnEvent 3
- interface RuntimeProcessReadyEvent 16
- interface RuntimeProcessExitEvent 28
- interface RuntimeProcessErrorEvent 47
- interface RuntimeProcessLifecycleReporter 64
- interface RuntimeProcessExceptionEvent 72
- interface RuntimeTaskCountChangedEvent 82
- interface RuntimeTaskReporter 86

(c) leans on:
- packages/shared/src/process-diagnostic.ts -> crates/zc-shared/src/process_diagnostic.rs [ported]: type ZCodeProcessDiagnostic

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/process/windowsProcessListAsync.ts

(a) 207 lines; ledger id 1825; Rust file crates/zc-services/src/process/windows_process_list_async.rs (skeleton)

(b) exports (kind name line):
- function verifyWindowsProcessIdentityAsync 102
- function readWindowsProcessListAsync 147

(c) leans on:
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeTerminatorOptions
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: execFile

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- child processes 2: execFile 2
- timers 1: setTimeout 1
- environment 1: process.platform 1
- clock 2: Date.now 2

## packages/services/src/process/processTreeSnapshotAsync.ts

(a) 159 lines; ledger id 1820; Rust file crates/zc-services/src/process/process_tree_snapshot_async.rs (skeleton)

(b) exports (kind name line):
- function filterCurrentProcessIdentitiesAsync 53
- function captureProcessTreeSnapshotAsync 73
- function captureExitedRootDescendantsSnapshotAsync 127
- function verifyWindowsProcessIdentityAsync 14; passed on from packages/services/src/process/windowsProcessListAsync.ts

(c) leans on:
- packages/services/src/process/processTreeSnapshot.ts -> crates/zc-services/src/process/process_tree_snapshot.rs [skeleton]: captureExitedRootDescendantsSnapshot, captureProcessTreeSnapshot, filterCurrentProcessIdentities
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeSnapshot, type ProcessTreeTerminatorOptions
- packages/services/src/process/windowsProcessListAsync.ts -> crates/zc-services/src/process/windows_process_list_async.rs [skeleton]: readWindowsProcessListAsync, verifyWindowsProcessIdentityAsync
- outside node:child_process (types only) [PARTLY crates/zc-rt/src/child.rs]: ChildProcess

(d) tests that import it (path, lines, cases):
- packages/services/test/processTreeTerminator.windows.test.ts, 822, 21

(e) what it does to the world (calls):
- environment 3: process.platform 3

## packages/services/src/process/processTreeOwnership.ts

(a) 183 lines; ledger id 1818; Rust file crates/zc-services/src/process/process_tree_ownership.rs (skeleton)

(b) exports (kind name line):
- function resolveCurrentOwnedIdentities 57
- function resolveCurrentOwnedIdentitiesAsync 132

(c) leans on:
- packages/services/src/process/processTreeSnapshot.ts -> crates/zc-services/src/process/process_tree_snapshot.rs [skeleton]: captureProcessTreeSnapshot, filterCurrentProcessIdentities
- packages/services/src/process/processTreeSnapshotAsync.ts -> crates/zc-services/src/process/process_tree_snapshot_async.rs [skeleton]: captureProcessTreeSnapshotAsync, filterCurrentProcessIdentitiesAsync
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeOwnershipResolution, type ProcessTreeTerminatorOptions
- outside node:child_process (types only) [PARTLY crates/zc-rt/src/child.rs]: ChildProcess

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- child processes 1: process.kill 1
- environment 1: process.platform 1

## packages/services/src/process/windowsTaskkillRunner.ts

(a) 16 lines; ledger id 1826; Rust file crates/zc-services/src/process/windows_taskkill_runner.rs (skeleton)

(b) exports (kind name line):
- constant defaultWindowsTaskkillRunner 4

(c) leans on:
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type WindowsTaskkillRunner
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: execFile

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- child processes 1: execFile 1

## packages/services/src/process/processTreeTerminator.ts

(a) 470 lines; ledger id 1821; Rust file crates/zc-services/src/process/process_tree_terminator.rs (skeleton)

(b) exports (kind name line):
- function shouldSpawnInDetachedProcessGroup 69
- function terminateProcessTree 403
- function terminateProcessTreeAndWait 425
- function captureProcessGroupSnapshot 26; passed on from packages/services/src/process/processTreeSnapshot.ts
- function captureExitedRootDescendantsSnapshot 26; passed on from packages/services/src/process/processTreeSnapshot.ts
- function captureProcessTreeSnapshot 26; passed on from packages/services/src/process/processTreeSnapshot.ts
- function captureExitedRootDescendantsSnapshotAsync 31; passed on from packages/services/src/process/processTreeSnapshotAsync.ts
- function captureProcessTreeSnapshotAsync 31; passed on from packages/services/src/process/processTreeSnapshotAsync.ts
- function filterCurrentProcessIdentitiesAsync 31; passed on from packages/services/src/process/processTreeSnapshotAsync.ts
- interface ProcessIdentity 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface ProcessTreeSnapshot 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface ProcessTreeTerminationResult 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface ProcessTreeTerminatorLogger 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface ProcessTreeTerminatorOptions 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface ProcessTreeTerminatorWaitOptions 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface WindowsTaskkillRequest 36; passed on from packages/services/src/process/processTreeTypes.ts
- interface WindowsTaskkillResult 36; passed on from packages/services/src/process/processTreeTypes.ts
- type WindowsTaskkillRunner 36; passed on from packages/services/src/process/processTreeTypes.ts

(c) leans on:
- packages/services/src/process/processTreeOwnership.ts -> crates/zc-services/src/process/process_tree_ownership.rs [skeleton]: resolveCurrentOwnedIdentities, resolveCurrentOwnedIdentitiesAsync
- packages/services/src/process/processTreeSnapshot.ts -> crates/zc-services/src/process/process_tree_snapshot.rs [skeleton]: captureExitedRootDescendantsSnapshot, captureProcessGroupSnapshot, captureProcessTreeSnapshot
- packages/services/src/process/processTreeSnapshotAsync.ts -> crates/zc-services/src/process/process_tree_snapshot_async.rs [skeleton]: captureExitedRootDescendantsSnapshotAsync, captureProcessTreeSnapshotAsync, filterCurrentProcessIdentitiesAsync
- packages/services/src/process/processTreeTypes.ts -> crates/zc-services/src/process/process_tree_types.rs [skeleton]: type ProcessIdentity, type ProcessTreeOwnershipResolution, type ProcessTreeSnapshot, type ProcessTreeTerminationResult, type ProcessTreeTerminatorLogger, type ProcessTreeTerminatorOptions, type ProcessTreeTerminatorWaitOptions, type WindowsTaskkillRequest, type WindowsTaskkillResult, type WindowsTaskkillRunner
- packages/services/src/process/processTreeWaiter.ts -> crates/zc-services/src/process/process_tree_waiter.rs [skeleton]: waitForProcessTreeTermination
- packages/services/src/process/windowsProcessListAsync.ts -> crates/zc-services/src/process/windows_process_list_async.rs [skeleton]: verifyWindowsProcessIdentityAsync
- packages/services/src/process/windowsTaskkillRunner.ts -> crates/zc-services/src/process/windows_taskkill_runner.rs [skeleton]: defaultWindowsTaskkillRunner
- outside node:child_process (types only) [PARTLY crates/zc-rt/src/child.rs]: ChildProcess

(d) tests that import it (path, lines, cases):
- packages/services/test/processTreeTerminator.test.ts, 607, 10
- packages/services/test/processTreeTerminator.windows.test.ts, 822, 21
- packages/services/test/zcodeStdioTransport.processTree.test.ts, 65, 1
- packages/services/test/zcodeStdioTransport.test.ts, 496, 11

(e) what it does to the world (calls):
- child processes 3: process.kill 3
- timers 1: setTimeout 1
- environment 4: process.platform 4
- clock 4: Date.now 4
