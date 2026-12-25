# Port sheet: terminal (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 1339 (service-order.tsv gives the node 1339 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 4 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/memory_diagnostics.rs, crates/zc-services/src/node_require.rs, crates/zc-services/src/setting/setting.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 814.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/terminal/terminalProfileTypes.ts (file layer 0)
2. packages/services/src/terminal/terminal.ts (file layer 1)
3. packages/services/src/terminal/terminalProfileMacOs.ts (file layer 1)
4. packages/services/src/terminal/terminalProfile.ts (file layer 2)
5. packages/services/src/terminal/terminalService.ts (file layer 3)

## packages/services/src/terminal/terminalProfileTypes.ts

(a) 32 lines; ledger id 1980; Rust file crates/zc-services/src/terminal/terminal_profile_types.rs (skeleton)

(b) exports (kind name line):
- type TerminalFontFamilySource 1
- interface TerminalThemeProfile 3
- interface TerminalDetectedProfile 28

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/terminal/terminal.ts

(a) 28 lines; ledger id 1977; Rust file crates/zc-services/src/terminal/terminal.rs (skeleton)

(b) exports (kind name line):
- interface TerminalWindowsPtyInfo 6
- interface ITerminalService 11
- constant ITerminalService 28

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/terminal/terminalProfileTypes.ts -> crates/zc-services/src/terminal/terminal_profile_types.rs [skeleton]: type TerminalFontFamilySource, type TerminalThemeProfile
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels

(d) tests that import it (path, lines, cases):
- packages/desktop/test/windowHostAttachmentRpcPolicy.test.ts, 100, 4
- packages/services/test/serviceCollectionExposure.test.ts, 21, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/terminal/terminalProfileMacOs.ts

(a) 367 lines; ledger id 1979; Rust file crates/zc-services/src/terminal/terminal_profile_mac_os.rs (skeleton)

(b) exports (kind name line):
- function createMacOsTerminalProfileDetectors 354

(c) leans on:
- packages/services/src/terminal/terminalProfileTypes.ts -> crates/zc-services/src/terminal/terminal_profile_types.rs [skeleton]: type TerminalDetectedProfile, type TerminalThemeProfile
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: execFileSync
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: existsSync 1
- child processes 1: execFileSync 1
- environment 2: homedir 1, process.platform 1

## packages/services/src/terminal/terminalProfile.ts

(a) 415 lines; ledger id 1978; Rust file crates/zc-services/src/terminal/terminal_profile.rs (skeleton)

(b) exports (kind name line):
- function resolveTerminalFontProfile 386
- type TerminalFontFamilySource 13; passed on from packages/services/src/terminal/terminalProfileTypes.ts
- interface TerminalThemeProfile 13; passed on from packages/services/src/terminal/terminalProfileTypes.ts

(c) leans on:
- packages/services/src/terminal/terminalProfileMacOs.ts -> crates/zc-services/src/terminal/terminal_profile_mac_os.rs [skeleton]: createMacOsTerminalProfileDetectors
- packages/services/src/terminal/terminalProfileTypes.ts -> crates/zc-services/src/terminal/terminal_profile_types.rs [skeleton]: type TerminalDetectedProfile, type TerminalFontFamilySource, type TerminalThemeProfile
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type AppSettings
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, readFileSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside smol-toml [STANDS crates/zc-libs/src/toml.rs]: parse
- outside yaml [STANDS crates/zc-libs/src/yaml.rs]: parse

(d) tests that import it (path, lines, cases):
- packages/services/test/terminalProfile.test.ts, 310, 8

(e) what it does to the world (calls):
- file system 6: existsSync 3, readFileSync 3
- environment 4: homedir 1, process.env 1, process.platform 2

## packages/services/src/terminal/terminalService.ts

(a) 497 lines; ledger id 1981; Rust file crates/zc-services/src/terminal/terminal_service.rs (skeleton)

(b) exports (kind name line):
- function parseWindowsBuildNumber 48
- function resolveTerminalWindowsPtyInfo 55
- function resolveTerminalEnv 198
- function resolveTerminalShell 285
- function resolveTerminalCwd 310
- function createTerminalService 373

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter, type Event
- packages/services/src/memoryDiagnostics.ts -> crates/zc-services/src/memory_diagnostics.rs [skeleton]: registerMemoryDiagnosticsProvider
- packages/services/src/nodeRequire.ts -> crates/zc-services/src/node_require.rs [skeleton]: createNodeRequire
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/services/src/terminal/terminal.ts -> crates/zc-services/src/terminal/terminal.rs [skeleton]: type ITerminalService, type TerminalWindowsPtyInfo
- packages/services/src/terminal/terminalProfile.ts -> crates/zc-services/src/terminal/terminal_profile.rs [skeleton]: resolveTerminalFontProfile
- packages/services/src/terminal/terminalProfileTypes.ts -> crates/zc-services/src/terminal/terminal_profile_types.rs [skeleton]: type TerminalFontFamilySource, type TerminalThemeProfile
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: accessSync, chmodSync, constants, existsSync, statSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir, release
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: delimiter, dirname, join, resolve
- outside node-pty [STANDS crates/zc-rt/src/pty.rs]: (whole module), IPty

(d) tests that import it (path, lines, cases):
- packages/services/test/terminalService.test.ts, 452, 18

(e) what it does to the world (calls):
- file system 7: accessSync 4, chmodSync 1, existsSync 1, statSync 1
- environment 15: homedir 1, process.env 6, process.platform 7, release 1
