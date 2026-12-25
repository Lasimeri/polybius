# Port sheet: marketing-touch (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 214 (service-order.tsv gives the node 214 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/providers/api/api_json.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 119.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/marketing-touch/marketingAssetRegistry.ts (file layer 0)
2. packages/services/src/marketing-touch/marketingTouch.ts (file layer 1)
3. packages/services/src/marketing-touch/marketingTouchService.ts (file layer 2)

## packages/services/src/marketing-touch/marketingAssetRegistry.ts

(a) 119 lines; ledger id 1986; Rust file crates/zc-services/src/marketing_touch/marketing_asset_registry.rs (skeleton)

(b) exports (kind name line):
- function createMarketingAssetRegistry 10

(c) leans on:
- packages/shared/src/marketingTouch.ts -> crates/zc-shared/src/marketing_touch.rs [ported]: marketingAssetSchema, type MarketingAsset, type MarketingTouchSnapshot, type MarketingVisual
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/cloudContentService.test.ts, 80, 3
- packages/services/test/marketingAssetRegistry.test.ts, 64, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/marketing-touch/marketingTouch.ts

(a) 15 lines; ledger id 1987; Rust file crates/zc-services/src/marketing_touch/marketing_touch.rs (skeleton)

(b) exports (kind name line):
- interface IMarketingTouchService 4
- constant IMarketingTouchService 13

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/marketingTouch.ts -> crates/zc-shared/src/marketing_touch.rs [ported]: type MarketingTouchSnapshot

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/marketing-touch/marketingTouchService.ts

(a) 80 lines; ledger id 1988; Rust file crates/zc-services/src/marketing_touch/marketing_touch_service.rs (skeleton)

(b) exports (kind name line):
- function createMarketingTouchService 17

(c) leans on:
- packages/services/src/marketing-touch/marketingTouch.ts -> crates/zc-services/src/marketing_touch/marketing_touch.rs [skeleton]: type IMarketingTouchService
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/marketingTouch.ts -> crates/zc-shared/src/marketing_touch.rs [ported]: parseMarketingTouchResponse
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/test/marketingTouchService.test.ts, 135, 6

(e) what it does to the world (calls):
- none counted
