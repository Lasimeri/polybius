# Port sheet: (root)/collection.ts (file layer 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 48 (service-order.tsv gives the node 48 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/collection.ts (file layer 1)

## packages/services/src/collection.ts

(a) 48 lines; ledger id 1858; Rust file crates/zc-services/src/collection.rs (skeleton)

(b) exports (kind name line):
- interface ServiceExposurePolicy 4
- class ServiceCollection 13; public methods: exposeOnChannelServer, get, getOptional, register

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/channels.shared.ts: type IChannelServer
- NO LEDGER ROW: packages/rpc/src/proxy-channel.ts: ProxyChannel
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: type ServiceDescriptor

(d) tests that import it (path, lines, cases):
- packages/desktop/test/connectDesktopSourceServer.test.ts, 162, 5
- packages/desktop/test/remoteGenUiRouting.test.ts, 111, 3
- packages/desktop/test/serverRemoteConnectionLifecycle.test.ts, 129, 1
- packages/desktop/test/windowHostAttachmentRpcPolicy.test.ts, 100, 4
- packages/desktop/test/windowProjectDirectoryAttachment.test.ts, 130, 3
- packages/desktop/test/windowTopicResourceRelay.test.ts, 98, 3
- packages/server/test/botsHttp.test.ts, 136, 4
- packages/server/test/staticRoutePathContainment.test.ts, 100, 6
- packages/services/test/cloudContentServiceDisposal.test.ts, 49, 2
- packages/services/test/hostApiNetworkTransportDispose.test.ts, 39, 2
- packages/services/test/serviceCollectionConnectionOverride.test.ts, 26, 1
- packages/services/test/serviceCollectionExposure.test.ts, 21, 1

(e) what it does to the world (calls):
- none counted
