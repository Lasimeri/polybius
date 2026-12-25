# Port sheet: plugins (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 6, lines: 508 (service-order.tsv gives the node 508 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 3 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/zcode_agent/zcode_agent.rs, crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 134.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/plugins/installedPluginRoots.ts (file layer 0)
2. packages/services/src/plugins/officialPluginCache.ts (file layer 0)
3. packages/services/src/plugins/pluginManagement.ts (file layer 1)
4. packages/services/src/plugins/plugins.ts (file layer 1)
5. packages/services/src/plugins/pluginsService.ts (file layer 2)
6. packages/services/src/plugins/pluginManagementService.ts (file layer 4)

## packages/services/src/plugins/installedPluginRoots.ts

(a) 65 lines; ledger id 2131; Rust file crates/zc-services/src/plugins/installed_plugin_roots.rs (skeleton)

(b) exports (kind name line):
- interface InstalledPluginRoot 4
- function readInstalledPluginRoots 18

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 1: readFile 1

## packages/services/src/plugins/officialPluginCache.ts

(a) 69 lines; ledger id 2132; Rust file crates/zc-services/src/plugins/official_plugin_cache.rs (skeleton)

(b) exports (kind name line):
- constant ZCODE_OFFICIAL_PLUGIN_MARKETPLACE 4
- constant DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS 10
- interface OfficialPluginCacheRoot 20
- function scanOfficialPluginCacheRoots 32

(c) leans on:
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readdir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: readdir 2

## packages/services/src/plugins/pluginManagement.ts

(a) 121 lines; ledger id 2133; Rust file crates/zc-services/src/plugins/plugin_management.rs (skeleton)

(b) exports (kind name line):
- interface IPluginManagementService 47
- constant IPluginManagementService 91
- function withPluginTelemetry 96

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: type ZCodeAgentAddPluginMarketplaceParams, type ZCodeAgentCancelPluginOperationParams, type ZCodeAgentConfigurePluginParams, type ZCodeAgentDescribePluginParams, type ZCodeAgentInstallPluginParams, type ZCodeAgentPluginReferenceCatalogParams, type ZCodeAgentPluginViewParams, type ZCodeAgentRemovePluginMarketplaceParams, type ZCodeAgentResetPluginConfigParams, type ZCodeAgentResolveSuggestedPluginReferenceParams, type ZCodeAgentRestoreBuiltinPluginParams, type ZCodeAgentSetPluginEnabledParams, type ZCodeAgentUninstallPluginParams, type ZCodeAgentUpdatePluginMarketplaceParams, type ZCodeAgentUpdatePluginParams, type ZCodeAgentValidatePluginParams
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginOperationProgressNotification, type ZCodePluginsCancelOperationResult, type ZCodePluginsConfigureResult, type ZCodePluginsDescribeResult, type ZCodePluginsInstallResult, type ZCodePluginsListResult, type ZCodePluginsMarketplaceMutationResult, type ZCodePluginsOverviewResult, type ZCodePluginsReferenceCatalogResult, type ZCodePluginsRestoreBuiltinResult, type ZCodePluginsSetEnabledResult, type ZCodePluginsUninstallResult, type ZCodePluginsValidateResult

(d) tests that import it (path, lines, cases):
- packages/ui/test/pluginManagementStore.test.ts, 1022, 29

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugins/pluginManagementService.ts

(a) 113 lines; ledger id 2134; Rust file crates/zc-services/src/plugins/plugin_management_service.rs (skeleton)

(b) exports (kind name line):
- interface PluginManagementServiceDependencies 8
- function createPluginManagementService 33

(c) leans on:
- packages/services/src/plugins/pluginManagement.ts -> crates/zc-services/src/plugins/plugin_management.rs [skeleton]: type IPluginManagementService
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts -> crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs [skeleton]: (whole module)

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: Date.now 1

## packages/services/src/plugins/plugins.ts

(a) 54 lines; ledger id 2135; Rust file crates/zc-services/src/plugins/plugins.rs (skeleton)

(b) exports (kind name line):
- interface IPluginsService 9
- constant IPluginsService 54

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/plugin-types.ts -> crates/zc-shared/src/plugin_types.rs [ported]: type PluginScope, type PluginsOverviewResult
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginsMarketplaceMutationResult

(d) tests that import it (path, lines, cases):
- packages/ui/test/pluginStore.test.ts, 207, 7

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugins/pluginsService.ts

(a) 86 lines; ledger id 2136; Rust file crates/zc-services/src/plugins/plugins_service.rs (skeleton)

(b) exports (kind name line):
- function createPluginsService 21

(c) leans on:
- packages/services/src/plugins/plugins.ts -> crates/zc-services/src/plugins/plugins.rs [skeleton]: type IPluginsService
- packages/shared/src/plugin-types.ts -> crates/zc-shared/src/plugin_types.rs [ported]: type PluginScope, type PluginsOverviewResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
