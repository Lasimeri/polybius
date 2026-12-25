# Port sheet: system (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 1244 (service-order.tsv gives the node 1244 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 833.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/system/integratedTerminalShells.ts (file layer 0)
2. packages/services/src/system/sshConfigAlias.ts (file layer 0)
3. packages/services/src/system/system.ts (file layer 1)
4. packages/services/src/system/systemService.ts (file layer 2)

## packages/services/src/system/integratedTerminalShells.ts

(a) 125 lines; ledger id 1883; Rust file crates/zc-services/src/system/integrated_terminal_shells.rs (skeleton)

(b) exports (kind name line):
- function listIntegratedTerminalShellOptions 12

(c) leans on:
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type IntegratedTerminalShellOption
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: accessSync, constants
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: win32

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: accessSync 1

## packages/services/src/system/sshConfigAlias.ts

(a) 708 lines; ledger id 1884; Rust file crates/zc-services/src/system/ssh_config_alias.rs (skeleton)

(b) exports (kind name line):
- function listSSHConfigAliasesFromLocalConfig 642

(c) leans on:
- packages/shared/src/platform.ts -> crates/zc-shared/src/platform.rs [ported]: type SSHConfigAliasOption
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: spawn
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: glob, readFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: delimiter, dirname, isAbsolute, join, resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 6: existsSync 4, glob 1, readFile 1
- child processes 1: spawn 1
- timers 1: setTimeout 1
- environment 7: homedir 2, process.env 4, process.platform 1
- clock 1: Date.now 1

## packages/services/src/system/system.ts

(a) 16 lines; ledger id 1885; Rust file crates/zc-services/src/system/system.rs (skeleton)

(b) exports (kind name line):
- interface ISystemService 10
- constant ISystemService 16

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/intranetProbe.ts -> crates/zc-shared/src/intranet_probe.rs [ported]: type IntranetProbeRequest, type IntranetProbeResult
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type IntegratedTerminalShellOption, type SystemInfo

(d) tests that import it (path, lines, cases):
- packages/desktop/test/serverRemoteConnectionLifecycle.test.ts, 129, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/system/systemService.ts

(a) 395 lines; ledger id 1886; Rust file crates/zc-services/src/system/system_service.rs (skeleton)

(b) exports (kind name line):
- function createSystemService 344

(c) leans on:
- packages/services/src/system/integratedTerminalShells.ts -> crates/zc-services/src/system/integrated_terminal_shells.rs [skeleton]: listIntegratedTerminalShellOptions
- packages/services/src/system/system.ts -> crates/zc-services/src/system/system.rs [skeleton]: type ISystemService
- packages/shared/src/intranetProbe.ts -> crates/zc-shared/src/intranet_probe.rs [ported]: type IntranetProbeRequest, type IntranetProbeResult, type IntranetProbeServiceResponse, type IntranetProbeServiceTarget, type IntranetProbeServiceTargetResult, type IntranetProbeTarget, type IntranetProbeTcpTarget, type IntranetProbeTcpTargetResult
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type IntegratedTerminalShellOption, type SystemInfo
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:net [PARTLY crates/zc-net/src/server.rs]: Socket

(d) tests that import it (path, lines, cases):
- packages/services/test/systemService.test.ts, 323, 9

(e) what it does to the world (calls):
- network 2: Socket 1, fetch 1
- timers 1: setTimeout 1
- environment 4: homedir 1, process.env 1, process.platform 2
- clock 5: Date.now 5
