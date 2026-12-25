# Port sheet: client-config (file layers 1 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 2, lines: 110 (service-order.tsv gives the node 110 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/client-config/clientConfig.ts (file layer 1)
2. packages/services/src/client-config/clientConfigService.ts (file layer 2)

## packages/services/src/client-config/clientConfig.ts

(a) 15 lines; ledger id 1854; Rust file crates/zc-services/src/client_config/client_config.rs (skeleton)

(b) exports (kind name line):
- interface IClientConfigService 9
- constant IClientConfigService 13

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/clientConfig.ts -> crates/zc-shared/src/client_config.rs [ported]: type ClientConfigReadOptions, type ClientConfigSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/client-config/clientConfigService.ts

(a) 95 lines; ledger id 1855; Rust file crates/zc-services/src/client_config/client_config_service.rs (skeleton)

(b) exports (kind name line):
- function createClientConfigService 26

(c) leans on:
- packages/services/src/client-config/clientConfig.ts -> crates/zc-services/src/client_config/client_config.rs [skeleton]: type IClientConfigService
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/clientConfig.ts -> crates/zc-shared/src/client_config.rs [ported]: clientConfigReadOptionsSchema, parseClientConfigSnapshot, type ClientConfigSnapshot
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: buildZCodeEndpointUrls

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2
