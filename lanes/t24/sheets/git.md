# Port sheet: git (file layers 0 to 6)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 15, lines: 4778 (service-order.tsv gives the node 4778 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 4233.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/git/config.ts (file layer 0)
2. packages/services/src/git/repo/gitCliTypes.ts (file layer 0)
3. packages/services/src/git/git.ts (file layer 1)
4. packages/services/src/git/gitCheckpoint.ts (file layer 1)
5. packages/services/src/git/commitMessageFileScope.ts (file layer 1)
6. packages/services/src/git/providers/gitEnvironmentProvider.ts (file layer 1)
7. packages/services/src/git/repo/gitCheckpointHelpers.ts (file layer 1)
8. packages/services/src/git/repo/gitCheckpointStore.ts (file layer 1)
9. packages/services/src/git/providers/gitCommandProvider.ts (file layer 2)
10. packages/services/src/git/gitCommitMessageGenerator.ts (file layer 2)
11. packages/services/src/git/repo/gitCliHelpers.ts (file layer 3)
12. packages/services/src/git/repo/gitCliRepo.ts (file layer 4)
13. packages/services/src/git/gitService.ts (file layer 5)
14. packages/services/src/git/repo/gitCheckpointRepo.ts (file layer 5)
15. packages/services/src/git/gitCheckpointService.ts (file layer 6)

## packages/services/src/git/config.ts

(a) 132 lines; ledger id 1928; Rust file crates/zc-services/src/git/config.rs (skeleton)

(b) exports (kind name line):
- constant DEFAULT_GIT_DISCOVERY_TIMEOUT_MS 3
- constant DEFAULT_GIT_COMMAND_TIMEOUT_MS 4
- constant DEFAULT_GIT_PUSH_TIMEOUT_MS 7
- constant DEFAULT_GIT_DIFF_TIMEOUT_MS 8
- constant DEFAULT_GIT_OUTPUT_BYTES 9
- constant DEFAULT_GIT_PUSH_OUTPUT_BYTES 12
- constant DEFAULT_GIT_DIFF_BYTES 13
- constant GIT_UNTRACKED_STAT_MAX_BYTES 14
- constant GIT_UNTRACKED_STAT_CHUNK_BYTES 15
- constant GIT_UNTRACKED_STAT_CONCURRENCY 16
- function getGitBinaryCandidates 53
- function getGitCommandEnv 62
- function getGitNullDevicePath 85
- function normalizeGitPath 89
- function normalizeWorkspaceInRepoPath 93
- function isPathInWorkspaceScope 100
- function toWorkspaceRelativeGitPath 115

(c) leans on:
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCliRepo.test.ts, 472, 11

(e) what it does to the world (calls):
- environment 9: process.env 7, process.platform 2

## packages/services/src/git/commitMessageFileScope.ts

(a) 97 lines; ledger id 1927; Rust file crates/zc-services/src/git/commit_message_file_scope.rs (skeleton)

(b) exports (kind name line):
- function filterCommitMessageFilesByCurrentSession 83

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: normalizeGitPath, normalizeWorkspaceInRepoPath
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitFileChange
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, relative

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/git.ts

(a) 55 lines; ledger id 1929; Rust file crates/zc-services/src/git/git.rs (skeleton)

(b) exports (kind name line):
- interface IGitService 32
- constant IGitService 55

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitBranchComparison, type GitBranchMutationResult, type GitChangesRequest, type GitCommitGraphRequest, type GitCommitGraphResult, type GitCommitRequest, type GitCommitResult, type GitCreateBranchRequest, type GitDiffQuery, type GitDiffResult, type GitDiscardPathsRequest, type GitFileChange, type GitGenerateCommitMessageRequest, type GitGenerateCommitMessageResult, type GitIdentity, type GitIgnoredPathsRequest, type GitLocalBranchListResult, type GitPathMutationRequest, type GitPushRequest, type GitPushResult, type GitRefreshRequest, type GitRefreshResult, type GitRepositoryRequest, type GitRepositorySummary, type GitSwitchBranchRequest, type GitWorkspaceRepositoryInfo

(d) tests that import it (path, lines, cases):
- packages/ui/test/workspaceFileTree.test.ts, 932, 43

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/gitCheckpoint.ts

(a) 22 lines; ledger id 1930; Rust file crates/zc-services/src/git/git_checkpoint.rs (skeleton)

(b) exports (kind name line):
- interface IGitCheckpointService 13
- constant IGitCheckpointService 20

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCheckpointDiff, type GitCheckpointDiffQuery, type GitCheckpointMeta, type GitCheckpointRequest, type GitCheckpointRestoreQuery, type GitCheckpointRestoreResult, type GitRepositoryRequest

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/gitCommitMessageGenerator.ts

(a) 356 lines; ledger id 1932; Rust file crates/zc-services/src/git/git_commit_message_generator.rs (skeleton)

(b) exports (kind name line):
- interface GitCommitMessageCurrentModelProvider 23
- interface GitCommitMessageTextGenerator 30
- interface GitCommitMessageGeneratorOptions 40
- class GitCommitMessageGenerationError 46; public methods: constructor
- class GitCommitMessageGenerator 57; public methods: constructor, generate

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCommitMessageConversationContext, type GitDiffResult, type GitFileChange
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type Locale
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceGenerateTextParams

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCommitMessageGenerator.test.ts, 267, 8
- packages/services/test/gitService.test.ts, 921, 18

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/providers/gitEnvironmentProvider.ts

(a) 65 lines; ledger id 1935; Rust file crates/zc-services/src/git/providers/git_environment_provider.rs (skeleton)

(b) exports (kind name line):
- interface GitEnvironmentProvider 8
- function createGitEnvironmentProvider 37

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: DEFAULT_GIT_DISCOVERY_TIMEOUT_MS, getGitBinaryCandidates, getGitCommandEnv
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: spawn

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCommandProvider.test.ts, 155, 3

(e) what it does to the world (calls):
- child processes 1: spawn 1
- timers 1: setTimeout 1

## packages/services/src/git/providers/gitCommandProvider.ts

(a) 238 lines; ledger id 1934; Rust file crates/zc-services/src/git/providers/git_command_provider.rs (skeleton)

(b) exports (kind name line):
- interface GitCommandExecutionOptions 8
- interface GitCommandExecutionResult 16
- interface GitCommandProvider 34
- function createGitCommandProvider 69

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: DEFAULT_GIT_COMMAND_TIMEOUT_MS, DEFAULT_GIT_OUTPUT_BYTES
- packages/services/src/git/providers/gitEnvironmentProvider.ts -> crates/zc-services/src/git/providers/git_environment_provider.rs [skeleton]: createGitEnvironmentProvider, type GitEnvironmentProvider
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: ChildProcess, spawn

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCliRepo.test.ts, 472, 11
- packages/services/test/gitCommandProvider.test.ts, 155, 3

(e) what it does to the world (calls):
- child processes 2: spawn 2
- timers 3: setTimeout 3
- environment 1: process.platform 1
- clock 3: Date.now 3

## packages/services/src/git/repo/gitCheckpointHelpers.ts

(a) 207 lines; ledger id 1936; Rust file crates/zc-services/src/git/repo/git_checkpoint_helpers.rs (skeleton)

(b) exports (kind name line):
- function toAbsolutePath 20
- function getWorkspacePathspec 24
- function getCheckpointRefName 28
- function parseNameStatus 47
- function parseNumstat 84
- function parseLsTree 118
- function mergeCheckpointDiff 141
- function buildAffectedRepoPaths 173
- function buildCheckpointEnv 184
- function removeFileIfExists 194
- function normalizeAffectedRepoPath 205

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: normalizeGitPath, toWorkspaceRelativeGitPath
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getWorkspaceHash
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCheckpointDiff, type GitCheckpointFileDiff
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: rm
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: rm 1

## packages/services/src/git/repo/gitCheckpointStore.ts

(a) 98 lines; ledger id 1938; Rust file crates/zc-services/src/git/repo/git_checkpoint_store.rs (skeleton)

(b) exports (kind name line):
- class GitCheckpointStore 23; public methods: constructor, delete, load, save

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir, getWorkspaceHash
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCheckpointMeta
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, rename, rm, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 5: mkdir 1, readFile 1, rename 1, rm 1, writeFile 1
- environment 1: process.pid 1
- clock 1: Date.now 1

## packages/services/src/git/repo/gitCliTypes.ts

(a) 119 lines; ledger id 1941; Rust file crates/zc-services/src/git/repo/git_cli_types.rs (skeleton)

(b) exports (kind name line):
- interface GitLineStat 14
- interface GitStatusEntry 21
- interface GitBranchComparisonChange 31
- interface GitResolvedRepository 39
- interface GitStatusSnapshot 48
- interface GitBranchComparisonSnapshot 57
- interface GitCommitGraphSnapshot 65
- interface GitCliRepo 71
- function createEmptySummary 104

(c) leans on:
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitBranchMutationResult, type GitChangeKind, type GitCommitGraphCommit, type GitDiffQuery, type GitDiffResult, type GitIdentity, type GitLocalBranchListResult, type GitPushResult, type GitRepositorySummary, type GitWorkspaceRepositoryInfo

(d) tests that import it (path, lines, cases):
- packages/services/test/gitService.test.ts, 921, 18
- packages/services/test/gitUntrackedStats.test.ts, 169, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/repo/gitCliHelpers.ts

(a) 717 lines; ledger id 1939; Rust file crates/zc-services/src/git/repo/git_cli_helpers.rs (skeleton)

(b) exports (kind name line):
- function toInvalidBranchNameIssue 56
- function parseGitBranchMutationIssues 64
- function ensureGitCommandSucceeded 169
- function isNotRepositoryResult 205
- function isMissingWorkingDirectoryResult 210
- function parseStatusPorcelain 244
- function inferKindFromNumstat 370
- function parseNumstat 386
- function buildUntrackedStats 455
- function fileExists 489
- function buildUntrackedTextDiffResult 522
- function toDiffResult 585
- function parseGitConfigValue 660
- function normalizeInputPath 683
- function ensureRepositoryAvailable 704

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: GIT_UNTRACKED_STAT_CHUNK_BYTES, GIT_UNTRACKED_STAT_CONCURRENCY, GIT_UNTRACKED_STAT_MAX_BYTES, normalizeGitPath
- packages/services/src/git/providers/gitCommandProvider.ts -> crates/zc-services/src/git/providers/git_command_provider.rs [skeleton]: type GitCommandExecutionResult
- packages/services/src/git/repo/gitCliTypes.ts -> crates/zc-services/src/git/repo/git_cli_types.rs [skeleton]: type GitLineStat, type GitResolvedRepository, type GitStatusEntry
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitBranchMutationIssue, type GitChangeKind, type GitDiffResult, type GitHeadRefType
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: access, open, readFile, realpath, stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- packages/services/test/gitUntrackedStats.test.ts, 169, 5

(e) what it does to the world (calls):
- file system 5: access 1, open 1, readFile 1, realpath 1, stat 1

## packages/services/src/git/repo/gitCliRepo.ts

(a) 1711 lines; ledger id 1940; Rust file crates/zc-services/src/git/repo/git_cli_repo.rs (skeleton)

(b) exports (kind name line):
- function createGitCliRepo 539
- interface GitBranchComparisonChange 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitBranchComparisonSnapshot 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitCliRepo 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitLineStat 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitResolvedRepository 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitStatusEntry 62; passed on from packages/services/src/git/repo/gitCliTypes.ts
- interface GitStatusSnapshot 62; passed on from packages/services/src/git/repo/gitCliTypes.ts

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: DEFAULT_GIT_COMMAND_TIMEOUT_MS, DEFAULT_GIT_DIFF_BYTES, DEFAULT_GIT_DIFF_TIMEOUT_MS, DEFAULT_GIT_OUTPUT_BYTES, DEFAULT_GIT_PUSH_OUTPUT_BYTES, DEFAULT_GIT_PUSH_TIMEOUT_MS, getGitNullDevicePath, normalizeGitPath, normalizeWorkspaceInRepoPath
- packages/services/src/git/providers/gitCommandProvider.ts -> crates/zc-services/src/git/providers/git_command_provider.rs [skeleton]: createGitCommandProvider, type GitCommandProvider
- packages/services/src/git/repo/gitCliHelpers.ts -> crates/zc-services/src/git/repo/git_cli_helpers.rs [skeleton]: buildUntrackedStats, buildUntrackedTextDiffResult, ensureGitCommandSucceeded, ensureRepositoryAvailable, fileExists, inferKindFromNumstat, isMissingWorkingDirectoryResult, isNotRepositoryResult, normalizeInputPath, parseGitBranchMutationIssues, parseGitConfigValue, parseNumstat, parseStatusPorcelain, toDiffResult, toInvalidBranchNameIssue
- packages/services/src/git/repo/gitCliTypes.ts -> crates/zc-services/src/git/repo/git_cli_types.rs [skeleton]: createEmptySummary, type GitBranchComparisonChange, type GitBranchComparisonSnapshot, type GitCliRepo, type GitCommitGraphSnapshot, type GitLineStat, type GitResolvedRepository, type GitStatusEntry, type GitStatusSnapshot
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitBranchMutationAction, type GitBranchMutationIssue, type GitBranchMutationResult, type GitCommitGraphCommit, type GitCommitGraphRef, type GitDiffQuery, type GitDiffResult, type GitIdentity, type GitLocalBranch, type GitLocalBranchListResult, type GitPushResult, type GitWorkspaceRepositoryInfo
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdtemp, readFile, rm, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: tmpdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, resolve, sep

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCliRepo.test.ts, 472, 11

(e) what it does to the world (calls):
- file system 6: mkdtemp 1, readFile 2, rm 1, stat 2
- environment 1: tmpdir 1

## packages/services/src/git/gitService.ts

(a) 357 lines; ledger id 1933; Rust file crates/zc-services/src/git/git_service.rs (skeleton)

(b) exports (kind name line):
- function createGitService 170

(c) leans on:
- packages/services/src/git/commitMessageFileScope.ts -> crates/zc-services/src/git/commit_message_file_scope.rs [skeleton]: filterCommitMessageFilesByCurrentSession
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: isPathInWorkspaceScope, normalizeGitPath, toWorkspaceRelativeGitPath
- packages/services/src/git/git.ts -> crates/zc-services/src/git/git.rs [skeleton]: type IGitService
- packages/services/src/git/gitCommitMessageGenerator.ts -> crates/zc-services/src/git/git_commit_message_generator.rs [skeleton]: type GitCommitMessageGenerator
- packages/services/src/git/repo/gitCliRepo.ts -> crates/zc-services/src/git/repo/git_cli_repo.rs [skeleton]: createGitCliRepo
- packages/services/src/git/repo/gitCliTypes.ts -> crates/zc-services/src/git/repo/git_cli_types.rs [skeleton]: type GitBranchComparisonChange, type GitBranchComparisonSnapshot, type GitCliRepo, type GitStatusEntry, type GitStatusSnapshot
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitBranchComparison, type GitChangeSectionId, type GitFileChange
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/gitCliRepo.test.ts, 472, 11
- packages/services/test/gitService.test.ts, 921, 18

(e) what it does to the world (calls):
- none counted

## packages/services/src/git/repo/gitCheckpointRepo.ts

(a) 493 lines; ledger id 1937; Rust file crates/zc-services/src/git/repo/git_checkpoint_repo.rs (skeleton)

(b) exports (kind name line):
- function createGitCheckpointRepo 59
- interface GitCheckpointRepo 493

(c) leans on:
- packages/services/src/git/config.ts -> crates/zc-services/src/git/config.rs [skeleton]: toWorkspaceRelativeGitPath
- packages/services/src/git/providers/gitCommandProvider.ts -> crates/zc-services/src/git/providers/git_command_provider.rs [skeleton]: createGitCommandProvider, type GitCommandProvider
- packages/services/src/git/repo/gitCheckpointHelpers.ts -> crates/zc-services/src/git/repo/git_checkpoint_helpers.rs [skeleton]: buildAffectedRepoPaths, buildCheckpointEnv, getCheckpointRefName, getWorkspacePathspec, mergeCheckpointDiff, normalizeAffectedRepoPath, parseLsTree, parseNameStatus, parseNumstat, removeFileIfExists, toAbsolutePath
- packages/services/src/git/repo/gitCliHelpers.ts -> crates/zc-services/src/git/repo/git_cli_helpers.rs [skeleton]: ensureGitCommandSucceeded
- packages/services/src/git/repo/gitCliRepo.ts -> crates/zc-services/src/git/repo/git_cli_repo.rs [skeleton]: createGitCliRepo
- packages/services/src/git/repo/gitCliTypes.ts -> crates/zc-services/src/git/repo/git_cli_types.rs [skeleton]: type GitCliRepo
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getGitCheckpointIndexRootDir
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCheckpointConflict, type GitCheckpointDiff, type GitCheckpointMeta, type GitCheckpointRestoreResult
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: copyFile, lstat, mkdir, mkdtemp, rm
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 6: copyFile 1, lstat 2, mkdir 1, mkdtemp 1, rm 1
- clock 1: Date.now 1

## packages/services/src/git/gitCheckpointService.ts

(a) 111 lines; ledger id 1931; Rust file crates/zc-services/src/git/git_checkpoint_service.rs (skeleton)

(b) exports (kind name line):
- function createGitCheckpointService 43

(c) leans on:
- packages/services/src/git/gitCheckpoint.ts -> crates/zc-services/src/git/git_checkpoint.rs [skeleton]: type IGitCheckpointService
- packages/services/src/git/repo/gitCheckpointRepo.ts -> crates/zc-services/src/git/repo/git_checkpoint_repo.rs [skeleton]: createGitCheckpointRepo, type GitCheckpointRepo
- packages/services/src/git/repo/gitCheckpointStore.ts -> crates/zc-services/src/git/repo/git_checkpoint_store.rs [skeleton]: GitCheckpointStore
- packages/shared/src/git.ts -> crates/zc-shared/src/git.rs [ported]: type GitCheckpointDiff, type GitCheckpointDiffQuery, type GitCheckpointMeta, type GitCheckpointRequest, type GitCheckpointRestoreQuery, type GitCheckpointRestoreResult, type GitRepositoryRequest
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
