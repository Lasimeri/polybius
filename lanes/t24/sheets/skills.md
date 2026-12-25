# Port sheet: skills (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 1400 (service-order.tsv gives the node 1400 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/plugins/installed_plugin_roots.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 107.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/skills/skillDiscoveryWalk.ts (file layer 0)
2. packages/services/src/skills/skills.ts (file layer 1)
3. packages/services/src/skills/skillsService.ts (file layer 2)

## packages/services/src/skills/skillDiscoveryWalk.ts

(a) 107 lines; ledger id 2171; Rust file crates/zc-services/src/skills/skill_discovery_walk.rs (skeleton)

(b) exports (kind name line):
- interface WalkSkillMarkdownOptions 18
- function walkSkillMarkdownPaths 33
- constant MAX_SKILL_SCAN_DEPTH 11; passed on from packages/shared/src/skill-scan-policy.ts
- constant SKILL_FILE_NAME 11; passed on from packages/shared/src/skill-scan-policy.ts
- constant SKILL_SCAN_EXCLUDED_DIRECTORY_NAMES 11; passed on from packages/shared/src/skill-scan-policy.ts
- function shouldWalkSkillDirectoryEntry 11; passed on from packages/shared/src/skill-scan-policy.ts

(c) leans on:
- packages/shared/src/skill-scan-policy.ts -> crates/zc-shared/src/skill_scan_policy.rs [ported]: MAX_SKILL_SCAN_DEPTH, SKILL_FILE_NAME, SKILL_SCAN_EXCLUDED_DIRECTORY_NAMES, shouldWalkSkillDirectoryEntry
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readdir, realpath, stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 3: readdir 1, realpath 1, stat 1

## packages/services/src/skills/skills.ts

(a) 48 lines; ledger id 2172; Rust file crates/zc-services/src/skills/skills.rs (skeleton)

(b) exports (kind name line):
- interface ISkillsService 5
- constant ISkillsService 48

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/skills-types.ts -> crates/zc-shared/src/skills_types.rs [ported]: type SkillsListResult, type SkillsPromptContext
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider

(d) tests that import it (path, lines, cases):
- packages/ui/test/skillStore.test.ts, 210, 5
- packages/ui/test/skillStoreRefresh.test.ts, 121, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/skills/skillsService.ts

(a) 1245 lines; ledger id 2173; Rust file crates/zc-services/src/skills/skills_service.rs (skeleton)

(b) exports (kind name line):
- function createSkillsService 1027
- constant __INTERNAL__ 1241

(c) leans on:
- packages/services/src/plugins/installedPluginRoots.ts -> crates/zc-services/src/plugins/installed_plugin_roots.rs [skeleton]: readInstalledPluginRoots
- packages/services/src/skills/skillDiscoveryWalk.ts -> crates/zc-services/src/skills/skill_discovery_walk.rs [skeleton]: walkSkillMarkdownPaths
- packages/services/src/skills/skills.ts -> crates/zc-services/src/skills/skills.rs [skeleton]: type ISkillsService
- packages/shared/src/plugin-marketplaces.ts -> crates/zc-shared/src/plugin_marketplaces.rs [ported]: DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS
- packages/shared/src/skill-scan-policy.ts -> crates/zc-shared/src/skill_scan_policy.rs [ported]: SKILL_FILE_NAME
- packages/shared/src/skills-types.ts -> crates/zc-shared/src/skills_types.rs [ported]: type SkillDiagnostic, type SkillMetadata, type SkillScope, type SkillSummary, type SkillsCapability, type SkillsListResult, type SkillsPromptContext
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeProvider
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, appendFile, cp, mkdir, readFile, readdir, realpath, rm, writeFile
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: Dirent, existsSync
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, isAbsolute, join, relative, resolve, sep
- outside yaml [STANDS crates/zc-libs/src/yaml.rs]: parse

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 21: access 1, appendFile 1, cp 1, existsSync 1, mkdir 3, readFile 5, readdir 2, realpath 4, rm 2, writeFile 1
- environment 4: homedir 1, process.env 3
- clock 1: Date.now 1
