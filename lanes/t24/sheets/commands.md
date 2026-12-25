# Port sheet: commands (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 1197 (service-order.tsv gives the node 1197 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/plugins/installed_plugin_roots.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 165.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/commands/commandFileParser.ts (file layer 0)
2. packages/services/src/commands/commands.ts (file layer 1)
3. packages/services/src/commands/commandsService.ts (file layer 2)

## packages/services/src/commands/commandFileParser.ts

(a) 165 lines; ledger id 2163; Rust file crates/zc-services/src/commands/command_file_parser.rs (skeleton)

(b) exports (kind name line):
- type CommandFileFormat 3
- class CommandFileParser 145; public methods: generateCommandFileContent, parseCommandFile

(c) leans on:
- packages/shared/src/command-types.ts -> crates/zc-shared/src/command_types.rs [ported]: type CommandConfig

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/commands/commands.ts

(a) 28 lines; ledger id 2164; Rust file crates/zc-services/src/commands/commands.rs (skeleton)

(b) exports (kind name line):
- interface ICommandsService 13
- constant ICommandsService 28

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/command-types.ts -> crates/zc-shared/src/command_types.rs [ported]: type CommandAgentSource, type CommandCreateParams, type CommandDeleteParams, type CommandSetEnabledParams, type CommandUpdateParams, type CommandsListResult, type UserCommand

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/commands/commandsService.ts

(a) 1004 lines; ledger id 2165; Rust file crates/zc-services/src/commands/commands_service.rs (skeleton)

(b) exports (kind name line):
- function createCommandsService 516

(c) leans on:
- packages/services/src/commands/commandFileParser.ts -> crates/zc-services/src/commands/command_file_parser.rs [skeleton]: CommandFileParser, type CommandFileFormat
- packages/services/src/commands/commands.ts -> crates/zc-services/src/commands/commands.rs [skeleton]: type ICommandsService
- packages/services/src/plugins/installedPluginRoots.ts -> crates/zc-services/src/plugins/installed_plugin_roots.rs [skeleton]: readInstalledPluginRoots
- packages/shared/src/command-types.ts -> crates/zc-shared/src/command_types.rs [ported]: type CommandAgentSource, type CommandConfig, type CommandCreateParams, type CommandDeleteParams, type CommandSetEnabledParams, type CommandUpdateParams, type CommandsListResult, type PluginCommand, type UserCommand, type ZCodeCommand
- packages/shared/src/plugin-marketplaces.ts -> crates/zc-shared/src/plugin_marketplaces.rs [ported]: DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS
- packages/shared/src/settings-source.ts -> crates/zc-shared/src/settings_source.rs [ported]: type SettingsDirectoryLocation, type SettingsDirectorySource
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_COMMAND_AGENT_SOURCE, ZCODE_COMMAND_AGENT_SOURCES
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, lstat, mkdir, readFile, readdir, rm, writeFile
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, isAbsolute, join, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 26: access 3, existsSync 2, lstat 3, mkdir 4, readFile 5, readdir 4, rm 2, writeFile 3
- environment 3: homedir 1, process.env 2
