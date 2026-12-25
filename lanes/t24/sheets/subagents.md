# Port sheet: subagents (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 7, lines: 2023 (service-order.tsv gives the node 2023 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/fs/atomic_file_utils.rs); 1 outside modules with no replacement (chokidar).
- Lines of files that wait on neither (through this directory's own files too): 513.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/subagents/subagentMarkdown.ts (file layer 0)
2. packages/services/src/subagents/subagentModelSelection.ts (file layer 0)
3. packages/services/src/subagents/subagentStorage.ts (file layer 0)
4. packages/services/src/subagents/subagents.ts (file layer 1)
5. packages/services/src/subagents/subagentConfigScope.ts (file layer 2)
6. packages/services/src/subagents/subagentRuntimeConfig.ts (file layer 3)
7. packages/services/src/subagents/subagentsService.ts (file layer 4)

## packages/services/src/subagents/subagentConfigScope.ts

(a) 343 lines; ledger id 1970; Rust file crates/zc-services/src/subagents/subagent_config_scope.rs (skeleton)

(b) exports (kind name line):
- type SubagentFileChanges 11
- interface SubagentConfigLoadContext 12
- function createSubagentConfigScope 43

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- outside chokidar [NONE FOUND]: FSWatcher, watch
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat, watch
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, resolve
- outside node:timers/promises [STANDS crates/zc-rt/src/ctx.rs]: setTimeout

(d) tests that import it (path, lines, cases):
- packages/services/test/subagentRuntimeConfig.test.ts, 697, 18

(e) what it does to the world (calls):
- file system 4: stat 2, watch 1, watchDirectory 1
- timers 2: delay 1, setTimeout 1
- clock 3: performance.now 3

## packages/services/src/subagents/subagentMarkdown.ts

(a) 435 lines; ledger id 1971; Rust file crates/zc-services/src/subagents/subagent_markdown.rs (skeleton)

(b) exports (kind name line):
- interface ParseSubagentMarkdownInput 34
- interface ParseSubagentMarkdownResult 40
- function parseSubagentMarkdown 45
- function serializeSubagentMarkdown 112

(c) leans on:
- packages/shared/src/subagent-markdown-selection.ts -> crates/zc-shared/src/subagent_markdown_selection.rs [ported]: formatSubagentMarkdownModel, parseSubagentMarkdownSelection
- packages/shared/src/subagents-types.ts -> crates/zc-shared/src/subagents_types.rs [ported]: createAgentStateId, type AgentColor, type AgentDiagnostic, type AgentPermissionMode, type AgentScope, type AgentSummary, type SubAgentConfig
- outside yaml [STANDS crates/zc-libs/src/yaml.rs]: parse, stringify

(d) tests that import it (path, lines, cases):
- packages/services/test/subagentSelectionAuthority.test.ts, 17, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/subagents/subagentModelSelection.ts

(a) 13 lines; ledger id 1972; Rust file crates/zc-services/src/subagents/subagent_model_selection.rs (skeleton)

(b) exports (kind name line):
- function normalizeSubagentModelSelection 3

(c) leans on:
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema, type ModelSelection

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/subagents/subagentRuntimeConfig.ts

(a) 230 lines; ledger id 1973; Rust file crates/zc-services/src/subagents/subagent_runtime_config.rs (skeleton)

(b) exports (kind name line):
- function createSubagentRuntimeConfigCache 89

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/subagents/subagentConfigScope.ts -> crates/zc-services/src/subagents/subagent_config_scope.rs [skeleton]: createSubagentConfigScope, type SubagentConfigLoadContext, type SubagentFileChanges
- packages/shared/src/subagent-profile-parser.ts -> crates/zc-shared/src/subagent_profile_parser.rs [ported]: parseAgentProfileFromMarkdown
- packages/shared/src/subagent-runtime-config.ts -> crates/zc-shared/src/subagent_runtime_config.rs [ported]: resolveSubagentRuntimeProfiles, type SubagentRuntimeConfig, type SubagentRuntimeState
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile, readdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/subagentRuntimeConfig.test.ts, 697, 18

(e) what it does to the world (calls):
- file system 2: readFile 1, readdir 1
- timers 1: setTimeout 1

## packages/services/src/subagents/subagentStorage.ts

(a) 65 lines; ledger id 1974; Rust file crates/zc-services/src/subagents/subagent_storage.rs (skeleton)

(b) exports (kind name line):
- interface SubagentStorageOptions 7
- function resolveUserHomeDir 11
- function resolveUserSubagentRoot 19
- function resolveWorkspaceSubagentRoot 23
- function resolveSubagentStateFile 27
- function resolveZCodeStorageRoot 31
- function resolveConfigPath 41

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readFile 1
- environment 3: homedir 1, process.env 2

## packages/services/src/subagents/subagents.ts

(a) 45 lines; ledger id 1975; Rust file crates/zc-services/src/subagents/subagents.rs (skeleton)

(b) exports (kind name line):
- interface ISubagentsService 15
- constant ISubagentsService 43

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/subagents-types.ts -> crates/zc-shared/src/subagents_types.rs [ported]: type AgentCreateParams, type AgentDeleteParams, type AgentSummary, type AgentUpdateParams, type AgentsListResult, type BuiltInSubagentModelOverrideParams, type PluginSubagentModelOverrideParams, type SubagentsListMode
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider

(d) tests that import it (path, lines, cases):
- packages/ui/test/subagentsStore.test.ts, 144, 2
- packages/ui/test/workspaceCatalogContextStores.test.ts, 67, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/subagents/subagentsService.ts

(a) 892 lines; ledger id 1976; Rust file crates/zc-services/src/subagents/subagents_service.rs (skeleton)

(b) exports (kind name line):
- function createSubagentsService 554

(c) leans on:
- packages/services/src/fs/atomicFileUtils.ts -> crates/zc-services/src/fs/atomic_file_utils.rs [skeleton]: atomicWriteText
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/subagents/subagentMarkdown.ts -> crates/zc-services/src/subagents/subagent_markdown.rs [skeleton]: parseSubagentMarkdown, serializeSubagentMarkdown
- packages/services/src/subagents/subagentModelSelection.ts -> crates/zc-services/src/subagents/subagent_model_selection.rs [skeleton]: normalizeSubagentModelSelection
- packages/services/src/subagents/subagentRuntimeConfig.ts -> crates/zc-services/src/subagents/subagent_runtime_config.rs [skeleton]: createSubagentRuntimeConfigCache
- packages/services/src/subagents/subagentStorage.ts -> crates/zc-services/src/subagents/subagent_storage.rs [skeleton]: resolveSubagentStateFile, resolveUserHomeDir, resolveUserSubagentRoot, resolveWorkspaceSubagentRoot, resolveZCodeStorageRoot, type SubagentStorageOptions
- packages/services/src/subagents/subagents.ts -> crates/zc-services/src/subagents/subagents.rs [skeleton]: type ISubagentsService
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: modelSelectionSchema
- packages/shared/src/node/officialPluginCache.ts -> crates/zc-shared/src/node/official_plugin_cache.rs [ported]: scanOfficialPluginCacheRoots
- packages/shared/src/node/subagentMarkdownMigration.ts -> crates/zc-shared/src/node/subagent_markdown_migration.rs [ported]: migrateSubagentStateFile, migrateUserSubagentMarkdown
- packages/shared/src/plugin-marketplaces.ts -> crates/zc-shared/src/plugin_marketplaces.rs [ported]: DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS, ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID
- packages/shared/src/subagent-runtime-config.ts -> crates/zc-shared/src/subagent_runtime_config.rs [ported]: type SubagentRuntimeConfig
- packages/shared/src/subagents-types.ts -> crates/zc-shared/src/subagents_types.rs [ported]: createAgentStateId, createPluginAgentStateId, parsePluginSubagentModelSelectionOverrides, type AgentCreateParams, type AgentDeleteParams, type AgentDiagnostic, type AgentScope, type AgentSummary, type AgentUpdateParams, type AgentsCapability, type AgentsListResult, type BuiltInSubagentModelOverrideParams, type BuiltInSubagentModelSelectionOverrides, type PluginSubagentModelOverrideParams, type PluginSubagentModelSelectionOverrides, type SubAgentConfig, type SubagentsListMode
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, lstat, mkdir, readFile, readdir, rm, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, isAbsolute, join, relative, resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 17: access 1, lstat 1, mkdir 4, readFile 6, readdir 1, rm 2, writeFile 2
- database 1: .prepare 1
- environment 1: process.env 1
