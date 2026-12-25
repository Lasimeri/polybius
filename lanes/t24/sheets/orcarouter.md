# Port sheet: orcarouter (file layers 0 to 5)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 7, lines: 1267 (service-order.tsv gives the node 1267 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 2 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/model_provider/provider_facade_services.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 835.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/orcarouter/credentialStore.ts (file layer 0)
2. packages/services/src/orcarouter/catalog.ts (file layer 1)
3. packages/services/src/orcarouter/connect.ts (file layer 1)
4. packages/services/src/orcarouter/credentials.ts (file layer 1)
5. packages/services/src/orcarouter/providerOverlay.ts (file layer 3)
6. packages/services/src/orcarouter/service.ts (file layer 4)
7. packages/services/src/orcarouter/index.ts (file layer 5)

## packages/services/src/orcarouter/credentialStore.ts

(a) 178 lines; ledger id 2022; Rust file crates/zc-services/src/orcarouter/credential_store.rs (skeleton)

(b) exports (kind name line):
- constant ORCAROUTER_CREDENTIAL_KEY 10
- interface OrcaCredentialStatus 22
- interface OrcaCredentialStore 33
- function createOrcaCredentialStore 60
- interface PersistedOrcaCredential 178

(c) leans on:
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: maskOrcaSecret, type OrcaCredential, type OrcaCredentialSource

(d) tests that import it (path, lines, cases):
- packages/services/test/orcarouter.live.test.ts, 138, 5
- packages/services/test/orcarouter.test.ts, 564, 21
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- none counted

## packages/services/src/orcarouter/catalog.ts

(a) 208 lines; ledger id 2020; Rust file crates/zc-services/src/orcarouter/catalog.rs (skeleton)

(b) exports (kind name line):
- type OrcaCatalogSource 17
- interface OrcaCatalogResult 19
- constant ORCAROUTER_VERIFIED_SEED 36
- interface OrcaCatalogService 58
- interface OrcaCatalogDeps 74
- function createOrcaCatalogService 92

(c) leans on:
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: type OrcaCredentialStore
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: buildOrcaModelsUrl, filterOrcaModels, parseOrcaCatalog, type OrcaCapability, type OrcaModelRecord, type OrcaOrigins

(d) tests that import it (path, lines, cases):
- packages/services/test/orcarouter.live.test.ts, 138, 5
- packages/services/test/orcarouter.test.ts, 564, 21
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## packages/services/src/orcarouter/connect.ts

(a) 353 lines; ledger id 2021; Rust file crates/zc-services/src/orcarouter/connect.rs (skeleton)

(b) exports (kind name line):
- interface OrcaPkceMaterial 19
- function createOrcaPkceMaterial 25
- function safeStateEquals 35
- type OrcaConnectPhase 42
- interface OrcaConnectState 45
- type OrcaConnectErrorKind 57
- class OrcaConnectError 67; public methods: constructor
- interface OrcaConnectDeps 76
- class OrcaConnectController 107; public methods: begin, cancel, constructor, currentGeneration, getState, invalidateForPageHide, matchesState, reset, submitCode
- constant ORCAROUTER_CODE_CHALLENGE_METHOD 352; passed on from packages/shared/src/orcarouter.ts
- interface OrcaOrigins 353; passed on from packages/shared/src/orcarouter.ts

(c) leans on:
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: type OrcaCredentialStore
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: ORCAROUTER_CODE_CHALLENGE_METHOD, ORCAROUTER_EXCHANGE_PATH, ORCAROUTER_REQUESTED_SCOPE, buildOrcaAuthorizeUrl, buildOrcaExchangeBody, type OrcaCredential, type OrcaOrigins
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomBytes, timingSafeEqual

(d) tests that import it (path, lines, cases):
- packages/services/test/orcarouter.test.ts, 564, 21
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2

## packages/services/src/orcarouter/credentials.ts

(a) 96 lines; ledger id 2023; Rust file crates/zc-services/src/orcarouter/credentials.rs (skeleton)

(b) exports (kind name line):
- interface OrcaCredentialAdapter 11
- interface OrcaCredentialProvider 18
- function createOrcaCredentialProvider 25
- function createApiKeyAdapter 41
- function createPkceAdapter 60
- interface OrcaCredentialAdapters 74
- function createOrcaCredentialAdapters 79
- function validateOrcaApiKeyInput 89

(c) leans on:
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: type OrcaCredentialStore
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: looksLikeOrcaApiKey, type OrcaCredentialSource

(d) tests that import it (path, lines, cases):
- packages/services/test/orcarouter.live.test.ts, 138, 5
- packages/services/test/orcarouter.test.ts, 564, 21
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- none counted

## packages/services/src/orcarouter/providerOverlay.ts

(a) 94 lines; ledger id 2025; Rust file crates/zc-services/src/orcarouter/provider_overlay.rs (skeleton)

(b) exports (kind name line):
- type OrcaSettingsTarget 22
- function findOrcaRouterTemplateInstance 28
- interface OrcaProviderCredentialBinding 38
- interface CreateOrcaProviderCredentialBindingInput 48
- function createOrcaProviderCredentialBinding 55

(c) leans on:
- packages/provider/src/config/provider-config.ts -> crates/zc-provider/src/config/provider_config.rs [ported]: type ProviderConfigObject
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: type ProviderSettingsView
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: type IProviderSettingsService
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: type OrcaCredentialStore
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: ORCAROUTER_PROVIDER_TEMPLATE_ID

(d) tests that import it (path, lines, cases):
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- none counted

## packages/services/src/orcarouter/service.ts

(a) 289 lines; ledger id 2026; Rust file crates/zc-services/src/orcarouter/service.rs (skeleton)

(b) exports (kind name line):
- interface OrcaRouterModelOption 17
- interface OrcaRouterCatalogView 23
- interface OrcaRouterEndpoints 34
- interface OrcaRouterResolvedCredential 41
- type OrcaRouterConnectResult 47
- interface IOrcaRouterService 56
- constant IOrcaRouterService 95
- interface CreateOrcaRouterServiceInput 104
- function createOrcaRouterService 120

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/orcarouter/catalog.ts -> crates/zc-services/src/orcarouter/catalog.rs [skeleton]: createOrcaCatalogService, type OrcaCatalogResult
- packages/services/src/orcarouter/connect.ts -> crates/zc-services/src/orcarouter/connect.rs [skeleton]: OrcaConnectController, OrcaConnectError, type OrcaConnectState
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: type OrcaCredentialStatus, type OrcaCredentialStore
- packages/services/src/orcarouter/credentials.ts -> crates/zc-services/src/orcarouter/credentials.rs [skeleton]: type OrcaCredentialAdapters, validateOrcaApiKeyInput
- packages/services/src/orcarouter/providerOverlay.ts -> crates/zc-services/src/orcarouter/provider_overlay.rs [skeleton]: type OrcaProviderCredentialBinding
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/orcarouter.ts -> crates/zc-shared/src/orcarouter.rs [ported]: buildOrcaV1Base, type OrcaCapability, type OrcaCredentialSource, type OrcaOrigins

(d) tests that import it (path, lines, cases):
- packages/services/test/browserSafeBarrel.test.ts, 347, 12
- packages/services/test/orcarouterProviderOverlay.test.ts, 435, 13

(e) what it does to the world (calls):
- none counted

## packages/services/src/orcarouter/index.ts

(a) 49 lines; ledger id 2024; Rust file crates/zc-services/src/orcarouter/index.rs (skeleton)

(b) exports (kind name line):
- constant ORCAROUTER_CREDENTIAL_KEY 1; passed on from packages/services/src/orcarouter/credentialStore.ts
- function createOrcaCredentialStore 1; passed on from packages/services/src/orcarouter/credentialStore.ts
- interface OrcaCredentialStatus 1; passed on from packages/services/src/orcarouter/credentialStore.ts
- interface OrcaCredentialStore 1; passed on from packages/services/src/orcarouter/credentialStore.ts
- class OrcaConnectController 7; passed on from packages/services/src/orcarouter/connect.ts
- class OrcaConnectError 7; passed on from packages/services/src/orcarouter/connect.ts
- function createOrcaPkceMaterial 7; passed on from packages/services/src/orcarouter/connect.ts
- function safeStateEquals 7; passed on from packages/services/src/orcarouter/connect.ts
- type OrcaConnectErrorKind 7; passed on from packages/services/src/orcarouter/connect.ts
- interface OrcaConnectState 7; passed on from packages/services/src/orcarouter/connect.ts
- interface OrcaPkceMaterial 7; passed on from packages/services/src/orcarouter/connect.ts
- function createApiKeyAdapter 16; passed on from packages/services/src/orcarouter/credentials.ts
- function createOrcaCredentialAdapters 16; passed on from packages/services/src/orcarouter/credentials.ts
- function createOrcaCredentialProvider 16; passed on from packages/services/src/orcarouter/credentials.ts
- function createPkceAdapter 16; passed on from packages/services/src/orcarouter/credentials.ts
- function validateOrcaApiKeyInput 16; passed on from packages/services/src/orcarouter/credentials.ts
- interface OrcaCredentialAdapter 16; passed on from packages/services/src/orcarouter/credentials.ts
- interface OrcaCredentialAdapters 16; passed on from packages/services/src/orcarouter/credentials.ts
- interface OrcaCredentialProvider 16; passed on from packages/services/src/orcarouter/credentials.ts
- constant ORCAROUTER_VERIFIED_SEED 26; passed on from packages/services/src/orcarouter/catalog.ts
- function createOrcaCatalogService 26; passed on from packages/services/src/orcarouter/catalog.ts
- interface OrcaCatalogResult 26; passed on from packages/services/src/orcarouter/catalog.ts
- interface OrcaCatalogService 26; passed on from packages/services/src/orcarouter/catalog.ts
- type OrcaCatalogSource 26; passed on from packages/services/src/orcarouter/catalog.ts
- interface IOrcaRouterService 33; passed on from packages/services/src/orcarouter/service.ts
- function createOrcaRouterService 33; passed on from packages/services/src/orcarouter/service.ts
- interface CreateOrcaRouterServiceInput 33; passed on from packages/services/src/orcarouter/service.ts
- interface OrcaRouterCatalogView 33; passed on from packages/services/src/orcarouter/service.ts
- type OrcaRouterConnectResult 33; passed on from packages/services/src/orcarouter/service.ts
- interface OrcaRouterEndpoints 33; passed on from packages/services/src/orcarouter/service.ts
- interface OrcaRouterModelOption 33; passed on from packages/services/src/orcarouter/service.ts
- interface OrcaRouterResolvedCredential 33; passed on from packages/services/src/orcarouter/service.ts
- function createOrcaProviderCredentialBinding 43; passed on from packages/services/src/orcarouter/providerOverlay.ts
- function findOrcaRouterTemplateInstance 43; passed on from packages/services/src/orcarouter/providerOverlay.ts
- interface CreateOrcaProviderCredentialBindingInput 43; passed on from packages/services/src/orcarouter/providerOverlay.ts
- interface OrcaProviderCredentialBinding 43; passed on from packages/services/src/orcarouter/providerOverlay.ts
- type OrcaSettingsTarget 43; passed on from packages/services/src/orcarouter/providerOverlay.ts

(c) leans on:
- packages/services/src/orcarouter/catalog.ts -> crates/zc-services/src/orcarouter/catalog.rs [skeleton]: ORCAROUTER_VERIFIED_SEED, createOrcaCatalogService, type OrcaCatalogResult, type OrcaCatalogService, type OrcaCatalogSource
- packages/services/src/orcarouter/connect.ts -> crates/zc-services/src/orcarouter/connect.rs [skeleton]: OrcaConnectController, OrcaConnectError, createOrcaPkceMaterial, safeStateEquals, type OrcaConnectErrorKind, type OrcaConnectState, type OrcaPkceMaterial
- packages/services/src/orcarouter/credentialStore.ts -> crates/zc-services/src/orcarouter/credential_store.rs [skeleton]: ORCAROUTER_CREDENTIAL_KEY, createOrcaCredentialStore, type OrcaCredentialStatus, type OrcaCredentialStore
- packages/services/src/orcarouter/credentials.ts -> crates/zc-services/src/orcarouter/credentials.rs [skeleton]: createApiKeyAdapter, createOrcaCredentialAdapters, createOrcaCredentialProvider, createPkceAdapter, type OrcaCredentialAdapter, type OrcaCredentialAdapters, type OrcaCredentialProvider, validateOrcaApiKeyInput
- packages/services/src/orcarouter/providerOverlay.ts -> crates/zc-services/src/orcarouter/provider_overlay.rs [skeleton]: createOrcaProviderCredentialBinding, findOrcaRouterTemplateInstance, type CreateOrcaProviderCredentialBindingInput, type OrcaProviderCredentialBinding, type OrcaSettingsTarget
- packages/services/src/orcarouter/service.ts -> crates/zc-services/src/orcarouter/service.rs [skeleton]: createOrcaRouterService, type CreateOrcaRouterServiceInput, type IOrcaRouterService, type OrcaRouterCatalogView, type OrcaRouterConnectResult, type OrcaRouterEndpoints, type OrcaRouterModelOption, type OrcaRouterResolvedCredential

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
