# Port sheet: providers (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 10, lines: 1253 (service-order.tsv gives the node 1372 lines); files of the node in no ledger row: 1.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 1253.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/providers/api/apiJson.ts (file layer 0)
2. packages/services/src/providers/api/requestIdHeaders.ts (file layer 0)
3. packages/services/src/providers/api/apiEndpoints.ts (file layer 0)
4. packages/services/src/providers/api/nodeApiNetwork.ts (file layer 0)
5. packages/services/src/providers/api/apiKeyHeaders.ts (file layer 0)
6. packages/services/src/providers/api/networkErrorClassifier.ts (file layer 0)
7. packages/services/src/providers/codexConfigToml.ts (file layer 0)
8. packages/services/src/providers/sourceHeaders.ts (file layer 1)
9. packages/services/src/providers/api/nodeApiClient.ts (file layer 2)
10. packages/services/src/providers/api/index.ts (file layer 3)

## packages/services/src/providers/api/apiEndpoints.ts

(a) 8 lines; ledger id 1960; Rust file crates/zc-services/src/providers/api/api_endpoints.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant ZCODE_CLIENT_SCENES_URL 3
- constant ZAI_API_HOST 8

(c) leans on:
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: buildRuntimeZCodeApiUrl, resolveZaiBusinessBaseUrl

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 2: process.env 2

## packages/services/src/providers/api/apiJson.ts

(a) 92 lines; ledger id 1961; Rust file crates/zc-services/src/providers/api/api_json.rs (skeleton)

(b) exports (kind name line):
- function readApiJson 60

(c) leans on:
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: ApiError, type ApiClient, type ApiRequestInit

(d) tests that import it (path, lines, cases):
- packages/services/test/apiJson.test.ts, 51, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/providers/api/apiKeyHeaders.ts

(a) 22 lines; ledger id 1962; Rust file crates/zc-services/src/providers/api/api_key_headers.rs (skeleton)

(b) exports (kind name line):
- function normalizeApiKeyForHeader 4

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/providers/api/networkErrorClassifier.ts

(a) 88 lines; ledger id 1964; Rust file crates/zc-services/src/providers/api/network_error_classifier.rs (skeleton)

(b) exports (kind name line):
- function getNetworkErrorCodes 28
- function isNetworkFailure 32
- function isRetryableConnectionEstablishmentError 37

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/providers/api/nodeApiNetwork.ts

(a) 252 lines; ledger id 1966; Rust file crates/zc-services/src/providers/api/node_api_network.rs (skeleton)

(b) exports (kind name line):
- interface HostApiNetworkOptions 5
- interface HostApiNetworkTransport 11
- function mergeHostApiCaCertificates 22
- function resolveHostProxyForUrl 61
- function createHostApiNetworkTransport 95

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:tls [PARTLY crates/zc-net/src/tls.rs]: rootCertificates
- outside undici [STANDS crates/zc-net/src/fetch.rs]: Agent, Dispatcher, ProxyAgent, fetch

(d) tests that import it (path, lines, cases):
- packages/services/test/networkCaptureProxy.test.ts, 60, 1
- packages/services/test/nodeApiNetwork.test.ts, 244, 12

(e) what it does to the world (calls):
- file system 1: readFile 1
- network 4: Agent 1, ProxyAgent 1, fetch 1, undiciFetch 1

## packages/services/src/providers/api/requestIdHeaders.ts

(a) 36 lines; ledger id 1967; Rust file crates/zc-services/src/providers/api/request_id_headers.rs (skeleton)

(b) exports (kind name line):
- constant REQUEST_ID_HEADER_NAME 3
- function withRequestIdHeader 5
- function withRequestIdHeaderRecord 13

(c) leans on:
- packages/shared/src/uuid.ts -> crates/zc-shared/src/uuid.rs [ported]: createUuid

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/providers/codexConfigToml.ts

(a) 233 lines; ledger id 1968; Rust file crates/zc-services/src/providers/codex_config_toml.rs (skeleton)

(b) exports (kind name line):
- function stringifyCodexConfigToml 180

(c) leans on:
- outside smol-toml [STANDS crates/zc-libs/src/toml.rs]: stringify

(d) tests that import it (path, lines, cases):
- packages/services/test/codexConfigToml.test.ts, 109, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/providers/sourceHeaders.ts

(a) 90 lines; ledger id 1969; Rust file crates/zc-services/src/providers/source_headers.rs (skeleton)

(b) exports (kind name line):
- function buildZCodeSourceHeaders 65
- constant ZCODE_SOURCE_HEADERS 13; passed on from packages/shared/src/zcode-source-headers.ts

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/env.ts -> crates/zc-shared/src/env.rs [ported]: ZCODE_ENV
- packages/shared/src/version.ts -> crates/zc-shared/src/version.rs [ported]: ZCODE_VERSION
- packages/shared/src/zcode-source-headers.ts -> crates/zc-shared/src/zcode_source_headers.rs [ported]: ZCODE_SOURCE_HEADERS, buildZCodeSourceHeadersFromContext, normalizeZCodeSourceHeaderValue
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: readFileSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: version
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readFileSync 1
- environment 3: process.arch 1, process.platform 1, readOsVersion 1

## packages/services/src/providers/api/nodeApiClient.ts

(a) 422 lines; ledger id 1965; Rust file crates/zc-services/src/providers/api/node_api_client.rs (skeleton)

(b) exports (kind name line):
- class NodeApiClient 178; public methods: constructor, request
- function createNodeApiClient 420

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/providers/api/requestIdHeaders.ts -> crates/zc-services/src/providers/api/request_id_headers.rs [skeleton]: withRequestIdHeader
- packages/services/src/providers/sourceHeaders.ts -> crates/zc-services/src/providers/source_headers.rs [skeleton]: buildZCodeSourceHeaders
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: ApiError, type ApiClient, type ApiRequestInit
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertNoOfficialPlatformUrl
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: DEFAULT_ZCODE_ENDPOINT_ORIGIN, normalizeZCodeEndpointOrigin, rewriteZCodeEndpointUrl

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProjectTokenRefresh.test.ts, 212, 9
- packages/services/test/nodeApiClient.test.ts, 602, 24

(e) what it does to the world (calls):
- timers 2: setTimeout 2
- clock 2: Date.now 2

## packages/services/src/providers/api/index.ts

(a) 10 lines; ledger id 1963; Rust file crates/zc-services/src/providers/api/index.rs (skeleton)

(b) exports (kind name line):
- function createNodeApiClient 1; passed on from packages/services/src/providers/api/nodeApiClient.ts
- class NodeApiClient 1; passed on from packages/services/src/providers/api/nodeApiClient.ts
- function createHostApiNetworkTransport 2; passed on from packages/services/src/providers/api/nodeApiNetwork.ts
- function resolveHostProxyForUrl 2; passed on from packages/services/src/providers/api/nodeApiNetwork.ts
- interface HostApiNetworkOptions 2; passed on from packages/services/src/providers/api/nodeApiNetwork.ts
- interface HostApiNetworkTransport 2; passed on from packages/services/src/providers/api/nodeApiNetwork.ts
- function readApiJson 8; passed on from packages/services/src/providers/api/apiJson.ts
- re-export * of './apiEndpoints.js' 9
- function normalizeApiKeyForHeader 10; passed on from packages/services/src/providers/api/apiKeyHeaders.ts

(c) leans on:
- packages/services/src/providers/api/apiEndpoints.ts -> crates/zc-services/src/providers/api/api_endpoints.rs [skeleton]: (re-exports all)
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/services/src/providers/api/apiKeyHeaders.ts -> crates/zc-services/src/providers/api/api_key_headers.rs [skeleton]: normalizeApiKeyForHeader
- packages/services/src/providers/api/nodeApiClient.ts -> crates/zc-services/src/providers/api/node_api_client.rs [skeleton]: NodeApiClient, createNodeApiClient
- packages/services/src/providers/api/nodeApiNetwork.ts -> crates/zc-services/src/providers/api/node_api_network.rs [skeleton]: createHostApiNetworkTransport, resolveHostProxyForUrl, type HostApiNetworkOptions, type HostApiNetworkTransport

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
