# Port sheet: plugin-sync (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 1549 (service-order.tsv gives the node 1549 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/remote_sync/remote_sync_write_access.rs); 2 outside modules with no replacement (node:util, node:zlib).
- Lines of files that wait on neither (through this directory's own files too): 43.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/plugin-sync/pluginSyncPath.ts (file layer 0)
2. packages/services/src/plugin-sync/pluginSync.ts (file layer 1)
3. packages/services/src/plugin-sync/pluginSyncArchive.ts (file layer 1)
4. packages/services/src/plugin-sync/pluginSyncService.ts (file layer 2)

## packages/services/src/plugin-sync/pluginSync.ts

(a) 44 lines; ledger id 1869; Rust file crates/zc-services/src/plugin_sync/plugin_sync.rs (skeleton)

(b) exports (kind name line):
- interface IPluginSyncService 11
- constant IPluginSyncService 42

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/plugin-sync.ts -> crates/zc-shared/src/plugin_sync.rs [ported]: type PluginSyncArchiveExportResult, type PluginSyncCandidateListResult, type PluginSyncImportResult, type PluginSyncRemoteStatusResult
- packages/shared/src/remote-sync.ts -> crates/zc-shared/src/remote_sync.rs [ported]: type RemoteSyncWriteAccessResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-sync/pluginSyncPath.ts

(a) 43 lines; ledger id 1871; Rust file crates/zc-services/src/plugin_sync/plugin_sync_path.rs (skeleton)

(b) exports (kind name line):
- function normalizePluginSyncRelativePath 7
- function resolvePluginSyncPathWithin 25

(c) leans on:
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, posix, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-sync/pluginSyncArchive.ts

(a) 317 lines; ledger id 1870; Rust file crates/zc-services/src/plugin_sync/plugin_sync_archive.rs (skeleton)

(b) exports (kind name line):
- constant PLUGIN_SYNC_METADATA_ARCHIVE_PATH 12
- type PluginSyncArchiveEntry 14
- interface PluginSyncArchiveMetadata 26
- interface PluginSyncArchiveExtractOptions 39
- function createPluginSyncArchive 43
- function extractPluginSyncArchive 72

(c) leans on:
- packages/services/src/plugin-sync/pluginSyncPath.ts -> crates/zc-services/src/plugin_sync/plugin_sync_path.rs [skeleton]: normalizePluginSyncRelativePath, resolvePluginSyncPathWithin
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: chmod, lstat, mkdir, readFile, readdir, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join, posix, resolve
- outside node:util [NONE FOUND]: promisify
- outside node:zlib [NONE FOUND]: gunzip, gzip

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 8: chmod 1, lstat 1, mkdir 3, readFile 1, readdir 1, writeFile 1
- environment 1: process.platform 1
- clock 1: Date.now 1

## packages/services/src/plugin-sync/pluginSyncService.ts

(a) 1145 lines; ledger id 1872; Rust file crates/zc-services/src/plugin_sync/plugin_sync_service.rs (skeleton)

(b) exports (kind name line):
- function createPluginSyncService 83

(c) leans on:
- packages/services/src/plugin-sync/pluginSync.ts -> crates/zc-services/src/plugin_sync/plugin_sync.rs [skeleton]: type IPluginSyncService
- packages/services/src/plugin-sync/pluginSyncArchive.ts -> crates/zc-services/src/plugin_sync/plugin_sync_archive.rs [skeleton]: PLUGIN_SYNC_METADATA_ARCHIVE_PATH, createPluginSyncArchive, extractPluginSyncArchive, type PluginSyncArchiveMetadata
- packages/services/src/plugin-sync/pluginSyncPath.ts -> crates/zc-services/src/plugin_sync/plugin_sync_path.rs [skeleton]: normalizePluginSyncRelativePath, resolvePluginSyncPathWithin
- packages/services/src/remote-sync/remoteSyncWriteAccess.ts -> crates/zc-services/src/remote_sync/remote_sync_write_access.rs [skeleton]: checkRemoteSyncDirectoriesWriteAccess
- packages/shared/src/plugin-sync.ts -> crates/zc-shared/src/plugin_sync.rs [ported]: type PluginSyncCandidate, type PluginSyncComponentType, type PluginSyncImportResult, type PluginSyncRemoteStatus
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: cp, lstat, mkdir, readFile, readdir, realpath, rename, rm, writeFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir, tmpdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, isAbsolute, join, resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 33: cp 2, existsSync 6, lstat 4, mkdir 3, readFile 6, readdir 2, realpath 3, rename 2, rm 4, writeFile 1
- environment 5: homedir 1, process.env 2, tmpdir 2
