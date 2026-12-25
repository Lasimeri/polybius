# Port sheet: highspeed (file layers 1 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 779 (service-order.tsv gives the node 779 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/providers/api/request_id_headers.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/highspeed/highspeedCard.ts (file layer 1)
2. packages/services/src/highspeed/highspeedCardService.ts (file layer 2) (one import circle with packages/services/src/highspeed/highspeedHttpTransport.ts: ported together)
3. packages/services/src/highspeed/highspeedHttpTransport.ts (file layer 2) (one import circle with packages/services/src/highspeed/highspeedCardService.ts: ported together)
4. packages/services/src/highspeed/highspeedMockTransport.ts (file layer 3)

## packages/services/src/highspeed/highspeedCard.ts

(a) 19 lines; ledger id 1982; Rust file crates/zc-services/src/highspeed/highspeed_card.rs (skeleton)

(b) exports (kind name line):
- interface IHighspeedCardService 10
- constant IHighspeedCardService 17

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: type HighspeedCardUsage, type HighspeedPrepareTurnParams, type HighspeedPrepareTurnResult, type HighspeedServiceSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/highspeed/highspeedCardService.ts

(a) 391 lines; ledger id 1983; Rust file crates/zc-services/src/highspeed/highspeed_card_service.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface HighspeedServiceTransport 22
- interface HighspeedInferenceAuth 33
- interface HighspeedCardServiceOptions 42
- function buildHighspeedCodingPlanAuthHeaders 72
- function buildHighspeedTurnExecution 117
- class HighspeedCardService 174; public methods: constructor, getSnapshot, healthy, invalidateCard, prepareTurn
- function createHighspeedHttpTransport 20; passed on from packages/services/src/highspeed/highspeedHttpTransport.ts

(c) leans on:
- packages/services/src/highspeed/highspeedCard.ts -> crates/zc-services/src/highspeed/highspeed_card.rs [skeleton]: type IHighspeedCardService
- packages/services/src/highspeed/highspeedHttpTransport.ts -> crates/zc-services/src/highspeed/highspeed_http_transport.rs [skeleton]: createHighspeedHttpTransport
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: HIGHSPEED_CARD_EXPIRED_PROVIDER_ERROR_CODE, highspeedDrawResponseSchema, resolveHighspeedDrawProviderId, resolveHighspeedProviderId, type HighspeedCardApi, type HighspeedCardSnapshot, type HighspeedCardUsage, type HighspeedDrawRequest, type HighspeedDrawResponse, type HighspeedPrepareFallbackReason, type HighspeedPrepareTurnParams, type HighspeedPrepareTurnResult, type HighspeedServiceSnapshot, type HighspeedTurnExecution
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection

(d) tests that import it (path, lines, cases):
- packages/services/test/highspeedCardService.test.ts, 992, 25

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## packages/services/src/highspeed/highspeedHttpTransport.ts

(a) 305 lines; ledger id 1984; Rust file crates/zc-services/src/highspeed/highspeed_http_transport.rs (skeleton)

(b) exports (kind name line):
- constant HIGHSPEED_REQUEST_TIMEOUT_MS 16
- function createHighspeedHttpTransport 28

(c) leans on:
- packages/services/src/highspeed/highspeedCardService.ts -> crates/zc-services/src/highspeed/highspeed_card_service.rs [skeleton]: type HighspeedServiceTransport
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- packages/services/src/providers/api/requestIdHeaders.ts -> crates/zc-services/src/providers/api/request_id_headers.rs [skeleton]: withRequestIdHeader
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: highspeedDrawResponseSchema, highspeedHealthyResponseSchema, type HighspeedDrawRequest

(d) tests that import it (path, lines, cases):
- packages/services/test/highspeedCardService.test.ts, 992, 25

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 4: Date.now 4

## packages/services/src/highspeed/highspeedMockTransport.ts

(a) 64 lines; ledger id 1985; Rust file crates/zc-services/src/highspeed/highspeed_mock_transport.rs (skeleton)

(b) exports (kind name line):
- function createHighspeedMockTransport 11

(c) leans on:
- packages/services/src/highspeed/highspeedCardService.ts -> crates/zc-services/src/highspeed/highspeed_card_service.rs [skeleton]: type HighspeedServiceTransport
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: type HighspeedCardUsage, type HighspeedDrawResponse, type HighspeedMockScenario

(d) tests that import it (path, lines, cases):
- packages/services/test/highspeedCardService.test.ts, 992, 25

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1
