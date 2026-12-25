# Port sheet: model-provider (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 27, lines: 5136 (service-order.tsv gives the node 5355 lines); files of the node in no ledger row: 2.
- MISSING TODAY: 5 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/providers/api/api_endpoints.rs, crates/zc-services/src/providers/api/api_json.rs, crates/zc-services/src/setting/legacy_account_connection_settings.rs, crates/zc-services/src/setting/setting.rs); 1 outside modules with no replacement (node:util).
- Lines of files that wait on neither (through this directory's own files too): 2733.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/model-provider/accountProviderRequestAuthService.ts (file layer 0)
2. packages/services/src/model-provider/accountProviderApiTypes.ts (file layer 0)
3. packages/services/src/model-provider/legacyModelProviderSerialized.ts (file layer 0)
4. packages/services/src/model-provider/remoteModelCatalog.ts (file layer 0)
5. packages/services/src/model-provider/accountProviderCredentialStore.ts (file layer 0)
6. packages/services/src/model-provider/accountProviderInvalidation.ts (file layer 0)
7. packages/services/src/model-provider/offPeakModelSelectionView.ts (file layer 0)
8. packages/services/src/model-provider/zcodeBuiltinRemoteConfig.ts (file layer 0)
9. packages/services/src/model-provider/accountProviderCredentialKey.ts (file layer 0)
10. packages/services/src/model-provider/accountRequestAuthService.ts (file layer 1)
11. packages/services/src/model-provider/providerProvisioning.ts (file layer 1)
12. packages/services/src/model-provider/legacyPersonalProviderConfigImporter.ts (file layer 1)
13. packages/services/src/model-provider/accountProviderApiClient.ts (file layer 1)
14. packages/services/src/model-provider/legacyTeamOrganizationResolver.ts (file layer 1)
15. packages/services/src/model-provider/legacyZCodeConfigProviderReader.ts (file layer 1)
16. packages/services/src/model-provider/providerFacadeServices.ts (file layer 2)
17. packages/services/src/model-provider/providerConfigRuntime.ts (file layer 2)
18. packages/services/src/model-provider/providerProvisioningSource.ts (file layer 2)
19. packages/services/src/model-provider/accountProjectTokenClient.ts (file layer 2)
20. packages/services/src/model-provider/accountProviderApiKeyResolver.ts (file layer 2)
21. packages/services/src/model-provider/accountProviderCredentialService.ts (file layer 2)
22. packages/services/src/model-provider/accountProviderTeamPlanRequestKey.ts (file layer 2)
23. packages/services/src/model-provider/codingPlanProviderAvailability.ts (file layer 2)
24. packages/services/src/model-provider/providerRuntime.ts (file layer 3)
25. packages/services/src/model-provider/accountProviderConnectionResolver.ts (file layer 3)
26. packages/services/src/model-provider/providerSettingsConnectivity.ts (file layer 3)
27. packages/services/src/model-provider/providerProvisioningTarget.ts (file layer 4)

## packages/services/src/model-provider/accountProjectTokenClient.ts

(a) 58 lines; ledger id 1993; Rust file crates/zc-services/src/model_provider/account_project_token_client.rs (skeleton)

(b) exports (kind name line):
- function createAccountProjectTokenClient 16

(c) leans on:
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- NO LEDGER ROW: packages/services/src/credential/credentialService.ts: type LocalCredentialService
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: ApiError, type ApiClient
- packages/shared/src/project-access-token-client.ts -> crates/zc-shared/src/project_access_token_client.rs [ported]: ProjectAccessTokenClient
- packages/shared/src/project-access-token.ts -> crates/zc-shared/src/project_access_token.rs [ported]: ProjectAccessTokenTransientError

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProjectTokenRefresh.test.ts, 212, 9

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderApiTypes.ts

(a) 38 lines; ledger id 1996; Rust file crates/zc-services/src/model_provider/account_provider_api_types.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- type AccountApiProviderId 3
- interface RemoteEnvelope 5
- interface RemoteProjectInfo 10
- interface RemoteOrganizationInfo 16
- interface RemoteCustomerInfo 22
- interface RemoteApiKeySummary 26
- interface RemoteApiKeySecret 32
- constant DEFAULT_ORG_NAME 36
- constant DEFAULT_PROJECT_NAME 37
- constant ZCODE_API_KEY_NAME 38

(c) leans on:
- packages/shared/src/oauth.ts -> crates/zc-shared/src/oauth.rs [ported]: BIGMODEL_PROVIDER_ID, ZAI_PROVIDER_ID

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderApiClient.ts

(a) 34 lines; ledger id 1994; Rust file crates/zc-services/src/model_provider/account_provider_api_client.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- class AccountProviderApiClient 19; public methods: constructor, fetchRemoteData

(c) leans on:
- packages/services/src/model-provider/accountProviderApiTypes.ts -> crates/zc-services/src/model_provider/account_provider_api_types.rs [skeleton]: type RemoteEnvelope
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderApiKeyResolver.ts

(a) 97 lines; ledger id 1995; Rust file crates/zc-services/src/model_provider/account_provider_api_key_resolver.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function pickOrgAndProject 18
- class AccountProviderApiKeyResolver 58; public methods: constructor, resolveProviderApiKey, resolveProviderMaterial

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/model-provider/accountProviderApiTypes.ts -> crates/zc-services/src/model_provider/account_provider_api_types.rs [skeleton]: DEFAULT_ORG_NAME, DEFAULT_PROJECT_NAME, type AccountApiProviderId, type RemoteCustomerInfo
- packages/services/src/providers/api/apiEndpoints.ts -> crates/zc-services/src/providers/api/api_endpoints.rs [skeleton]: ZAI_API_HOST
- packages/shared/src/oauth.ts -> crates/zc-shared/src/oauth.rs [ported]: ZAI_PROVIDER_ID
- packages/shared/src/project-access-token-client.ts -> crates/zc-shared/src/project_access_token_client.rs [ported]: ProjectAccessTokenClient, type ProjectAccessTokenMaterial
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: resolveBigModelApiOrigin

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderApiKeyResolver.test.ts, 38, 1

(e) what it does to the world (calls):
- environment 1: process.env 1

## packages/services/src/model-provider/accountProviderCredentialKey.ts

(a) 42 lines; ledger id 1998; Rust file crates/zc-services/src/model_provider/account_provider_credential_key.rs (skeleton)

(b) exports (kind name line):
- type AccountProviderCredentialScope 1
- function accountProviderCredentialKey 20

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderCredentialKey.test.ts, 31, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderCredentialService.ts

(a) 72 lines; ledger id 1999; Rust file crates/zc-services/src/model_provider/account_provider_credential_service.rs (skeleton)

(b) exports (kind name line):
- interface AccountProviderCredentialService 21
- function createAccountProviderCredentialService 29

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/project-access-token-client.ts -> crates/zc-shared/src/project_access_token_client.rs [ported]: type ProjectAccessTokenMaterial

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderConfigSource.test.ts, 186, 2
- packages/services/test/accountProviderCredentialService.test.ts, 92, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderCredentialStore.ts

(a) 52 lines; ledger id 2000; Rust file crates/zc-services/src/model_provider/account_provider_credential_store.rs (skeleton)

(b) exports (kind name line):
- interface AccountProviderCredentialStore 3
- interface AccountProviderCredentialStoreOptions 9
- function createAccountProviderCredentialStore 18

(c) leans on:
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderCredentialStore.test.ts, 52, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderInvalidation.ts

(a) 40 lines; ledger id 2001; Rust file crates/zc-services/src/model_provider/account_provider_invalidation.rs (skeleton)

(b) exports (kind name line):
- interface SettingUpdatedEvent 1
- function bindAccountProviderInvalidation 22

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderInvalidation.test.ts, 42, 1
- packages/services/test/providerProvisioningAccountRefresh.test.ts, 291, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderRequestAuthService.ts

(a) 168 lines; ledger id 2002; Rust file crates/zc-services/src/model_provider/account_provider_request_auth_service.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface AccountRequestAuthMaterial 13
- interface AccountRequestAuthInput 21
- interface AccountAccessIdentityInput 30
- class AccountRequestCredentialUnavailableError 35; public methods: constructor
- interface AccountRequestAuthResolver 42
- function createAccountProviderRequestAuthService 164

(c) leans on:
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/oauth.ts -> crates/zc-shared/src/oauth.rs [ported]: BIGMODEL_PROVIDER_ID, ZAI_PROVIDER_ID, type OAuthProviderId
- packages/shared/src/project-access-token-client.ts -> crates/zc-shared/src/project_access_token_client.rs [ported]: type ProjectAccessTokenMaterial
- packages/shared/src/request-security-edition/verification-policy.ts -> crates/zc-shared/src/request_security_edition/verification_policy.rs [ported]: type RequestVerificationReason
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAccountAccess, type ZCodeProviderAccountAccess
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderRequestAuthService.test.ts, 176, 7
- packages/services/test/accountRequestAuthScope.test.ts, 127, 3
- packages/services/test/accountRequestAuthService.test.ts, 24, 1
- packages/services/test/zcodeAgentService.accountRequestAuth.test.ts, 173, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/accountProviderTeamPlanRequestKey.ts

(a) 88 lines; ledger id 2003; Rust file crates/zc-services/src/model_provider/account_provider_team_plan_request_key.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function resolveAccountTeamPlanRuntimeApiKey 28
- function resolveAccountTeamPlanRuntimeMaterial 34

(c) leans on:
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/oauth.ts -> crates/zc-shared/src/oauth.rs [ported]: BIGMODEL_PROVIDER_ID, ZAI_PROVIDER_ID
- packages/shared/src/project-access-token-client.ts -> crates/zc-shared/src/project_access_token_client.rs [ported]: ProjectAccessTokenClient, type ProjectAccessTokenMaterial
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAccountAccess
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: resolveBigModelApiOrigin, resolveZaiBusinessBaseUrl

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderTeamPlanRequestKey.test.ts, 88, 1

(e) what it does to the world (calls):
- environment 2: process.env 2

## packages/services/src/model-provider/accountRequestAuthService.ts

(a) 42 lines; ledger id 2004; Rust file crates/zc-services/src/model_provider/account_request_auth_service.rs (skeleton)

(b) exports (kind name line):
- interface IAccountRequestAuthService 15
- function createAccountRequestAuthService 21
- interface AccountRequestAuthInput 37; passed on from packages/services/src/model-provider/accountProviderRequestAuthService.ts
- interface AccountAccessIdentityInput 37; passed on from packages/services/src/model-provider/accountProviderRequestAuthService.ts
- interface AccountRequestAuthMaterial 37; passed on from packages/services/src/model-provider/accountProviderRequestAuthService.ts
- interface AccountRequestAuthResolver 37; passed on from packages/services/src/model-provider/accountProviderRequestAuthService.ts

(c) leans on:
- packages/services/src/model-provider/accountProviderRequestAuthService.ts -> crates/zc-services/src/model_provider/account_provider_request_auth_service.rs [skeleton]: type AccountAccessIdentityInput, type AccountRequestAuthInput, type AccountRequestAuthMaterial, type AccountRequestAuthResolver
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAccountAccess, type ZCodeProviderAccountAccess

(d) tests that import it (path, lines, cases):
- packages/services/test/accountRequestAuthService.test.ts, 24, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/codingPlanProviderAvailability.ts

(a) 568 lines; ledger id 2005; Rust file crates/zc-services/src/model_provider/coding_plan_provider_availability.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- type CodingPlanUnavailableReason 39
- type CodingPlanAvailabilityResult 89
- interface CodingPlanAvailabilityProvider 95
- function validateCodingPlanProviderAvailability 102
- function validateZaiAccountProviderAvailability 129
- function validateBigModelAccountProviderAvailability 145

(c) leans on:
- NO LEDGER ROW (banned by path): packages/services/src/bigmodel/codingPlanEntitlement.ts: fetchPersonalCodingPlanEntitlement, fetchTeamCodingPlanEntitlement
- NO LEDGER ROW (banned by path): packages/services/src/bigmodel/teamPlanApiKey.ts: type BigModelTeamPlanBizContext
- NO LEDGER ROW (banned by path): packages/services/src/coding-plan-subscription/bigmodelCodingPlanSubscriptionProvider.ts: createBigModelLoginAuthHeaders, createZaiLoginAuthHeaders
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- NO LEDGER ROW (banned by path): packages/services/src/model-provider/bigmodelStartPlanZcodeJwt.ts: resolveBigModelStartPlanZcodeJwt
- NO LEDGER ROW (banned by path): packages/services/src/model-provider/zaiStartPlanBilling.ts: buildZaiStartPlanBalanceUrl, fetchZaiStartPlanBalanceEnvelope, resolveZaiStartPlanBalanceModelIds, type ZaiStartPlanBalanceEnvelope
- packages/services/src/providers/api/apiJson.ts -> crates/zc-services/src/providers/api/api_json.rs [skeleton]: readApiJson
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: ApiError, type ApiClient
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/oauth.ts -> crates/zc-shared/src/oauth.rs [ported]: BIGMODEL_PROVIDER_ID, ZAI_PROVIDER_ID
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- packages/shared/src/provider-family-connection-selection.ts -> crates/zc-shared/src/provider_family_connection_selection.rs [ported]: type ProviderFamilyConnectionSelectionSettings
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: buildBigModelApiUrl, buildRuntimeZaiBusinessUrl, resolveBigModelApiOrigin

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 4: process.env 4
- clock 3: Date.now 3

## packages/services/src/model-provider/accountProviderConnectionResolver.ts

(a) 361 lines; ledger id 1997; Rust file crates/zc-services/src/model_provider/account_provider_connection_resolver.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface AccountProviderConnectionSettings 28
- interface AccountProviderFamilyAvailabilityInput 35
- type AccountProviderFamilyAvailabilityResolver 41
- interface AccountProviderConnectionResolverOptions 45
- interface CodingPlanFamilyAvailabilityResolverOptions 57
- interface AccountProviderConfigSourceOptions 64
- function createAccountProviderConnectionResolver 83
- function createAccountProviderConfigSource 293
- function createCodingPlanFamilyAvailabilityResolver 303
- function resolveCurrentAccountAccess 324

(c) leans on:
- packages/provider/src/account-provider-resolution.ts -> crates/zc-provider/src/account_provider_resolution.rs [ported]: createAccountProviderConfigResolver, type AccountProviderConnectionResolver, type AccountProviderConnectionResult
- packages/provider/src/account-provider-service.ts -> crates/zc-provider/src/account_provider_service.rs [ported]: AccountProviderService
- packages/provider/src/sources.ts -> crates/zc-provider/src/sources.rs [ported]: type ProviderConfigSnapshot, type ProviderSource
- packages/services/src/model-provider/codingPlanProviderAvailability.ts -> crates/zc-services/src/model_provider/coding_plan_provider_availability.rs [skeleton]: type CodingPlanAvailabilityProvider, type CodingPlanAvailabilityResult, type CodingPlanUnavailableReason, validateBigModelAccountProviderAvailability, validateZaiAccountProviderAvailability
- packages/shared/src/account-provider-state.ts -> crates/zc-shared/src/account_provider_state.rs [ported]: type AccountProviderUnavailableReason
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/provider-family-connection-selection.ts -> crates/zc-shared/src/provider_family_connection_selection.rs [ported]: type ProviderFamilyConnectionSelectionSettings
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAccountAccess, type ZCodeProviderAccountAccess
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:util [NONE FOUND]: isDeepStrictEqual

(d) tests that import it (path, lines, cases):
- packages/services/test/accountProviderConfigSource.test.ts, 186, 2
- packages/services/test/providerProvisioningAccountRefresh.test.ts, 291, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/legacyModelProviderSerialized.ts

(a) 881 lines; ledger id 2006; Rust file crates/zc-services/src/model_provider/legacy_model_provider_serialized.rs (skeleton)

(b) exports (kind name line):
- interface ClaudeModelMapping 4
- interface ProviderModelMappings 15
- interface ModelProviderEndpoints 21
- type RemoteProviderSchema 34
- type ModelProviderSupportedFormat 36
- type ModelProviderApiFormat 38
- type ModelProviderCatalogSourceId 43
- type ModelProviderKind 45
- type ModelProviderModality 47
- interface ProviderOptionsPatch 49
- interface ModelProviderReasoningSpec 54
- function stripModelProviderReasoningPatches 59
- interface ModelProviderCatalogModel 68
- interface ModelProviderCatalogProvider 84
- interface ModelProviderCatalogFile 95
- interface ModelProviderModelConfig 100
- type ModelProviderModelEntry 108
- type ModelProviderSource 110
- type ModelProviderSystemDisabledReason 112
- interface ModelProviderConfig 119
- interface ModelProviderStoreFile 151
- constant modelProviderApiFormatSchema 171
- constant modelProviderKindSchema 177
- constant modelProviderCatalogSourceIdSchema 179
- constant modelProviderModalitySchema 181
- constant providerOptionsPatchSchema 187
- constant modelProviderReasoningSpecSchema 192
- constant modelProviderEndpointPathsSchema 200
- constant modelProviderCatalogModelSchema 210
- constant modelProviderCatalogProviderSchema 226
- constant modelProviderCatalogFileSchema 234
- constant modelProviderModelConfigSchema 239
- constant modelProviderSourceSchema 247
- constant modelProviderSystemDisabledReasonSchema 249
- constant modelProviderEndpointsSchema 263
- constant legacyModelProviderConfigSchema 271
- constant legacyModelProviderListSchema 293
- constant modelProviderConfigSchema 295
- constant modelProviderListSchema 320
- constant modelProviderStoreFileSchema 322
- constant modelProviderDisplayOrderStateSchema 327
- function stripLegacyClaudeProviderMappings 332
- constant MODEL_PROVIDER_NEW_MODEL_CONTEXT_WINDOW 344
- constant MODEL_ONE_MILLION_CONTEXT_WINDOW 348
- function resolveModelProviderContextWindow 350
- function isModelProviderModelConfig 359
- function getModelProviderModelIds 365
- function mapModelProviderSupportedFormatToKind 386
- function createModelProviderModelConfig 401
- function resolveModelProviderDefaultKind 451
- function resolveModelProviderKindApiFormat 480
- function mapModelProviderApiFormatToKind 491
- function getDefaultModelProviderEndpointPathForKind 504
- function normalizeModelProviderBaseUrlForKind 578
- function normalizeModelProviderConfiguredBaseUrl 599
- function resolveModelProviderRuntimeBaseUrl 605
- function getModelProviderEndpointKinds 625
- function migrateLegacyModelProviderConfig 719
- function migrateLegacyModelProviderListToStoreFile 785
- function getDefaultModelSupportedFormatsFromEndpoints 793
- function getDefaultModelSupportedFormatsFromApiFormat 815
- function resolveModelProviderApiFormat 828
- function resolveModelProviderBaseUrl 861

(c) leans on:
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/test/legacyPersonalProviderConfigImporter.test.ts, 413, 11

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/legacyPersonalProviderConfigImporter.ts

(a) 147 lines; ledger id 2007; Rust file crates/zc-services/src/model_provider/legacy_personal_provider_config_importer.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function importLegacyPersonalProviderConfig 37

(c) leans on:
- packages/provider/src/config-service.ts -> crates/zc-provider/src/config_service.rs [ported]: type ProviderConfigLayerUpdate
- packages/provider/src/config/model-config.ts -> crates/zc-provider/src/config/model_config.rs [ported]: ModelConfig, ModelConfigRules, ModelPropertiesConfig
- packages/provider/src/config/provider-config.ts -> crates/zc-provider/src/config/provider_config.rs [ported]: ApiKeyAccessConfig, ProviderApiConfig, ProviderConfig, ProviderConfigMap
- packages/services/src/model-provider/legacyModelProviderSerialized.ts -> crates/zc-services/src/model_provider/legacy_model_provider_serialized.rs [skeleton]: isModelProviderModelConfig, normalizeModelProviderConfiguredBaseUrl, resolveModelProviderApiFormat, resolveModelProviderRuntimeBaseUrl, type ModelProviderConfig, type ModelProviderModelEntry
- packages/shared/src/model-provider-types.ts -> crates/zc-shared/src/model_provider_types.rs [ported]: BUILTIN_PROVIDER_TEMPLATE_IDS

(d) tests that import it (path, lines, cases):
- packages/services/test/legacyPersonalProviderConfigImporter.test.ts, 413, 11
- packages/services/test/legacyProviderUpgrade.test.ts, 181, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/legacyTeamOrganizationResolver.ts

(a) 53 lines; ledger id 2008; Rust file crates/zc-services/src/model_provider/legacy_team_organization_resolver.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function createLegacyTeamOrganizationResolver 15

(c) leans on:
- packages/services/src/model-provider/accountProviderApiTypes.ts -> crates/zc-services/src/model_provider/account_provider_api_types.rs [skeleton]: type RemoteCustomerInfo, type RemoteEnvelope
- packages/services/src/setting/legacyAccountConnectionSettings.ts -> crates/zc-services/src/setting/legacy_account_connection_settings.rs [skeleton]: type LegacyTeamConnection
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: resolveBigModelApiOrigin, resolveZaiBusinessBaseUrl

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 2: process.env 2

## packages/services/src/model-provider/legacyZCodeConfigProviderReader.ts

(a) 1005 lines; ledger id 2009; Rust file crates/zc-services/src/model_provider/legacy_z_code_config_provider_reader.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function readLegacyZCodeConfigProviders 934

(c) leans on:
- packages/services/src/model-provider/legacyModelProviderSerialized.ts -> crates/zc-services/src/model_provider/legacy_model_provider_serialized.rs [skeleton]: MODEL_PROVIDER_NEW_MODEL_CONTEXT_WINDOW, createModelProviderModelConfig, getDefaultModelProviderEndpointPathForKind, getDefaultModelSupportedFormatsFromApiFormat, getDefaultModelSupportedFormatsFromEndpoints, getModelProviderModelIds, isModelProviderModelConfig, legacyModelProviderListSchema, mapModelProviderSupportedFormatToKind, migrateLegacyModelProviderConfig, modelProviderApiFormatSchema, modelProviderCatalogSourceIdSchema, modelProviderEndpointsSchema, modelProviderKindSchema, modelProviderReasoningSpecSchema, modelProviderSourceSchema, modelProviderSystemDisabledReasonSchema, normalizeModelProviderBaseUrlForKind, normalizeModelProviderConfiguredBaseUrl, resolveModelProviderApiFormat, resolveModelProviderContextWindow, resolveModelProviderDefaultKind, resolveModelProviderKindApiFormat, resolveModelProviderRuntimeBaseUrl, stripLegacyClaudeProviderMappings, stripModelProviderReasoningPatches, type ModelProviderApiFormat, type ModelProviderCatalogSourceId, type ModelProviderConfig, type ModelProviderEndpoints, type ModelProviderKind, type ModelProviderModality, type ModelProviderModelConfig, type ModelProviderReasoningSpec, type ModelProviderSource, type ModelProviderSystemDisabledReason, type ProviderModelMappings
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- packages/shared/src/model-provider-types.ts -> crates/zc-shared/src/model_provider_types.rs [ported]: BUILTIN_MODEL_PROVIDER_IDS
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: resolveBigModelApiOrigin, resolveRuntimeZCodeEnv
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside zod [STANDS crates/zc-schema/src/schema.rs]: z

(d) tests that import it (path, lines, cases):
- packages/services/test/legacyProviderUpgrade.test.ts, 181, 1

(e) what it does to the world (calls):
- file system 1: readFile 1
- environment 1: process.env 1
- clock 1: Date.now 1

## packages/services/src/model-provider/offPeakModelSelectionView.ts

(a) 19 lines; ledger id 2010; Rust file crates/zc-services/src/model_provider/off_peak_model_selection_view.rs (skeleton)

(b) exports (kind name line):
- function buildOffPeakModelSelectionView 9

(c) leans on:
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: projectModelSelectionProviderView, type ModelSelectionView
- packages/provider/src/registry.ts -> crates/zc-provider/src/registry.rs [ported]: type ProviderRegistryView
- packages/shared/src/off-peak-types.ts -> crates/zc-shared/src/off_peak_types.rs [ported]: OFF_PEAK_PROVIDER_IDS

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/providerConfigRuntime.ts

(a) 96 lines; ledger id 2011; Rust file crates/zc-services/src/model_provider/provider_config_runtime.rs (skeleton)

(b) exports (kind name line):
- interface ProviderConfigRuntimeOptions 15
- class ProviderConfigRuntime 33; public methods: constructor, dispose, onDidCheckZCodeBuiltin, personalRepository, refreshZCodeBuiltin, resolveZCodeBuiltinActiveFilePath, start
- function createProviderConfigRuntime 92

(c) leans on:
- packages/provider-node/src/personal-provider-config-repository.ts -> crates/zc-provider-node/src/personal_provider_config_repository.rs [ported]: type PersonalProviderConfigRecoveryEvent
- packages/provider-node/src/provider-config-runtime.ts -> crates/zc-provider-node/src/provider_config_runtime.rs [ported]: NodeProviderConfigRuntime, type NodeProviderConfigRuntimeOptions
- packages/provider-node/src/runtime-paths.ts -> crates/zc-provider-node/src/runtime_paths.rs [ported]: PERSONAL_PROVIDER_CONFIG_FILE_NAME
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/model-provider/legacyModelProviderSerialized.ts -> crates/zc-services/src/model_provider/legacy_model_provider_serialized.rs [skeleton]: type ModelProviderConfig
- packages/services/src/model-provider/legacyPersonalProviderConfigImporter.ts -> crates/zc-services/src/model_provider/legacy_personal_provider_config_importer.rs [skeleton]: importLegacyPersonalProviderConfig
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/providerBuiltinRecovery.test.ts, 84, 1
- packages/services/test/providerProvisioningRealStores.test.ts, 524, 11
- packages/services/test/providerRuntime.test.ts, 849, 10
- packages/services/test/retiredZhipuProviderMigration.test.ts, 217, 6

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/providerProvisioning.ts

(a) 13 lines; ledger id 2013; Rust file crates/zc-services/src/model_provider/provider_provisioning.rs (skeleton)

(b) exports (kind name line):
- interface IProviderProvisioningTargetService 6
- constant IProviderProvisioningTargetService 10

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/provider-provisioning.ts -> crates/zc-shared/src/provider_provisioning.rs [ported]: type ProviderProvisioningEnvelope, type ProviderProvisioningResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/providerProvisioningSource.ts

(a) 176 lines; ledger id 2014; Rust file crates/zc-services/src/model_provider/provider_provisioning_source.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant PROVIDER_PROVISIONING_OAUTH_CREDENTIAL_KEYS 21
- interface ProviderProvisioningSource 32
- interface ProviderProvisioningSourceOptions 36
- function createProviderProvisioningSource 45
- function readProvisionablePersonalConfig 73
- function resolveCredentialFilePath 157
- function listProviderProvisioningCredentialKeys 162

(c) leans on:
- packages/provider-node/src/provider-config-file-codec.ts -> crates/zc-provider-node/src/provider_config_file_codec.rs [ported]: decodeProviderConfigFile, encodeProviderConfigFile
- packages/provider/src/config-service.ts -> crates/zc-provider/src/config_service.rs [ported]: type PersonalProviderConfigRepository, type ProviderConfigLayerSnapshot
- NO LEDGER ROW: packages/services/src/credential/providers/credentialCipherProvider.ts: createCredentialCipherProvider, type CredentialCipherProvider
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/shared/src/provider-provisioning.ts -> crates/zc-shared/src/provider_provisioning.rs [ported]: providerProvisioningEnvelopeSchema, type ProviderProvisioningCredentialEntry, type ProviderProvisioningEnvelope
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/providerProvisioningFileIntegration.test.ts, 262, 7
- packages/services/test/providerProvisioningSource.test.ts, 124, 2
- packages/services/test/providerProvisioningTarget.test.ts, 396, 15

(e) what it does to the world (calls):
- file system 3: readFile 3

## packages/services/src/model-provider/remoteModelCatalog.ts

(a) 108 lines; ledger id 2018; Rust file crates/zc-services/src/model_provider/remote_model_catalog.rs (skeleton)

(b) exports (kind name line):
- type RemoteModelCatalogExecutor 17
- function createRemoteModelCatalogExecutor 25

(c) leans on:
- packages/provider/src/model-listing.ts -> crates/zc-provider/src/model_listing.rs [ported]: buildRemoteModelListRequest, parseRemoteModelListPage, type RemoteModelCatalogRequest, type RemoteModelCatalogResult

(d) tests that import it (path, lines, cases):
- packages/services/test/remoteModelCatalog.test.ts, 210, 14

(e) what it does to the world (calls):
- network 1: fetch 1

## packages/services/src/model-provider/providerFacadeServices.ts

(a) 284 lines; ledger id 2012; Rust file crates/zc-services/src/model_provider/provider_facade_services.rs (skeleton)

(b) exports (kind name line):
- interface IProviderSettingsService 33
- constant IProviderSettingsService 78
- interface ProviderSettingsConnectivityTestInput 82
- interface ProviderSettingsConnectivityRequest 89
- type ProviderSettingsConnectivityTester 96
- interface IModelSelectionService 100
- interface ModelSelectionConfiguredDefaultSource 105
- constant IModelSelectionService 110
- function createProviderSettingsService 114
- function createModelSelectionService 225
- interface ProviderSettingsProviderView 26; passed on from packages/provider/src/facades.ts
- interface ModelSelectionView 26; passed on from packages/provider/src/facades.ts
- interface ModelSelectionViewInput 26; passed on from packages/provider/src/facades.ts
- interface ProviderSettingsView 26; passed on from packages/provider/src/facades.ts

(c) leans on:
- packages/provider/src/config/ids.ts -> crates/zc-provider/src/config/ids.rs [ported]: type ModelId, type ProviderId
- packages/provider/src/config/model-config.ts -> crates/zc-provider/src/config/model_config.rs [ported]: type ModelConfigObject
- packages/provider/src/config/provider-config.ts -> crates/zc-provider/src/config/provider_config.rs [ported]: type ProviderConfigObject
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: type ModelConfigResolution, type ModelSelectionFacade, type ModelSelectionView, type ModelSelectionViewInput, type ProviderSettingsCreationResult, type ProviderSettingsFacade, type ProviderSettingsProviderView, type ProviderSettingsView, type ResolveModelConfigInput, type SavePersonalModelDraftInput
- packages/provider/src/model-listing.ts -> crates/zc-provider/src/model_listing.rs [ported]: type RemoteModelCatalogRequest, type RemoteModelCatalogResult
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/model-provider/remoteModelCatalog.ts -> crates/zc-services/src/model_provider/remote_model_catalog.rs [skeleton]: type RemoteModelCatalogExecutor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/model-provider-types.ts -> crates/zc-shared/src/model_provider_types.rs [ported]: type ModelConnectivityResult
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection

(d) tests that import it (path, lines, cases):
- packages/services/test/providerBalanceTargetResolver.test.ts, 93, 5
- packages/services/test/providerFacadeServices.test.ts, 229, 5
- packages/ui/test/providerSettingsSnapshot.test.ts, 58, 2
- packages/ui/test/remoteModelDetectionRuntime.test.ts, 156, 1
- packages/ui/test/rootProviderStateRefresh.test.ts, 18, 1
- packages/ui/test/useDraftConfigControl.test.ts, 1256, 22
- packages/ui/test/useModelProviders.test.ts, 359, 8
- packages/ui/test/useModelSelectionView.test.ts, 270, 10
- packages/ui/test/useProviderSettingsView.test.ts, 121, 4
- packages/ui/test/useWorkspaceModelSelectionView.test.ts, 62, 2
- packages/ui/test/v4DraftModelReadinessGate.test.ts, 97, 4

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/providerRuntime.ts

(a) 228 lines; ledger id 2016; Rust file crates/zc-services/src/model_provider/provider_runtime.rs (skeleton)

(b) exports (kind name line):
- interface ProviderRuntimeOptions 32
- interface ProviderRuntimeDependencies 37
- class EmptyAccountProviderConfigSource 54; public methods: constructor, onDidChange, read
- class ProviderRuntime 67; public methods: constructor, dispose, start
- function createProviderRuntime 208
- function createProviderRuntimeFromConfigRuntime 224

(c) leans on:
- packages/provider-node/src/model-selection-config-repository.ts -> crates/zc-provider-node/src/model_selection_config_repository.rs [ported]: NodeModelSelectionConfigRepository
- packages/provider-node/src/model-selection-facade.ts -> crates/zc-provider-node/src/model_selection_facade.rs [ported]: createNodeModelSelectionFacade
- packages/provider/src/facades.ts -> crates/zc-provider/src/facades.rs [ported]: ProviderSettingsFacade, type ProviderSettingsMutationTarget
- packages/provider/src/registry-service.ts -> crates/zc-provider/src/registry_service.rs [ported]: ProviderRegistryService
- packages/provider/src/sources.ts -> crates/zc-provider/src/sources.rs [ported]: createFailClosedAccountProviderConfigSnapshot, type AccountProviderConfigSnapshot, type ProviderConfigSnapshot, type ProviderSource
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/model-provider/providerConfigRuntime.ts -> crates/zc-services/src/model_provider/provider_config_runtime.rs [skeleton]: createProviderConfigRuntime, type ProviderConfigRuntime, type ProviderConfigRuntimeOptions
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: createModelSelectionService, createProviderSettingsService, type IModelSelectionService, type IProviderSettingsService, type ModelSelectionConfiguredDefaultSource, type ProviderSettingsConnectivityTester
- packages/services/src/model-provider/remoteModelCatalog.ts -> crates/zc-services/src/model_provider/remote_model_catalog.rs [skeleton]: createRemoteModelCatalogExecutor

(d) tests that import it (path, lines, cases):
- packages/services/test/cheaperInferencePreset.test.ts, 82, 2
- packages/services/test/providerBuiltinRecovery.test.ts, 84, 1
- packages/services/test/providerProvisioningRealStores.test.ts, 524, 11
- packages/services/test/providerRuleFileIntegration.test.ts, 79, 1
- packages/services/test/providerRuntime.test.ts, 849, 10
- packages/ui/test/remoteModelDetectionRuntime.test.ts, 156, 1

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/providerProvisioningTarget.ts

(a) 399 lines; ledger id 2015; Rust file crates/zc-services/src/model_provider/provider_provisioning_target.rs (skeleton)

(b) exports (kind name line):
- interface ProviderProvisioningTargetOptions 31
- function createProviderProvisioningTarget 53

(c) leans on:
- packages/provider-node/src/provider-config-file-codec.ts -> crates/zc-provider-node/src/provider_config_file_codec.rs [ported]: decodeProviderConfigFile, encodeProviderConfigFile
- packages/provider/src/account-provider-service.ts -> crates/zc-provider/src/account_provider_service.rs [ported]: type AccountProviderService
- packages/provider/src/config-service.ts -> crates/zc-provider/src/config_service.rs [ported]: type PersonalProviderConfigRepository, type ProviderConfigLayerUpdate
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/services/src/model-provider/providerProvisioning.ts -> crates/zc-services/src/model_provider/provider_provisioning.rs [skeleton]: type IProviderProvisioningTargetService
- packages/services/src/model-provider/providerProvisioningSource.ts -> crates/zc-services/src/model_provider/provider_provisioning_source.rs [skeleton]: PROVIDER_PROVISIONING_OAUTH_CREDENTIAL_KEYS, readProvisionablePersonalConfig
- packages/services/src/model-provider/providerRuntime.ts -> crates/zc-services/src/model_provider/provider_runtime.rs [skeleton]: type ProviderRuntime
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/shared/src/node/privateFilePersistence.ts -> crates/zc-shared/src/node/private_file_persistence.rs [ported]: atomicWritePrivateTextFile, withFileLock
- packages/shared/src/provider-provisioning.ts -> crates/zc-shared/src/provider_provisioning.rs [ported]: isProviderProvisioningAccountCredentialKey, providerProvisioningEnvelopeSchema, providerProvisioningResultSchema, type ProviderProvisioningEnvelope, type ProviderProvisioningErrorCode, type ProviderProvisioningResult
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile

(d) tests that import it (path, lines, cases):
- packages/services/test/providerProvisioningAccountRefresh.test.ts, 291, 1
- packages/services/test/providerProvisioningFileIntegration.test.ts, 262, 7
- packages/services/test/providerProvisioningRealStores.test.ts, 524, 11
- packages/services/test/providerProvisioningTarget.test.ts, 396, 15

(e) what it does to the world (calls):
- file system 1: readFile 1
- clock 1: Date.now 1

## packages/services/src/model-provider/providerSettingsConnectivity.ts

(a) 44 lines; ledger id 2017; Rust file crates/zc-services/src/model_provider/provider_settings_connectivity.rs (skeleton)

(b) exports (kind name line):
- function createProviderSettingsConnectivityTester 21
- type ModelConnectivityResult 44; passed on from packages/shared/src/model-provider-types.ts

(c) leans on:
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: type ProviderSettingsConnectivityTester
- packages/shared/src/model-provider-types.ts -> crates/zc-shared/src/model_provider_types.rs [ported]: type ModelConnectivityResult

(d) tests that import it (path, lines, cases):
- packages/services/test/providerSettingsConnectivity.test.ts, 47, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/model-provider/zcodeBuiltinRemoteConfig.ts

(a) 23 lines; ledger id 2019; Rust file crates/zc-services/src/model_provider/zcode_builtin_remote_config.rs (skeleton)

(b) exports (kind name line):
- interface FetchZCodeBuiltinRemoteReleaseOptions 4
- function fetchZCodeBuiltinRemoteRelease 13

(c) leans on:
- packages/provider-node/src/zcode-builtin-download.ts -> crates/zc-provider-node/src/zcode_builtin_download.rs [ported]: downloadZCodeBuiltinRelease
- packages/provider-node/src/zcode-builtin-release.ts -> crates/zc-provider-node/src/zcode_builtin_release.rs [ported]: type ZCodeBuiltinRelease
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
