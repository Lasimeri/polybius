# Port sheet: client-scenes (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 74 (service-order.tsv gives the node 74 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/client-scenes/clientScenes.ts (file layer 1)
2. packages/services/src/client-scenes/clientScenesService.ts (file layer 2)

## packages/services/src/client-scenes/clientScenes.ts

(a) 65 lines; ledger id 1856; Rust file crates/zc-services/src/client_scenes/client_scenes.rs (skeleton)

(b) exports (kind name line):
- interface ClientSceneResponseBody 4
- interface ClientSceneConfig 10
- interface ClientSceneOption 18
- interface ClientSceneItem 35
- type ClientScenesResponse 57
- interface IClientScenesService 59
- constant IClientScenesService 63

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels

(d) tests that import it (path, lines, cases):
- packages/ui/test/automationTemplateCatalog.test.ts, 278, 12
- packages/ui/test/draftSuggestedPromptItems.test.ts, 170, 6
- packages/ui/test/useAutomationTemplates.test.ts, 137, 4
- packages/ui/test/useClientScenesResource.test.ts, 165, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/client-scenes/clientScenesService.ts

(a) 9 lines; ledger id 1857; Rust file crates/zc-services/src/client_scenes/client_scenes_service.rs (skeleton)

(b) exports (kind name line):
- function createClientScenesService 4

(c) leans on:
- packages/services/src/client-scenes/clientScenes.ts -> crates/zc-services/src/client_scenes/client_scenes.rs [skeleton]: type IClientScenesService
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
