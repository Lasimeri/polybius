# Port sheet: file (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 1337 (service-order.tsv gives the node 1337 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 613.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/file/workspaceFileMentionFilter.ts (file layer 0)
2. packages/services/src/file/workspaceFileSearch.ts (file layer 0)
3. packages/services/src/file/file.ts (file layer 1)
4. packages/services/src/file/workspaceFileIgnore.ts (file layer 2)
5. packages/services/src/file/fileService.ts (file layer 3)

## packages/services/src/file/file.ts

(a) 82 lines; ledger id 1911; Rust file crates/zc-services/src/file/file.rs (skeleton)

(b) exports (kind name line):
- interface WorkspaceFileSearchParams 12
- interface IFileService 21
- constant IFileService 82

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileBinaryPreview, type FileEntry, type FileMediaPreview, type FileStat, type FileTextSlice, type WorkspaceFileEntry

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteMediaPreviewProxy.test.ts, 370, 11
- packages/desktop/test/remoteWorkspacePreparation.test.ts, 256, 6
- packages/services/test/mediaPreviewService.test.ts, 91, 4
- packages/ui/test/workspaceFileSearchSection.test.ts, 82, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/file/workspaceFileIgnore.ts

(a) 434 lines; ledger id 1913; Rust file crates/zc-services/src/file/workspace_file_ignore.rs (skeleton)

(b) exports (kind name line):
- constant WORKSPACE_FILE_SEARCH_IGNORE_FILE_NAME 19
- type WorkspaceFileSearchIgnoreRulesSource 24
- interface WorkspaceFileSearchIgnoreRules 32
- interface WorkspaceFileSearchIgnoreContent 37
- constant WORKSPACE_FILE_SEARCH_IGNORE_SYNC_MARKER 93
- constant WORKSPACE_FILE_SEARCH_IGNORE_DEFAULTS_MARKER 95
- function buildWorkspaceFileSearchIgnoreTemplate 132
- function syncWorkspaceFileSearchIgnoreFromGitignore 187
- function resetWorkspaceFileSearchIgnoreDefaults 216
- function loadWorkspaceFileSearchIgnoreRules 291
- function isWorkspaceFileSearchPathIgnored 375
- function readWorkspaceFileSearchIgnore 386
- type WorkspaceFileSearchIgnoreTransform 403
- function transformWorkspaceFileSearchIgnore 410
- function writeWorkspaceFileSearchIgnore 428

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: open, readFile, rename, rm
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, resolve
- outside ignore [STANDS crates/zc-libs/src/ignore.rs]: Ignore, default

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 4: open 1, readFile 1, rename 1, rm 1
- environment 1: process.pid 1
- clock 1: Date.now 1

## packages/services/src/file/workspaceFileMentionFilter.ts

(a) 138 lines; ledger id 1914; Rust file crates/zc-services/src/file/workspace_file_mention_filter.rs (skeleton)

(b) exports (kind name line):
- interface WorkspaceFileSearchEntry 64
- interface WorkspaceFileSearchDecision 71
- interface WorkspaceFileSearchFilterContext 76
- interface WorkspaceFileSearchFilter 90
- constant defaultWorkspaceFileSearchFilter 122

(c) leans on:
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: extname

(d) tests that import it (path, lines, cases):
- packages/services/test/workspaceFileMentionFilter.test.ts, 90, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/file/workspaceFileSearch.ts

(a) 41 lines; ledger id 1915; Rust file crates/zc-services/src/file/workspace_file_search.rs (skeleton)

(b) exports (kind name line):
- function buildHostFileSearchCandidates 11
- function searchHostFileCandidates 25

(c) leans on:
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type WorkspaceFileEntry
- NO LEDGER ROW: packages/shared/src/workspaceFileEntriesCodec.ts: unpackWorkspaceFileEntries
- NO LEDGER ROW: packages/shared/src/workspaceFileSearch.ts: filterWorkspaceFileSearchCandidates, mapWorkspaceFileEntriesToSearchCandidates, type WorkspaceFileSearchCandidate
- outside node:timers/promises [STANDS crates/zc-rt/src/ctx.rs]: setImmediate

(d) tests that import it (path, lines, cases):
- packages/services/test/hostFileSearchCandidates.test.ts, 50, 1

(e) what it does to the world (calls):
- timers 2: setImmediate 2

## packages/services/src/file/fileService.ts

(a) 642 lines; ledger id 1912; Rust file crates/zc-services/src/file/file_service.rs (skeleton)

(b) exports (kind name line):
- function isSkippableWorkspaceFileListError 118
- class FileExistenceCache 128; public methods: get, set, size
- interface CreateFileServiceOptions 197
- function createFileService 228

(c) leans on:
- packages/services/src/file/file.ts -> crates/zc-services/src/file/file.rs [skeleton]: type IFileService, type WorkspaceFileSearchParams
- packages/services/src/file/workspaceFileIgnore.ts -> crates/zc-services/src/file/workspace_file_ignore.rs [skeleton]: WORKSPACE_FILE_SEARCH_IGNORE_FILE_NAME, isWorkspaceFileSearchPathIgnored, loadWorkspaceFileSearchIgnoreRules, readWorkspaceFileSearchIgnore, transformWorkspaceFileSearchIgnore, writeWorkspaceFileSearchIgnore
- packages/services/src/file/workspaceFileMentionFilter.ts -> crates/zc-services/src/file/workspace_file_mention_filter.rs [skeleton]: defaultWorkspaceFileSearchFilter, type WorkspaceFileSearchFilter
- packages/services/src/file/workspaceFileSearch.ts -> crates/zc-services/src/file/workspace_file_search.rs [skeleton]: buildHostFileSearchCandidates, searchHostFileCandidates
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getConversationWorkspaceDir
- packages/shared/src/media-preview.ts -> crates/zc-shared/src/media_preview.rs [ported]: getMediaPreviewFormat
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type FileBinaryPreview, type FileEntry, type FileMediaPreview, type FileTextSlice, type WorkspaceFileEntry
- NO LEDGER ROW: packages/shared/src/workspaceFileEntriesCodec.ts: packWorkspaceFileEntries
- NO LEDGER ROW: packages/shared/src/workspaceFileSearch.ts: WORKSPACE_FILE_SEARCH_DISPLAY_CAP
- outside node:fs (types only) [PARTLY crates/zc-libs/src/fsx.rs]: Dirent
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, open, readFile, readdir, realpath, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: extname, join, relative, sep

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteWorkspacePreparation.test.ts, 256, 6
- packages/services/test/workspaceFileSearch.test.ts, 183, 8

(e) what it does to the world (calls):
- file system 24: mkdir 3, open 2, readFile 2, readdir 3, realpath 1, stat 13
- environment 2: homedir 2
- clock 4: Date.now 4
