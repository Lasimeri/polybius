# Port sheet: source-server-management (file layer 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 75 (service-order.tsv gives the node 75 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/source-server-management/sourceServerManagement.ts (file layer 1)

## packages/services/src/source-server-management/sourceServerManagement.ts

(a) 75 lines; ledger id 1882; Rust file crates/zc-services/src/source_server_management/source_server_management.rs (skeleton)

(b) exports (kind name line):
- interface UpdateConnectionProfileInput 16
- interface ISourceServerManagementService 24
- constant ISourceServerManagementService 74

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/remoteTarget.ts -> crates/zc-shared/src/remote_target.rs [ported]: type RemoteTarget
- packages/shared/src/source-server/contracts.ts -> crates/zc-shared/src/source_server/contracts.rs [ported]: type SourceServerManagementDirectoryDelta, type SourceServerManagementSnapshot, type SourceServerManagementSnapshotRequest, type SourceServerManagementStateDelta, type SourceServerMigrationReport, type SourceServerOperationLog, type SourceServerUpdateRequest
- packages/shared/src/source-server/release.ts -> crates/zc-shared/src/source_server/release.rs [ported]: type OfflineRuntimeImportResult

(d) tests that import it (path, lines, cases):
- packages/client/test/remoteServiceAccess.test.ts, 69, 4
- packages/services/test/serviceCollectionExposure.test.ts, 21, 1

(e) what it does to the world (calls):
- none counted
