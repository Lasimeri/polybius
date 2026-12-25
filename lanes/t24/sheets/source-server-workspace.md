# Port sheet: source-server-workspace (file layers 1 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 349 (service-order.tsv gives the node 349 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/session/source_server_workspace_alias_repo.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 256.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/source-server-workspace/sourceServerWorkspace.ts (file layer 1)
2. packages/services/src/source-server-workspace/sourceServerWorkspaceIdentityChannelServer.ts (file layer 2)
3. packages/services/src/source-server-workspace/sourceServerWorkspaceService.ts (file layer 3)

## packages/services/src/source-server-workspace/sourceServerWorkspace.ts

(a) 27 lines; ledger id 2150; Rust file crates/zc-services/src/source_server_workspace/source_server_workspace.rs (skeleton)

(b) exports (kind name line):
- interface ISourceServerWorkspaceService 10
- constant ISourceServerWorkspaceService 25

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/source-server/contracts.ts -> crates/zc-shared/src/source_server/contracts.rs [ported]: type SourceServerMigrationPathAction, type SourceServerMigrationReport, type SourceServerResolveWorkspaceRequest, type SourceServerResolveWorkspaceResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/source-server-workspace/sourceServerWorkspaceIdentityChannelServer.ts

(a) 256 lines; ledger id 2151; Rust file crates/zc-services/src/source_server_workspace/source_server_workspace_identity_channel_server.rs (skeleton)

(b) exports (kind name line):
- interface SourceServerWorkspaceIdentityMapping 27
- class SourceServerWorkspaceIdentityMapper 164; public methods: mapIncoming, mapOutgoing, register
- class SourceServerWorkspaceIdentityChannelServer 236; public methods: constructor, ready, registerChannel

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/channels.shared.ts: type IChannelServer, type IServerChannel
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Event, type CancellationToken
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: V4_WIRE_PROTOCOL_VERSION
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: parseSessionsIndexTopic, sessionsIndexTopic
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: conversationTopicFrameSchema, sessionsIndexTopicFrameSchema, workspaceConfigTopicFrameSchema
- packages/shared/src/zcode-protocol-v4/wire-assembler.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_assembler.rs [ported]: TopicWireFrameAssembler, type TopicWireAssemblyFault
- packages/shared/src/zcode-protocol-v4/wire-codec.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_codec.rs [ported]: encodeTopicWireFrames, measureTopicNotificationEnvelopeBytes
- packages/shared/src/zcode-protocol-v4/wire.ts -> crates/zc-shared/src/zcode_protocol_v4/wire.rs [ported]: type TopicWireFrameCandidate
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: parseWorkspaceConfigTopic, workspaceConfigTopic

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteProjectFirstSubscription.test.ts, 154, 1
- packages/services/test/sourceServerWorkspaceAliasRepo.concurrent.test.ts, 261, 5
- packages/services/test/sourceServerWorkspaceIdentityChannelServer.test.ts, 531, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/source-server-workspace/sourceServerWorkspaceService.ts

(a) 66 lines; ledger id 2152; Rust file crates/zc-services/src/source_server_workspace/source_server_workspace_service.rs (skeleton)

(b) exports (kind name line):
- function createSourceServerWorkspaceService 10

(c) leans on:
- packages/services/src/session/sourceServerWorkspaceAliasRepo.ts -> crates/zc-services/src/session/source_server_workspace_alias_repo.rs [skeleton]: SourceServerWorkspaceAliasRepo
- packages/services/src/source-server-workspace/sourceServerWorkspace.ts -> crates/zc-services/src/source_server_workspace/source_server_workspace.rs [skeleton]: type ISourceServerWorkspaceService
- packages/shared/src/source-server/contracts.ts -> crates/zc-shared/src/source_server/contracts.rs [ported]: sourceServerMigrationPathActionSchema, sourceServerMigrationReportSchema, sourceServerResolveWorkspaceRequestSchema, sourceServerResolveWorkspaceResultSchema

(d) tests that import it (path, lines, cases):
- packages/services/test/sourceServerWorkspaceAliasRepo.concurrent.test.ts, 261, 5
- packages/services/test/sourceServerWorkspaceService.test.ts, 35, 1

(e) what it does to the world (calls):
- none counted
