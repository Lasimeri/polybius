# Port sheet: settings-sync (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 2473 (service-order.tsv gives the node 2473 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 4 skeleton files (crates/zc-services/src/commands/command_file_parser.rs, crates/zc-services/src/descriptors.rs, crates/zc-services/src/setting/setting.rs, crates/zc-services/src/skills/skill_discovery_walk.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 30.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/settings-sync/types.ts (file layer 0)
2. packages/services/src/settings-sync/settingsSync.ts (file layer 1)
3. packages/services/src/settings-sync/settingsSyncService.ts (file layer 2)

## packages/services/src/settings-sync/settingsSync.ts

(a) 41 lines; ledger id 2217; Rust file crates/zc-services/src/settings_sync/settings_sync.rs (skeleton)

(b) exports (kind name line):
- interface ISettingsSyncService 13
- constant ISettingsSyncService 39

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/settings-sync.ts -> crates/zc-shared/src/settings_sync.rs [ported]: type SettingsSyncClaudeAgentsFileCopyResult, type SettingsSyncClaudeAgentsFileMigrationStatus, type SettingsSyncDiscoveryResult, type SettingsSyncFirstRunPromptState, type SettingsSyncImportResult, type SettingsSyncProgressEvent, type SettingsSyncSelection

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/settings-sync/settingsSyncService.ts

(a) 2402 lines; ledger id 2218; Rust file crates/zc-services/src/settings_sync/settings_sync_service.rs (skeleton)

(b) exports (kind name line):
- function getSkillDirectorySymlinkType 563
- function getCommandFileSymlinkType 569
- function createSettingsSyncService 2260

(c) leans on:
- packages/services/src/commands/commandFileParser.ts -> crates/zc-services/src/commands/command_file_parser.rs [skeleton]: CommandFileParser
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/services/src/settings-sync/settingsSync.ts -> crates/zc-services/src/settings_sync/settings_sync.rs [skeleton]: type ISettingsSyncService
- packages/services/src/skills/skillDiscoveryWalk.ts -> crates/zc-services/src/skills/skill_discovery_walk.rs [skeleton]: walkSkillMarkdownPaths
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type McpServerConfig
- packages/shared/src/settings-sync.ts -> crates/zc-shared/src/settings_sync.rs [ported]: type SettingsSyncAgent, type SettingsSyncCategory, type SettingsSyncClaudeAgentsFileCopyResult, type SettingsSyncClaudeAgentsFileMigrationStatus, type SettingsSyncCommandImportResult, type SettingsSyncCommandSkipReason, type SettingsSyncDiscoveryResult, type SettingsSyncImportMode, type SettingsSyncImportResult, type SettingsSyncMcpServerImportResult, type SettingsSyncMcpServerSkipReason, type SettingsSyncPluginImportResult, type SettingsSyncPluginSkipReason, type SettingsSyncSelection, type SettingsSyncSkillImportResult, type SettingsSyncSkillSkipReason, type SettingsSyncSourceRootSummary, type SettingsSyncSourceScope, type SettingsSyncTaskImportResult
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: copyFile, cp, link, lstat, mkdir, readFile, readdir, symlink, writeFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join, relative, resolve
- outside yaml [STANDS crates/zc-libs/src/yaml.rs]: parse
- outside smol-toml [STANDS crates/zc-libs/src/toml.rs]: parse

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 22: copyFile 1, cp 3, link 1, lstat 1, mkdir 5, readFile 5, readdir 3, symlink 2, writeFile 1
- environment 5: homedir 1, process.env 2, process.platform 2

## packages/services/src/settings-sync/types.ts

(a) 30 lines; ledger id 2219; Rust file crates/zc-services/src/settings_sync/types.rs (skeleton)

(b) exports (kind name line):
- interface SettingsSyncSourceItem 3
- interface SettingsSyncSourceCategory 8
- interface SettingsSyncSourceDiscovery 13
- interface SettingsSyncImportTask 19
- interface SettingsSyncTaskResult 25

(c) leans on:
- packages/shared/src/settings-sync.ts -> crates/zc-shared/src/settings_sync.rs [ported]: type SettingsSyncAgent, type SettingsSyncCategory

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
