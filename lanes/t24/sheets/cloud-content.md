# Port sheet: cloud-content (file layers 0 to 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 3, lines: 480 (service-order.tsv gives the node 480 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/marketing_touch/marketing_asset_registry.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 318.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/cloud-content/contentBundleCache.ts (file layer 0)
2. packages/services/src/cloud-content/cloudContent.ts (file layer 1)
3. packages/services/src/cloud-content/cloudContentService.ts (file layer 2)

## packages/services/src/cloud-content/cloudContent.ts

(a) 13 lines; ledger id 1990; Rust file crates/zc-services/src/cloud_content/cloud_content.rs (skeleton)

(b) exports (kind name line):
- interface ICloudContentService 4
- constant ICloudContentService 11

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/cloudContent.ts -> crates/zc-shared/src/cloud_content.rs [ported]: type CloudContentBundle
- packages/shared/src/marketingTouch.ts -> crates/zc-shared/src/marketing_touch.rs [ported]: type MarketingAsset

(d) tests that import it (path, lines, cases):
- packages/services/test/cloudContentServiceDisposal.test.ts, 49, 2
- packages/ui/test/marketingResources.test.ts, 133, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/cloud-content/contentBundleCache.ts

(a) 318 lines; ledger id 1992; Rust file crates/zc-services/src/cloud_content/content_bundle_cache.rs (skeleton)

(b) exports (kind name line):
- interface ContentBundle 16
- function validateContentBundlePath 31
- function createContentBundleCache 122

(c) leans on:
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, mkdir, mkdtemp, readFile, readdir, rename, rm, utimes, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside yauzl [STANDS crates/zc-libs/src/zip.rs]: * (namespace), .Entry, .ZipFile, .fromBuffer

(d) tests that import it (path, lines, cases):
- packages/services/test/contentBundleCache.test.ts, 244, 12

(e) what it does to the world (calls):
- file system 21: lstat 6, mkdir 3, mkdtemp 1, readFile 2, readdir 1, rename 1, rm 3, utimes 1, writeFile 2, yauzl.fromBuffer 1
- clock 1: new Date() 1

## packages/services/src/cloud-content/cloudContentService.ts

(a) 149 lines; ledger id 1991; Rust file crates/zc-services/src/cloud_content/cloud_content_service.rs (skeleton)

(b) exports (kind name line):
- function createCloudContentService 24

(c) leans on:
- packages/services/src/cloud-content/cloudContent.ts -> crates/zc-services/src/cloud_content/cloud_content.rs [skeleton]: type ICloudContentService
- packages/services/src/cloud-content/contentBundleCache.ts -> crates/zc-services/src/cloud_content/content_bundle_cache.rs [skeleton]: createContentBundleCache
- packages/services/src/marketing-touch/marketingAssetRegistry.ts -> crates/zc-services/src/marketing_touch/marketing_asset_registry.rs [skeleton]: type createMarketingAssetRegistry
- packages/shared/src/cloudContent.ts -> crates/zc-shared/src/cloud_content.rs [ported]: contentBundleSchema
- outside node:http [STANDS crates/zc-net/src/server.rs]: createServer
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: extname
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: rm

(d) tests that import it (path, lines, cases):
- packages/services/test/cloudContentService.test.ts, 80, 3

(e) what it does to the world (calls):
- file system 1: rm 1
- network 1: createServer 1
