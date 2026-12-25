# Port sheet: skill-sync (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 940 (service-order.tsv gives the node 940 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 3 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/remote_sync/remote_sync_write_access.rs, crates/zc-services/src/skills/skill_discovery_walk.rs); 3 outside modules with no replacement (node:stream, node:util, node:zlib).
- Lines of files that wait on neither (through this directory's own files too): 63.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/skill-sync/skillSyncErrors.ts (file layer 0)
2. packages/services/src/skill-sync/skillSyncPath.ts (file layer 0)
3. packages/services/src/skill-sync/skillSync.ts (file layer 1)
4. packages/services/src/skill-sync/skillSyncArchive.ts (file layer 1)
5. packages/services/src/skill-sync/skillSyncService.ts (file layer 2)

## packages/services/src/skill-sync/skillSync.ts

(a) 30 lines; ledger id 2220; Rust file crates/zc-services/src/skill_sync/skill_sync.rs (skeleton)

(b) exports (kind name line):
- interface ISkillSyncService 11
- constant ISkillSyncService 28

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/remote-sync.ts -> crates/zc-shared/src/remote_sync.rs [ported]: type RemoteSyncWriteAccessResult
- packages/shared/src/skill-sync.ts -> crates/zc-shared/src/skill_sync.rs [ported]: type SkillSyncArchiveExportResult, type SkillSyncCandidateListResult, type SkillSyncImportResult, type SkillSyncRemoteStatusResult

(d) tests that import it (path, lines, cases):
- packages/ui/test/remoteSkillSyncDialog.test.ts, 573, 17

(e) what it does to the world (calls):
- none counted

## packages/services/src/skill-sync/skillSyncErrors.ts

(a) 20 lines; ledger id 2222; Rust file crates/zc-services/src/skill_sync/skill_sync_errors.rs (skeleton)

(b) exports (kind name line):
- interface SkillSyncSizeLimitError 5
- function createSkillSyncSizeLimitError 10

(c) leans on:
- packages/shared/src/skill-sync.ts -> crates/zc-shared/src/skill_sync.rs [ported]: SKILL_SYNC_SIZE_LIMIT_ERROR_CODE, type SkillSyncSizeLimitErrorData

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/skill-sync/skillSyncPath.ts

(a) 43 lines; ledger id 2223; Rust file crates/zc-services/src/skill_sync/skill_sync_path.rs (skeleton)

(b) exports (kind name line):
- function normalizeSkillSyncRelativePath 7
- function resolveSkillSyncPathWithin 25

(c) leans on:
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, posix, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/skill-sync/skillSyncArchive.ts

(a) 338 lines; ledger id 2221; Rust file crates/zc-services/src/skill_sync/skill_sync_archive.rs (skeleton)

(b) exports (kind name line):
- interface SkillSyncArchiveEntry 13
- interface SkillSyncArchiveExtractOptions 18
- function createSkillSyncArchive 22
- function extractSkillSyncArchive 33

(c) leans on:
- packages/services/src/skill-sync/skillSyncErrors.ts -> crates/zc-services/src/skill_sync/skill_sync_errors.rs [skeleton]: createSkillSyncSizeLimitError
- packages/services/src/skill-sync/skillSyncPath.ts -> crates/zc-services/src/skill_sync/skill_sync_path.rs [skeleton]: normalizeSkillSyncRelativePath, resolveSkillSyncPathWithin
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, mkdir, readFile, readdir, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join, posix, resolve
- outside node:stream [NONE FOUND]: Readable
- outside node:util [NONE FOUND]: promisify
- outside node:zlib [NONE FOUND]: createGunzip, gzip

(d) tests that import it (path, lines, cases):
- packages/services/test/skillSyncArchive.test.ts, 99, 5

(e) what it does to the world (calls):
- file system 7: lstat 1, mkdir 3, readFile 1, readdir 1, writeFile 1

## packages/services/src/skill-sync/skillSyncService.ts

(a) 509 lines; ledger id 2224; Rust file crates/zc-services/src/skill_sync/skill_sync_service.rs (skeleton)

(b) exports (kind name line):
- function createSkillSyncService 29

(c) leans on:
- packages/services/src/remote-sync/remoteSyncWriteAccess.ts -> crates/zc-services/src/remote_sync/remote_sync_write_access.rs [skeleton]: checkRemoteSyncDirectoryWriteAccess
- packages/services/src/skill-sync/skillSync.ts -> crates/zc-services/src/skill_sync/skill_sync.rs [skeleton]: type ISkillSyncService
- packages/services/src/skill-sync/skillSyncArchive.ts -> crates/zc-services/src/skill_sync/skill_sync_archive.rs [skeleton]: createSkillSyncArchive, extractSkillSyncArchive
- packages/services/src/skill-sync/skillSyncErrors.ts -> crates/zc-services/src/skill_sync/skill_sync_errors.rs [skeleton]: createSkillSyncSizeLimitError
- packages/services/src/skill-sync/skillSyncPath.ts -> crates/zc-services/src/skill_sync/skill_sync_path.rs [skeleton]: normalizeSkillSyncRelativePath, resolveSkillSyncPathWithin
- packages/services/src/skills/skillDiscoveryWalk.ts -> crates/zc-services/src/skills/skill_discovery_walk.rs [skeleton]: walkSkillMarkdownPaths
- packages/shared/src/skill-scan-policy.ts -> crates/zc-shared/src/skill_scan_policy.rs [ported]: MAX_SKILL_SCAN_DEPTH, shouldWalkSkillDirectoryEntry
- packages/shared/src/skill-sync.ts -> crates/zc-shared/src/skill_sync.rs [ported]: type SkillSyncArchiveExportResult, type SkillSyncCandidate, type SkillSyncCandidateListResult, type SkillSyncImportResult, type SkillSyncRemoteStatusResult
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: cp, lstat, mkdir, readFile, readdir, realpath, rm, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join, relative
- outside yaml [STANDS crates/zc-libs/src/yaml.rs]: parse

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 21: cp 1, existsSync 6, lstat 1, mkdir 3, readFile 1, readdir 3, realpath 3, rm 1, stat 2
- environment 3: homedir 1, process.env 2
