# Port sheet: prompt-attachment-transfer (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 92 (service-order.tsv gives the node 92 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts (file layer 1)
2. packages/services/src/prompt-attachment-transfer/promptAttachmentTransferService.ts (file layer 2)

## packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts

(a) 48 lines; ledger id 1873; Rust file crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer.rs (skeleton)

(b) exports (kind name line):
- type PromptAttachmentTransferPhase 5
- interface PromptAttachmentTransferProgress 7
- interface PromptAttachmentStageParams 14
- interface PromptAttachmentStageResult 26
- interface IPromptAttachmentTransferService 37
- constant IPromptAttachmentTransferService 45

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels

(d) tests that import it (path, lines, cases):
- packages/ui/test/useComposerAttachmentsAddToChatGate.test.ts, 178, 3
- packages/ui/test/useComposerAttachmentsUpload.test.ts, 1114, 27

(e) what it does to the world (calls):
- none counted

## packages/services/src/prompt-attachment-transfer/promptAttachmentTransferService.ts

(a) 44 lines; ledger id 1874; Rust file crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer_service.rs (skeleton)

(b) exports (kind name line):
- function createLocalPromptAttachmentTransferService 9

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts -> crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer.rs [skeleton]: type IPromptAttachmentTransferService, type PromptAttachmentTransferProgress
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: stat 1
