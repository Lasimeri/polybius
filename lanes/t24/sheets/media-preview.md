# Port sheet: media-preview (file layer 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 94 (service-order.tsv gives the node 94 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/file/file.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/media-preview/mediaPreview.ts (file layer 2)

## packages/services/src/media-preview/mediaPreview.ts

(a) 94 lines; ledger id 1989; Rust file crates/zc-services/src/media_preview/media_preview.rs (skeleton)

(b) exports (kind name line):
- type MediaPreviewPreparation 5
- interface IMediaPreviewService 30
- constant IMediaPreviewService 42
- function createMediaPreviewService 46

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/file/file.ts -> crates/zc-services/src/file/file.rs [skeleton]: type IFileService
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/media-preview.ts -> crates/zc-shared/src/media_preview.rs [ported]: getMediaPreviewFormat, type MediaPreviewKind

(d) tests that import it (path, lines, cases):
- packages/services/test/mediaPreviewService.test.ts, 91, 4

(e) what it does to the world (calls):
- none counted
