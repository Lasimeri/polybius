# Port sheet: mcp-sync (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 873 (service-order.tsv gives the node 873 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/remote_sync/remote_sync_write_access.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/mcp-sync/mcpSync.ts (file layer 1)
2. packages/services/src/mcp-sync/mcpSyncService.ts (file layer 2)

## packages/services/src/mcp-sync/mcpSync.ts

(a) 47 lines; ledger id 1860; Rust file crates/zc-services/src/mcp_sync/mcp_sync.rs (skeleton)

(b) exports (kind name line):
- interface IMcpSyncService 18
- constant IMcpSyncService 47

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/mcp-sync.ts -> crates/zc-shared/src/mcp_sync.rs [ported]: type McpSyncCandidateListResult, type McpSyncExportResult, type McpSyncExportedServer, type McpSyncImportResult, type McpSyncRemoteStatusResult
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type LoadCliMcpFromUserDirectoryRequest, type LoadCliMcpFromUserDirectoryResult, type SaveCliMcpToUserDirectoryRequest, type ZCodeAgentMcpServer
- packages/shared/src/remote-sync.ts -> crates/zc-shared/src/remote_sync.rs [ported]: type RemoteSyncWriteAccessResult
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpListMode, type ZCodeMcpListResult

(d) tests that import it (path, lines, cases):
- packages/ui/test/mcpSettingsSectionStatusList.test.ts, 855, 24
- packages/ui/test/remoteMcpSyncDialog.test.ts, 340, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/mcp-sync/mcpSyncService.ts

(a) 826 lines; ledger id 1861; Rust file crates/zc-services/src/mcp_sync/mcp_sync_service.rs (skeleton)

(b) exports (kind name line):
- interface McpSyncServiceDependencies 72
- function createMcpSyncService 81

(c) leans on:
- packages/services/src/mcp-sync/mcpSync.ts -> crates/zc-services/src/mcp_sync/mcp_sync.rs [skeleton]: type IMcpSyncService
- packages/services/src/remote-sync/remoteSyncWriteAccess.ts -> crates/zc-services/src/remote_sync/remote_sync_write_access.rs [skeleton]: checkRemoteSyncDirectoryWriteAccess
- packages/shared/src/mcp-sync.ts -> crates/zc-shared/src/mcp_sync.rs [ported]: type McpSyncCandidate, type McpSyncExportedServer, type McpSyncImportResult, type McpSyncRemoteStatus, type McpSyncSource
- packages/shared/src/mcp.ts -> crates/zc-shared/src/mcp.rs [ported]: type LoadCliMcpFromUserDirectoryRequest, type LoadCliMcpFromUserDirectoryResult, type McpScope, type McpServerConfig, type NativeMcpServerRecord, type SaveCliMcpToUserDirectoryRequest
- packages/shared/src/settings-source.ts -> crates/zc-shared/src/settings_source.rs [ported]: type SettingsDirectoryLocation, type SettingsDirectorySource
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, rename, rm, writeFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, dirname, join, posix, win32

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 5: mkdir 1, readFile 1, rename 1, rm 1, writeFile 1
- environment 4: homedir 1, process.env 2, process.pid 1
- clock 1: Date.now 1
