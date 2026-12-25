# Port sheet: plugin-ui-bridge (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 10, lines: 789 (service-order.tsv gives the node 789 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 11.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/plugin-ui-bridge/module.ts (file layer 0)
2. packages/services/src/plugin-ui-bridge/contract.ts (file layer 1)
3. packages/services/src/plugin-ui-bridge/samplingContract.ts (file layer 2)
4. packages/services/src/plugin-ui-bridge/appToolsContract.ts (file layer 2)
5. packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts (file layer 2)
6. packages/services/src/plugin-ui-bridge/instanceAccounts.ts (file layer 2)
7. packages/services/src/plugin-ui-bridge/pluginUiAppToolsService.ts (file layer 3)
8. packages/services/src/plugin-ui-bridge/pluginUiSamplingService.ts (file layer 3)
9. packages/services/src/plugin-ui-bridge/contract.example.ts (file layer 3)
10. packages/services/src/plugin-ui-bridge/index.ts (file layer 4)

## packages/services/src/plugin-ui-bridge/contract.ts

(a) 135 lines; ledger id 1952; Rust file crates/zc-services/src/plugin_ui_bridge/contract.rs (skeleton)

(b) exports (kind name line):
- interface PluginUiWorkspaceTarget 7
- interface PluginUiPluginScope 13
- interface PluginUiPrepareSandboxParams 21
- interface PluginUiCallToolParams 35
- interface PluginUiCancelToolCallParams 41
- interface PluginUiCallToolResult 45
- interface PluginUiReadResourceParams 53
- interface PluginUiResourceContent 56
- interface PluginUiReadResourceResult 63
- interface PluginUiListResourcesParams 68
- interface PluginUiResourceDescriptor 71
- interface PluginUiListResourcesResult 79
- interface PluginUiListResourceTemplatesResult 83
- interface PluginUiResourceSubscriptionParams 91
- type PluginUiSurfaceEntry 98
- interface IPluginUiBridgeService 107
- constant IPluginUiBridgeService 133

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/mcp-apps/contract.ts -> crates/zc-shared/src/mcp_apps/contract.rs [ported]: type McpToolUiCsp, type PluginSandboxHandle
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginUiSurface

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/contract.test.ts, 82, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/appToolsContract.ts

(a) 47 lines; ledger id 1950; Rust file crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs (skeleton)

(b) exports (kind name line):
- interface PluginUiAppToolInstanceParams 11
- interface PluginUiRegisterAppToolsParams 15
- interface PluginUiRegisterAppToolsResult 18
- interface PluginUiAppToolCallParams 21
- interface PluginUiResolveAppToolCallParams 24
- interface PluginUiAppToolAcceptedResult 28
- interface IPluginUiAppToolsService 32
- constant IPluginUiAppToolsService 45

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: type PluginUiPluginScope
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/mcp-apps/appTools.ts -> crates/zc-shared/src/mcp_apps/app_tools.rs [ported]: type McpAppsAppToolCallResult, type McpAppsAppToolDescriptor

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/instanceAccounts.ts

(a) 41 lines; ledger id 1954; Rust file crates/zc-services/src/plugin_ui_bridge/instance_accounts.rs (skeleton)

(b) exports (kind name line):
- function createPluginUiAccountBindings 6

(c) leans on:
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: type PluginUiPluginScope, type PluginUiPrepareSandboxParams
- packages/shared/src/mcp-apps/instance.ts -> crates/zc-shared/src/mcp_apps/instance.rs [ported]: type McpAppInstance
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/instanceAccounts.test.ts, 52, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/module.ts

(a) 11 lines; ledger id 1955; Rust file crates/zc-services/src/plugin_ui_bridge/module.rs (skeleton)

(b) exports (kind name line):
- constant pluginUiBridgeModule 6

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts

(a) 402 lines; ledger id 1957; Rust file crates/zc-services/src/plugin_ui_bridge/plugin_ui_bridge_service.rs (skeleton)

(b) exports (kind name line):
- interface PluginUiBridgeServiceDependencies 33
- class PluginUiBridgeError 79; public methods: constructor
- function createPluginUiBridgeService 99
- function assertUiReadResourceSize 289
- function pickHtmlContent 311
- function pickHtmlResource 356

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: (whole module), type IPluginUiBridgeService, type PluginUiCallToolParams, type PluginUiCancelToolCallParams, type PluginUiListResourcesParams, type PluginUiPrepareSandboxParams, type PluginUiReadResourceParams, type PluginUiResourceSubscriptionParams, type PluginUiWorkspaceTarget
- packages/shared/src/mcp-apps/contract.ts -> crates/zc-shared/src/mcp_apps/contract.rs [ported]: MCP_APPS_HTML_MAX_BYTES, MCP_APPS_HTML_MIME_TYPES, type McpAppResourceMeta, type PluginSandboxHandle, type PluginSandboxRegisterInput
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- packages/shared/src/mcp-apps/resourceMime.ts -> crates/zc-shared/src/mcp_apps/resource_mime.rs [ported]: MCP_APPS_UI_READ_RESOURCE_MAX_BYTES
- packages/shared/src/mcp-apps/toolMeta.ts -> crates/zc-shared/src/mcp_apps/tool_meta.rs [ported]: normalizeMcpAppResourceMeta
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpReadResourceResult, type ZCodeMcpUiCallToolResult, type ZCodeMcpUiCancelCallResult, type ZCodeMcpUiListResourceTemplatesResult, type ZCodeMcpUiListResourcesResult, type ZCodeMcpUiReadResourceResult, type ZCodePluginsListUiSurfacesResult

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/contract.test.ts, 82, 3
- packages/services/src/plugin-ui-bridge/prepareRaces.test.ts, 66, 2

(e) what it does to the world (calls):
- clock 4: Date.now 4

## packages/services/src/plugin-ui-bridge/pluginUiAppToolsService.ts

(a) 50 lines; ledger id 1956; Rust file crates/zc-services/src/plugin_ui_bridge/plugin_ui_app_tools_service.rs (skeleton)

(b) exports (kind name line):
- interface PluginUiAppToolsServiceDependencies 13
- function createPluginUiAppToolsService 29

(c) leans on:
- packages/services/src/plugin-ui-bridge/appToolsContract.ts -> crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs [skeleton]: type IPluginUiAppToolsService, type PluginUiAppToolAcceptedResult, type PluginUiAppToolCallParams, type PluginUiAppToolInstanceParams, type PluginUiRegisterAppToolsParams, type PluginUiRegisterAppToolsResult, type PluginUiResolveAppToolCallParams
- packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts -> crates/zc-services/src/plugin_ui_bridge/plugin_ui_bridge_service.rs [skeleton]: PluginUiBridgeError

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/samplingContract.ts

(a) 21 lines; ledger id 1959; Rust file crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs (skeleton)

(b) exports (kind name line):
- interface PluginUiSamplingParams 6
- interface PluginUiCancelSamplingParams 10
- interface IPluginUiSamplingService 15
- constant IPluginUiSamplingService 19

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: type PluginUiPluginScope
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- packages/shared/src/mcp-apps/sampling.ts -> crates/zc-shared/src/mcp_apps/sampling.rs [ported]: type McpAppsSamplingResult

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/sampling.test.ts, 38, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/contract.example.ts

(a) 48 lines; ledger id 1951; Rust file crates/zc-services/src/plugin_ui_bridge/contract_example.rs (skeleton)

(b) exports (kind name line):
- function examplePrepareAndMount 4
- function exampleReadBlob 18
- function exampleSample 36

(c) leans on:
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: (whole module), type IPluginUiBridgeService
- packages/services/src/plugin-ui-bridge/samplingContract.ts -> crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs [skeleton]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/contract.test.ts, 82, 3
- packages/services/src/plugin-ui-bridge/sampling.test.ts, 38, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/pluginUiSamplingService.ts

(a) 21 lines; ledger id 1958; Rust file crates/zc-services/src/plugin_ui_bridge/plugin_ui_sampling_service.rs (skeleton)

(b) exports (kind name line):
- function createPluginUiSamplingService 4

(c) leans on:
- packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts -> crates/zc-services/src/plugin_ui_bridge/plugin_ui_bridge_service.rs [skeleton]: PluginUiBridgeError
- packages/services/src/plugin-ui-bridge/samplingContract.ts -> crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs [skeleton]: type IPluginUiSamplingService

(d) tests that import it (path, lines, cases):
- packages/services/src/plugin-ui-bridge/sampling.test.ts, 38, 2

(e) what it does to the world (calls):
- none counted

## packages/services/src/plugin-ui-bridge/index.ts

(a) 13 lines; ledger id 1953; Rust file crates/zc-services/src/plugin_ui_bridge/index.rs (skeleton)

(b) exports (kind name line):
- re-export * of './contract.js' 1
- re-export * of './samplingContract.js' 2
- function createPluginUiSamplingService 3; passed on from packages/services/src/plugin-ui-bridge/pluginUiSamplingService.ts
- re-export * of './appToolsContract.js' 4
- function createPluginUiAppToolsService 5; passed on from packages/services/src/plugin-ui-bridge/pluginUiAppToolsService.ts
- interface PluginUiAppToolsServiceDependencies 5; passed on from packages/services/src/plugin-ui-bridge/pluginUiAppToolsService.ts
- class PluginUiBridgeError 9; passed on from packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts
- function createPluginUiBridgeService 9; passed on from packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts
- interface PluginUiBridgeServiceDependencies 9; passed on from packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts

(c) leans on:
- packages/services/src/plugin-ui-bridge/appToolsContract.ts -> crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs [skeleton]: (re-exports all)
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: (re-exports all)
- packages/services/src/plugin-ui-bridge/pluginUiAppToolsService.ts -> crates/zc-services/src/plugin_ui_bridge/plugin_ui_app_tools_service.rs [skeleton]: createPluginUiAppToolsService, type PluginUiAppToolsServiceDependencies
- packages/services/src/plugin-ui-bridge/pluginUiBridgeService.ts -> crates/zc-services/src/plugin_ui_bridge/plugin_ui_bridge_service.rs [skeleton]: PluginUiBridgeError, createPluginUiBridgeService, type PluginUiBridgeServiceDependencies
- packages/services/src/plugin-ui-bridge/pluginUiSamplingService.ts -> crates/zc-services/src/plugin_ui_bridge/plugin_ui_sampling_service.rs [skeleton]: createPluginUiSamplingService
- packages/services/src/plugin-ui-bridge/samplingContract.ts -> crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs [skeleton]: (re-exports all)

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
