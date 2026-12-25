# Port sheet: broadcast (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 319 (service-order.tsv gives the node 319 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/broadcast/broadcast.ts (file layer 1)
2. packages/services/src/broadcast/broadcastService.ts (file layer 2)

## packages/services/src/broadcast/broadcast.ts

(a) 54 lines; ledger id 1852; Rust file crates/zc-services/src/broadcast/broadcast.rs (skeleton)

(b) exports (kind name line):
- interface BroadcastMessage 10
- interface BroadcastClaimLease 20
- type BroadcastClaimAcquireResult 25
- interface IBroadcastService 37
- constant IBroadcastService 52

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels

(d) tests that import it (path, lines, cases):
- packages/desktop/test/windowProjectDirectoryAttachment.test.ts, 130, 3
- packages/ui/test/agentToolCallBlock.test.ts, 1419, 18
- packages/ui/test/codingPlanQuotaResetAutoPlayBroadcast.test.ts, 673, 18
- packages/ui/test/fileManagerNavigationPreference.test.ts, 92, 3
- packages/ui/test/interfaceMode.test.ts, 54, 2
- packages/ui/test/messageChangeSummaryPanel.test.ts, 312, 7
- packages/ui/test/nodeReplToolCallBlock.test.ts, 533, 15
- packages/ui/test/notificationEnabledBroadcast.test.ts, 54, 2
- packages/ui/test/planGuidanceToolCallBlock.test.ts, 127, 1
- packages/ui/test/readSessionContextToolCallBlock.test.ts, 157, 2
- packages/ui/test/reasoningLayout.test.ts, 308, 13
- packages/ui/test/storeOAuthRestoreState.test.ts, 205, 8
- packages/ui/test/switchModeToolCallBlock.test.ts, 134, 1
- packages/ui/test/useCodingPlanQuotaResetUi.test.ts, 1227, 24

(e) what it does to the world (calls):
- none counted

## packages/services/src/broadcast/broadcastService.ts

(a) 265 lines; ledger id 1853; Rust file crates/zc-services/src/broadcast/broadcast_service.rs (skeleton)

(b) exports (kind name line):
- function createBroadcastService 69

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/broadcast/broadcast.ts -> crates/zc-services/src/broadcast/broadcast.rs [skeleton]: type BroadcastClaimAcquireResult, type BroadcastClaimLease, type BroadcastMessage, type IBroadcastService
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: HostMessageTypes, HostResponseTypes
- packages/shared/src/validation.ts -> crates/zc-shared/src/validation.rs [ported]: broadcastMessageSchema, hostBroadcastClaimResultMessageSchema, hostBroadcastEnvelopeSchema

(d) tests that import it (path, lines, cases):
- packages/services/test/broadcastService.test.ts, 132, 6

(e) what it does to the world (calls):
- timers 2: setTimeout 2
- clock 3: Date.now 3
