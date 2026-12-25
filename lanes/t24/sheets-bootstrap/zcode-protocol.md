# Port sheet: zc-bootstrap zcode-protocol (the skeletons)

Written by lanes/t24/tools/queue_rest.c (sections (a) to (e) by the code of sheets5.c); paths of the original are relative to its root. Module verdicts: lanes/t24/tools/replacements-map.tsv, by NAMES (run 4); UNASSIGNED = not judged.

- Skeleton files: 63, lines: 16075; READY: 13 files, 1449 lines.
- Skeletons outside this directory that its files wait on: 29 (apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts, apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts, apps/zcode-cli/packages/bootstrap/src/process-resource-sampler.ts, apps/zcode-cli/packages/bootstrap/src/session-execution/contract.ts, apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts, apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts, apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/assistant-feedback-persistence.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-event-merge.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-file-change-summaries.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/create-session-command-fact.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/highspeed-metrics-persistence.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-facts.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/queue-auto-drain.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/stable-fork-target.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts, apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts).
- Modules NONE FOUND or PARTLY that they wait on: 4 (node:crypto, node:fs/promises, node:path, node:readline).

## Queue order (PORT-QUEUE-REST.tsv: ledger layer, importers, path)

1. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts (layer 0, READY)
2. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts (layer 4, READY)
3. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts (layer 4, waits)
4. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts (layer 5, waits)
5. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsContract.ts (layer 5, waits)
6. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts (layer 14, READY)
7. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts (layer 20, waits)
8. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts (layer 20, READY)
9. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/ai-sdk-warning-logger.ts (layer 20, READY)
10. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/computer-use-operation-event.ts (layer 20, READY)
11. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/fork-model-selection.ts (layer 20, READY)
12. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/message-mapper.ts (layer 20, waits)
13. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/startup-resource.ts (layer 20, READY)
14. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/transport.ts (layer 20, READY)
15. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/usage-stats-builder.ts (layer 20, READY)
16. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workflow-settings-answer.ts (layer 20, waits)
17. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/storage-startup.ts (layer 27, waits)
18. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/process-child-processes.ts (layer 33, READY)
19. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appTools.ts (layer 50, waits)
20. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-hook-trust.ts (layer 50, waits)
21. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts (layer 51, READY)
22. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/slash-commands.ts (layer 53, READY)
23. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mapper.ts (layer 55, waits)
24. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-execution.ts (layer 57, waits)
25. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts (layer 58, waits)
26. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts (layer 59, waits)
27. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/browser-control-broker.ts (layer 59, waits)
28. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/dynamic-workflow-policy.ts (layer 59, waits)
29. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/notifications.ts (layer 59, waits)
30. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-debug.ts (layer 59, waits)
31. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/account-provider-config.ts (layer 59, waits)
32. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/automation-port.ts (layer 59, waits)
33. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/background-work-owner.ts (layer 59, waits)
34. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-preferences.ts (layer 59, waits)
35. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-response-race.ts (layer 59, waits)
36. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingCalls.ts (layer 59, waits)
37. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp.ts (layer 59, waits)
38. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-io-preferences.ts (layer 59, waits)
39. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/off-peak-tool-policy.ts (layer 59, waits)
40. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/official-mcp-auth-port.ts (layer 59, waits)
41. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/offpeak-port.ts (layer 59, waits)
42. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-reference-catalog.ts (layer 59, waits)
43. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-ui-surfaces.ts (layer 59, waits)
44. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugins.ts (layer 59, waits)
45. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/provider-runtime-headers.ts (layer 59, waits)
46. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-resources.ts (layer 59, waits)
47. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows-run.ts (layer 59, waits)
48. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts (layer 59, waits)
49. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-residency.ts (layer 59, waits)
50. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/skill-reference-catalog.ts (layer 59, waits)
51. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/topic-resource-port.ts (layer 59, waits)
52. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-workspace-config.ts (layer 59, waits)
53. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts (layer 60, waits)
54. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts (layer 60, waits)
55. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-broker.ts (layer 60, waits)
56. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts (layer 60, waits)
57. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts (layer 61, waits)
58. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/index.ts (layer 62, waits)
59. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-operations.ts (layer 63, waits)
60. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-bridge.ts (layer 64, waits)
61. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server.ts (layer 65, waits)
62. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/resource-sampler.ts (layer 66, waits)
63. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-cleanup.ts (layer 66, waits)

## The files, each after the files of this directory that it imports

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts

(a) 323 lines; ledger id 1407; Rust file crates/zc-bootstrap/src/zcode_protocol/session_resident_pool.rs (skeleton)

(b) exports (kind name line):
- constant DEFAULT_SESSION_RESIDENT_TARGET_COUNT 7
- constant DEFAULT_SESSION_RESIDENT_HIGH_WATER_COUNT 8
- constant DEFAULT_SESSION_RESIDENT_IDLE_TIMEOUT_MS 9
- type SessionDeactivationReason 11
- interface SessionDeactivationDecision 13
- interface SessionResidencyFacts 22
- interface SessionResidentPoolHost 32
- interface SessionResidentPoolOptions 44
- class SessionResidentPool 57; public methods: acquireOperation, constructor, rebalance, touch, waitForDeactivation

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/session-resident-pool.test.ts, 999, 24

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts

(a) 119 lines; ledger id 1726; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs (skeleton)

(b) exports (kind name line):
- interface McpUiPluginScope 6
- interface McpUiListResourcesParams 15
- interface McpUiResourceDescriptor 18
- interface McpUiListResourcesResult 27
- interface McpUiListResourceTemplatesResult 31
- interface McpUiResourceSubscriptionParams 35
- function buildMcpUiSubscriberKey 41
- function parseMcpUiSubscriberKey 48
- class McpUiNotSupportedError 60; public methods: constructor
- interface McpUiResourceSessionAccess 73
- interface McpUiResourceHandlers 98

(c) leans on:
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts

(a) 151 lines; ledger id 1728; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs (skeleton)

(b) exports (kind name line):
- interface McpUiInstanceBinding 4
- class McpUiInstances 25; public methods: close, closeSession, find, isBusy, open, retain, validate
- constant mcpUiInstances 151

(c) leans on:
- packages/shared/src/mcp-apps/instance.ts -> crates/zc-shared/src/mcp_apps/instance.rs [ported]: type McpAppInstance
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.test.ts, 131, 7
- apps/zcode-cli/packages/bootstrap/tests/mcp-ui-connection-ready.test.ts, 54, 1

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts

(a) 158 lines; ledger id 1605; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs (skeleton)

(b) exports (kind name line):
- interface McpUiReadResourceParams 14
- interface McpUiResourceContent 18
- interface McpUiReadResourceResult 26
- interface McpUiReadResourceForUiResult 31
- interface McpUiCallToolParams 35
- interface McpUiCancelCallParams 42
- interface McpUiCancelCallResult 45
- interface McpUiCallToolResult 50
- interface McpUiSessionAccess 61
- class McpUiServerScopeError 92; public methods: constructor
- class McpUiToolAccessError 104; public methods: constructor
- class McpUiResourceRejectedError 121; public methods: constructor
- interface McpUiHandlers 137
- re-export * of './resourceContract.js' 12

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: (re-exports all), type McpUiPluginScope, type McpUiResourceHandlers, type McpUiResourceSessionAccess

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.test.ts, 17, 2
- apps/zcode-cli/packages/bootstrap/tests/mcp-ui-resource-mime.test.ts, 80, 4

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsContract.ts

(a) 31 lines; ledger id 1603; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_contract.rs (skeleton)

(b) exports (kind name line):
- interface McpUiAppToolInstance 8
- interface McpUiRegisterAppToolsParams 12
- interface McpUiRegisterAppToolsResult 15
- interface McpUiUnregisterAppToolsParams 18
- interface McpUiUnregisterAppToolsResult 19
- interface McpUiAppToolCallParams 22
- interface McpUiResolveAppToolCallParams 25
- interface McpUiAppToolAcceptedResult 29

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: type McpUiPluginScope
- packages/shared/src/mcp-apps/appTools.ts -> crates/zc-shared/src/mcp_apps/app_tools.rs [ported]: type McpAppsAppToolCallResult, type McpAppsAppToolDescriptor

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts

(a) 35 lines; ledger id 1725; Rust file crates/zc-bootstrap/src/zcode_protocol/workspace.rs (skeleton)

(b) exports (kind name line):
- function buildWorkspaceRef 3
- function resolveWorkspaceRefFromId 18

(c) leans on:
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: parseRemoteWorkspaceIdentity
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workspace.test.ts, 28, 3

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts

(a) 331 lines; ledger id 1606; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/handlers.rs (skeleton)

(b) exports (kind name line):
- function abortMcpUiToolCallsForSession 41
- interface CreateMcpUiHandlersOptions 54
- function assertMcpUiServerScope 59
- function createMcpUiHandlers 68
- function clearMcpUiInstanceCalls 322

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs [skeleton]: McpUiResourceRejectedError, McpUiServerScopeError, McpUiToolAccessError, type McpUiCallToolParams, type McpUiCallToolResult, type McpUiCancelCallParams, type McpUiCancelCallResult, type McpUiHandlers, type McpUiReadResourceForUiResult, type McpUiReadResourceParams, type McpUiReadResourceResult, type McpUiResourceContent, type McpUiSessionAccess
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: McpUiNotSupportedError, buildMcpUiSubscriberKey, type McpUiListResourceTemplatesResult, type McpUiListResourcesParams, type McpUiListResourcesResult, type McpUiPluginScope, type McpUiResourceSubscriptionParams
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: McpResourceSubscribeUnsupportedError
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- packages/shared/src/mcp-apps/resourceMime.ts -> crates/zc-shared/src/mcp_apps/resource_mime.rs [ported]: MCP_APPS_UI_READ_RESOURCE_MAX_BYTES, isMcpAppsUiReadResourceMimeAllowed

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/callRaces.test.ts, 113, 4
- apps/zcode-cli/packages/bootstrap/tests/mcp-ui-resource-mime.test.ts, 80, 4

(e) what it does to the world (calls):
- clock 5: Date.now 5

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts

(a) 44 lines; ledger id 1600; Rust file crates/zc-bootstrap/src/zcode_protocol/protocol_mcp_config.rs (skeleton)

(b) exports (kind name line):
- function protocolMcpServersToRuntimeMcpConfig 4

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpServerConfig
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolMcpServer

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/ai-sdk-warning-logger.ts

(a) 53 lines; ledger id 1044; Rust file crates/zc-bootstrap/src/zcode_protocol/ai_sdk_warning_logger.rs (skeleton)

(b) exports (kind name line):
- function installZCodeProtocolAiSdkWarningLogger 15

(c) leans on:
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type LogContext, type Logger

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/computer-use-operation-event.ts

(a) 88 lines; ledger id 1599; Rust file crates/zc-bootstrap/src/zcode_protocol/computer_use_operation_event.rs (skeleton)

(b) exports (kind name line):
- function mapComputerUseOperationEvent 43

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeComputerUseOperationEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/fork-model-selection.ts

(a) 50 lines; ledger id 1628; Rust file crates/zc-bootstrap/src/zcode_protocol/fork_model_selection.rs (skeleton)

(b) exports (kind name line):
- function cloneModelSelection 6
- function modelSelectionWithOptionFallback 17
- function derivedSessionModelSelection 41

(c) leans on:
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/fork-model-selection.test.ts, 84, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/message-mapper.ts

(a) 299 lines; ledger id 1052; Rust file crates/zc-bootstrap/src/zcode_protocol/message_mapper.rs (skeleton)

(b) exports (kind name line):
- function mapMessageWithParts 5

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts -> crates/zc-bootstrap/src/tool_call_product_visibility.rs [skeleton]: shouldHideInvalidToolCallFromProduct
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessagePart, type MessageWithParts, type ToolState
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: type ZCodeMessagePart, type ZCodeMessageWithParts
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeToolState

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/database-rollback-readability.test.ts, 242, 3
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol-message-mapper.test.ts, 253, 2
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/startup-resource.ts

(a) 40 lines; ledger id 1050; Rust file crates/zc-bootstrap/src/zcode_protocol/startup_resource.rs (skeleton)

(b) exports (kind name line):
- function acquireProtocolStartupResource 4

(c) leans on:
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/protocol-runtime-shutdown.test.ts, 188, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/transport.ts

(a) 343 lines; ledger id 1047; Rust file crates/zc-bootstrap/src/zcode_protocol/transport.rs (skeleton)

(b) exports (kind name line):
- class ZCodeProtocolNdjsonConnection 75; public methods: constructor, send, start, waitForClose

(c) leans on:
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- packages/shared/src/networkCapture.ts -> crates/zc-shared/src/network_capture.rs [ported]: networkCaptureControlSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolError, type ZCodeProtocolMessage, type ZCodeProtocolNotification, type ZCodeProtocolRequest, type ZCodeProtocolRequestId, type ZCodeProtocolResponse, zcodeProtocolMessageSchema, zcodeProtocolMethods, zcodeProtocolNotifications

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/transport.test.ts, 84, 2
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol-transport.test.ts, 749, 16
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/usage-stats-builder.ts

(a) 241 lines; ledger id 1595; Rust file crates/zc-bootstrap/src/zcode_protocol/usage_stats_builder.rs (skeleton)

(b) exports (kind name line):
- interface BuildAppUsageOptions 12
- function resolveTzOffsetMs 22
- function buildAppUsageSnapshot 83

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type AppUsageQueryResult
- packages/shared/src/usage-stats.ts -> crates/zc-shared/src/usage_stats.rs [ported]: type AppUsageHeatmap, type AppUsageHeatmapCell, type AppUsageHeatmapWeek, type AppUsageRange, type AppUsageSnapshot

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/usage-stats-builder.test.ts, 153, 3

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workflow-settings-answer.ts

(a) 32 lines; ledger id 1590; Rust file crates/zc-bootstrap/src/zcode_protocol/workflow_settings_answer.rs (skeleton)

(b) exports (kind name line):
- function withWorkflowSettingsAdjustment 21

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: type V4InteractionAnswer
- apps/zcode-cli/packages/contracts/src/tools/amend-workflow.ts -> crates/zc-contracts/src/tools/amend_workflow.rs [ported]: AMEND_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/create-workflow.ts -> crates/zc-contracts/src/tools/create_workflow.rs [ported]: CREATE_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/workflow-settings.ts -> crates/zc-contracts/src/tools/workflow_settings.rs [ported]: parseWorkflowSettingsAdjustment

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/storage-startup.ts

(a) 147 lines; ledger id 1043; Rust file crates/zc-bootstrap/src/zcode_protocol/storage_startup.rs (skeleton)

(b) exports (kind name line):
- function openProtocolStartupStorage 11
- function prepareProtocolStartupStorage 60

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/migration-runner.ts -> crates/zc-adapters/src/storage/session_store/migration_runner.rs [ported]: type SqliteMigrationProgress
- apps/zcode-cli/packages/adapters/src/storage/session-store/sqlite-session-store.ts -> crates/zc-adapters/src/storage/session_store/sqlite_session_store.rs [ported]: SqliteSessionStore
- packages/shared/src/database-startup.ts -> crates/zc-shared/src/database_startup.rs [ported]: classifyDatabaseStartupError, databaseStartupErrorDetails
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeStorageStartupState, zcodeProtocolNotifications, zcodeStorageStartupStateSchema
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash, randomUUID
- outside node:readline [NONE FOUND]: (whole module)

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/storage-startup.test.ts, 72, 1
- packages/desktop/test/storagePreparationProtocol.test.ts, 59, 2

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/process-child-processes.ts

(a) 27 lines; ledger id 1387; Rust file crates/zc-bootstrap/src/zcode_protocol/process_child_processes.rs (skeleton)

(b) exports (kind name line):
- function listChildProcesses 9

(c) leans on:
- apps/zcode-cli/packages/adapters/src/mcp/telemetry.ts -> crates/zc-adapters/src/mcp/telemetry.rs [ported]: type McpTrackedProcess
- apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts -> crates/zc-bootstrap/src/app/official_plugin_definitions.rs [ported]: resolveOfficialPluginNameByHostMcpServerName
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProcessChildProcessesResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/process-child-processes.test.ts, 32, 1

(e) what it does to the world (calls):
- environment 1: process.pid 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appTools.ts

(a) 339 lines; ledger id 1727; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools.rs (skeleton)

(b) exports (kind name line):
- interface McpUiAppToolsHost 26
- constant buildMcpUiAppToolInstanceKey 75
- class McpUiAppToolRegistry 79; public methods: claim, clearSession, constructor, register, resolve, unregister

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_contract.rs [skeleton]: type McpUiAppToolCallParams, type McpUiAppToolInstance, type McpUiRegisterAppToolsParams, type McpUiRegisterAppToolsResult, type McpUiResolveAppToolCallParams
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpToolCallResult
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/core/src/mcp/app-tools.ts -> crates/zc-core/src/mcp/app_tools.rs [ported]: type McpAppProvidedToolDefinition, type McpAppProvidedToolExecutor
- packages/shared/src/mcp-apps/appTools.ts -> crates/zc-shared/src/mcp_apps/app_tools.rs [ported]: MCP_APPS_APP_TOOL_ARGUMENTS_MAX_BYTES, MCP_APPS_APP_TOOL_CALL_TIMEOUT_MS, MCP_APPS_APP_TOOL_CLAIM_TIMEOUT_MS, MCP_APPS_APP_TOOL_RESULT_MAX_BYTES, buildMcpAppsAppToolModelName, type McpAppsAppToolCallRequest, type McpAppsAppToolDescriptor
- packages/shared/src/mcp-apps/index.ts -> crates/zc-shared/src/mcp_apps/index.rs [ported]: (whole module)
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/callRaces.test.ts, 113, 4

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-hook-trust.ts

(a) 107 lines; ledger id 1403; Rust file crates/zc-bootstrap/src/zcode_protocol/workspace_hook_trust.rs (skeleton)

(b) exports (kind name line):
- function grantWorkspaceHookTrustForProtocol 24

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/workspace-hook-trust-cli.ts -> crates/zc-bootstrap/src/workspace_hook_trust_cli.rs [ported]: grantWorkspaceHookTrust, type WorkspaceHookTrustCliStatus
- apps/zcode-cli/packages/contracts/src/hooks/workspace-hook-trust-store.ts -> crates/zc-contracts/src/hooks/workspace_hook_trust_store.rs [ported]: workspaceHookPolicySchema
- apps/zcode-cli/packages/core/src/hooks/workspace-hook-policy.ts -> crates/zc-core/src/hooks/workspace_hook_policy.rs [ported]: type WorkspaceHookPolicyProvider
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceHookTrustGrantReasonCode, type ZCodeWorkspaceHookTrustGrantResult, zcodeWorkspaceHookTrustGrantParamsSchema, zcodeWorkspaceHookTrustGrantReasonCodeSchema, zcodeWorkspaceHookTrustGrantResultSchema
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: resolve

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workspace-hook-trust-protocol.test.ts, 246, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts

(a) 17 lines; ledger id 1053; Rust file crates/zc-bootstrap/src/zcode_protocol/model_mapper.rs (skeleton)

(b) exports (kind name line):
- function formatProtocolModelSelection 4
- function modelSelectionFromString 8
- function optionalModelSelectionFromString 15

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/provider-registry-selection.ts -> crates/zc-bootstrap/src/app/provider_registry_selection.rs [ported]: parseProviderQualifiedModelSelection
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/slash-commands.ts

(a) 69 lines; ledger id 1055; Rust file crates/zc-bootstrap/src/zcode_protocol/slash_commands.rs (skeleton)

(b) exports (kind name line):
- interface ListProtocolSlashCommandsOptions 12
- function listProtocolSlashCommands 21

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/builtin-workflow-command.ts -> crates/zc-bootstrap/src/builtin_workflow_command.rs [ported]: BUILTIN_WORKFLOW_COMMAND_NAME
- apps/zcode-cli/packages/bootstrap/src/custom-commands.ts -> crates/zc-bootstrap/src/custom_commands.rs [ported]: listZCodeCustomCommands, type ListZCodeCustomCommandsOptions
- apps/zcode-cli/packages/bootstrap/src/slash-command-surface.ts -> crates/zc-bootstrap/src/slash_command_surface.rs [ported]: APP_PROTOCOL_VISIBLE_BUILTIN_SLASH_COMMAND_NAMES, isReservedZCodeSlashCommandName
- packages/shared/src/zcode-slash-command-help.ts -> crates/zc-shared/src/zcode_slash_command_help.rs [ported]: BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeSlashCommand

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-policy.test.ts, 181, 7
- apps/zcode-cli/packages/bootstrap/tests/protocol-slash-commands.test.ts, 331, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mapper.ts

(a) 13 lines; ledger id 1594; Rust file crates/zc-bootstrap/src/zcode_protocol/mapper.rs (skeleton)

(b) exports (kind name line):
- function mapMessageWithParts 1; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/message-mapper.ts
- function formatProtocolModelSelection 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts
- function buildSessionSnapshot 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function mapSessionEvent 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function mapSessionEventForProtocol 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function mapSessionEvents 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function mapSessionInfo 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function mapSessionSettings 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function resolveSessionContextUsage 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function shouldExposeSessionEventToProtocol 3; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts
- function buildWorkspaceRef 13; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts
- function resolveWorkspaceRefFromId 13; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/message-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/message_mapper.rs [skeleton]: mapMessageWithParts
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/model_mapper.rs [skeleton]: formatProtocolModelSelection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs [ported]: buildSessionSnapshot, mapSessionEvent, mapSessionEventForProtocol, mapSessionEvents, mapSessionInfo, mapSessionSettings, resolveSessionContextUsage, shouldExposeSessionEventToProtocol
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace.rs [skeleton]: buildWorkspaceRef, resolveWorkspaceRefFromId

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-execution.ts

(a) 1 lines; ledger id 1593; Rust file crates/zc-bootstrap/src/zcode_protocol/model_execution.rs (skeleton)

(b) exports (kind name line):
- function createModelExecutionContext 1; passed on from apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts -> crates/zc-bootstrap/src/session_execution/model_context.rs [skeleton]: createModelExecutionContext

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/provider-runtime-headers-cancel.test.ts, 240, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts

(a) 357 lines; ledger id 1383; Rust file crates/zc-bootstrap/src/zcode_protocol/server_types.rs (skeleton)

(b) exports (kind name line):
- interface ParamsSchema 39
- interface ZCodeProtocolAgentDependencies 43
- type ZCodeProtocolAgentResolvedDependencies 71
- interface ZCodeProtocolEventSequenceState 76
- interface ZCodeProtocolToolInputTransmissionState 81
- interface ZCodeProtocolSessionRecord 85
- interface ZCodeProtocolClientRequestOptions 125
- interface ZCodeProtocolAgentServerContext 132
- constant PROTOCOL_CLIENT_REQUEST_ERROR_CODES 176
- class ProtocolRequestError 185; public methods: constructor
- function isRequest 196
- function isNotification 200
- function isResponse 206
- function isErrorResponse 212
- function parseParams 239
- function assertExpectedRevision 252
- function toProtocolError 264
- function createProtocolTraceId 293
- function createProtocolRootTraceContext 299
- function protocolTraceFromTraceContext 317
- function requireSession 327
- function createProtocolLogger 353

(c) leans on:
- apps/zcode-cli/packages/adapters/src/mcp/telemetry.ts -> crates/zc-adapters/src/mcp/telemetry.rs [ported]: type McpTelemetryTracker
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp, type ZCodeAppOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: type V4InteractionRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs [skeleton]: type ConversationV4Gateway
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts -> crates/zc-bootstrap/src/zcode_protocol/session_resident_pool.rs [skeleton]: type SessionResidentPool, type SessionResidentPoolOptions
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpPort
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort, type SessionTaskType
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type SessionEventStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createTraceId, type SessionId
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger, type LoggerFactory
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: createRootTraceContext, type TraceContext
- apps/zcode-cli/packages/core/src/hooks/workspace-hook-policy.ts -> crates/zc-core/src/hooks/workspace_hook_policy.rs [ported]: type WorkspaceHookPolicyProvider
- packages/provider/src/sources.ts -> crates/zc-provider/src/sources.rs [ported]: type AccountProviderConfigSnapshot
- packages/shared/src/app-runtime-preferences.ts -> crates/zc-shared/src/app_runtime_preferences.rs [ported]: type AppToolSearchMode
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/dynamic-workflow-feature.ts -> crates/zc-shared/src/dynamic_workflow_feature.rs [ported]: type DynamicWorkflowMode
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeDeliveryKind, type ZCodeModelContextBudgetStrategy, type ZCodeProtocolMessage, type ZCodeProtocolMethod, type ZCodeProtocolNotification, type ZCodeProtocolRequest, type ZCodeProtocolRequestId, type ZCodeSessionMode, type ZCodeSessionPersistence, type ZCodeWorkspaceRef, zcodeProtocolErrorCodes
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/automation-port.test.ts, 891, 16
- apps/zcode-cli/packages/bootstrap/tests/background-work-owner.test.ts, 80, 6
- apps/zcode-cli/packages/bootstrap/tests/browser-control-broker.test.ts, 441, 15
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-actor-browser.integration.test.ts, 165, 1
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-policy.test.ts, 181, 7
- apps/zcode-cli/packages/bootstrap/tests/guarded-interaction-lifecycle.test.ts, 287, 7
- apps/zcode-cli/packages/bootstrap/tests/mcp-protocol.test.ts, 179, 7
- apps/zcode-cli/packages/bootstrap/tests/model-io-preferences.test.ts, 46, 1
- apps/zcode-cli/packages/bootstrap/tests/off-peak-tool-policy.test.ts, 36, 2
- apps/zcode-cli/packages/bootstrap/tests/offpeak-port.test.ts, 244, 9
- apps/zcode-cli/packages/bootstrap/tests/permission-full-access-broker.test.ts, 191, 7
- apps/zcode-cli/packages/bootstrap/tests/plugin-reference-protocol.test.ts, 192, 4
- apps/zcode-cli/packages/bootstrap/tests/plugins-protocol-logger.test.ts, 54, 1
- apps/zcode-cli/packages/bootstrap/tests/plugins-protocol.test.ts, 734, 19
- apps/zcode-cli/packages/bootstrap/tests/provider-runtime-headers-cancel.test.ts, 240, 5
- apps/zcode-cli/packages/bootstrap/tests/saved-workflows-protocol.test.ts, 737, 16
- apps/zcode-cli/packages/bootstrap/tests/saved-workflows-run-protocol.test.ts, 278, 8
- apps/zcode-cli/packages/bootstrap/tests/script-workflow-child-runtime.test.ts, 1211, 25
- apps/zcode-cli/packages/bootstrap/tests/session-context-window.test.ts, 41, 2
- apps/zcode-cli/packages/bootstrap/tests/session-lifecycle-logging.test.ts, 219, 6
- apps/zcode-cli/packages/bootstrap/tests/session-resident-pool.test.ts, 999, 24
- apps/zcode-cli/packages/bootstrap/tests/shared-context-selection-import.test.ts, 69, 1
- apps/zcode-cli/packages/bootstrap/tests/skill-reference-catalog.test.ts, 113, 3
- apps/zcode-cli/packages/bootstrap/tests/suggested-plugin-reference-protocol.test.ts, 405, 10
- apps/zcode-cli/packages/bootstrap/tests/topic-resource-port.test.ts, 158, 5
- apps/zcode-cli/packages/bootstrap/tests/v4-detached-child-hydration.test.ts, 358, 3
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117
- apps/zcode-cli/packages/bootstrap/tests/v4-workflow-cold-replay.test.ts, 293, 3
- apps/zcode-cli/packages/bootstrap/tests/visualize-skill-gate.test.ts, 143, 5
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts

(a) 77 lines; ledger id 1609; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/session_access.rs (skeleton)

(b) exports (kind name line):
- function createMcpUiSessionAccess 9

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs [skeleton]: type McpUiSessionAccess
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs [skeleton]: mcpUiInstances
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: type McpUiPluginScope
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolSessionRecord

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.test.ts, 131, 7

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/browser-control-broker.ts

(a) 257 lines; ledger id 1408; Rust file crates/zc-bootstrap/src/zcode_protocol/browser_control_broker.rs (skeleton)

(b) exports (kind name line):
- function createProtocolBrowserControlBroker 58

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: protocolTraceFromTraceContext, requireSession, type ZCodeProtocolAgentServerContext, type ZCodeProtocolClientRequestOptions
- apps/zcode-cli/packages/contracts/src/interfaces/browser-control.port.ts -> crates/zc-contracts/src/interfaces/browser_control_port.rs [ported]: type BrowserControlPort
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeBrowserExecuteResultSchema, zcodeBrowserListResultSchema, zcodeProtocolMethods
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/browser-control-broker.test.ts, 441, 15
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-actor-browser.integration.test.ts, 165, 1
- apps/zcode-cli/packages/bootstrap/tests/script-workflow-child-runtime.test.ts, 1211, 25

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/dynamic-workflow-policy.ts

(a) 46 lines; ledger id 1402; Rust file crates/zc-bootstrap/src/zcode_protocol/dynamic_workflow_policy.rs (skeleton)

(b) exports (kind name line):
- function updateDynamicWorkflowPolicy 15
- interface DynamicWorkflowRuntimeGate 27
- function resolveDynamicWorkflowRuntimeGate 38

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- packages/shared/src/dynamic-workflow-feature.ts -> crates/zc-shared/src/dynamic_workflow_feature.rs [ported]: type DynamicWorkflowMode
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeWorkspaceUpdateDynamicWorkflowPolicyParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-policy.test.ts, 181, 7

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/notifications.ts

(a) 110 lines; ledger id 1607; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/notifications.rs (skeleton)

(b) exports (kind name line):
- function routeMcpServerNotification 19

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs [skeleton]: mcpUiInstances
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: parseMcpUiSubscriberKey
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type PluginUiResourceSubscriberRef, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpServerNotification
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: new Date() 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-debug.ts

(a) 172 lines; ledger id 1384; Rust file crates/zc-bootstrap/src/zcode_protocol/session_debug.rs (skeleton)

(b) exports (kind name line):
- function observeSessionDebug 52
- function readSessionDebug 162
- function querySessionDebug 166

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: requireSession, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type ModelNetworkStatusPayload, type SessionEvent
- packages/shared/src/session-debug.ts -> crates/zc-shared/src/session_debug.rs [ported]: SESSION_DEBUG_LIMITS, calculateOutputTps, sessionDebugParamsSchema, type SessionDebugSnapshot
- packages/shared/src/zcode-network-debug-status.ts -> crates/zc-shared/src/zcode_network_debug_status.rs [ported]: zcodeTaskNetworkDebugStatusFromPayload

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/session-debug.test.ts, 120, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/account-provider-config.ts

(a) 53 lines; ledger id 1399; Rust file crates/zc-bootstrap/src/zcode_protocol/account_provider_config.rs (skeleton)

(b) exports (kind name line):
- function updateAccountProviderConfig 19
- function refreshProviderRegistry 43

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/process-provider-registry-runtime.ts -> crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs [ported]: parseProcessAccountProviderConfigSnapshot
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, parseParams, type ZCodeProtocolAgentServerContext
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProviderRefreshRegistryResult, type ZCodeProviderUpdateAccountConfigResult, zcodeProviderRefreshRegistryParamsSchema, zcodeProviderUpdateAccountConfigParamsSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/automation-port.ts

(a) 275 lines; ledger id 1596; Rust file crates/zc-bootstrap/src/zcode_protocol/automation_port.rs (skeleton)

(b) exports (kind name line):
- constant AUTOMATION_CREATE_FROM_AUTOMATION_RUN_ERROR 24
- constant AUTOMATION_CREATE_IN_BOUND_SESSION_ERROR 27
- constant AUTOMATION_CREATE_BOUND_SESSION_CHECK_ERROR 31
- function createProtocolAutomationPort 34

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, type ZCodeProtocolAgentServerContext, type ZCodeProtocolSessionRecord
- apps/zcode-cli/packages/contracts/src/interfaces/automation.port.ts -> crates/zc-contracts/src/interfaces/automation_port.rs [ported]: AutomationCreateLimitError, isAutomationCreateLimitError, type AutomationPort
- apps/zcode-cli/packages/contracts/src/tools/automation.ts -> crates/zc-contracts/src/tools/automation.rs [ported]: hasRelativeDelayMinutes, type CronAutomation
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: parseModelPickerValue
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAutomationProtocol, zcodeAutomationCheckTaskBindingResultSchema, zcodeAutomationCreateResultSchema, zcodeAutomationDeleteResultSchema, zcodeAutomationListResultSchema, zcodeAutomationUpdateResultSchema, zcodeProtocolMethods

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/automation-port.test.ts, 891, 16

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/background-work-owner.ts

(a) 28 lines; ledger id 1611; Rust file crates/zc-bootstrap/src/zcode_protocol/background_work_owner.rs (skeleton)

(b) exports (kind name line):
- function readBackgroundBashOutputFromOwner 6

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionInfo
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- packages/shared/src/background-bash-output.ts -> crates/zc-shared/src/background_bash_output.rs [ported]: type BackgroundBashOutputResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/background-work-owner.test.ts, 80, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-preferences.ts

(a) 23 lines; ledger id 1398; Rust file crates/zc-bootstrap/src/zcode_protocol/interaction_preferences.rs (skeleton)

(b) exports (kind name line):
- function updateInteractionPreferences 8

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeWorkspaceUpdateInteractionPreferencesParamsSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-response-race.ts

(a) 102 lines; ledger id 1588; Rust file crates/zc-bootstrap/src/zcode_protocol/interaction_response_race.rs (skeleton)

(b) exports (kind name line):
- function raceClientRequestWithV4Interaction 20

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: type V4InteractionAnswer, type V4InteractionRegistrationOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingCalls.ts

(a) 99 lines; ledger id 1729; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/sampling_calls.rs (skeleton)

(b) exports (kind name line):
- class McpUiSamplingCalls 14; public methods: cancel, execute

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError
- packages/shared/src/mcp-apps/sampling.ts -> crates/zc-shared/src/mcp_apps/sampling.rs [ported]: MCP_APPS_SAMPLING_MAX_OPERATIONS, MCP_APPS_SAMPLING_MAX_PER_AGENT, MCP_APPS_SAMPLING_MAX_PER_SESSION, MCP_APPS_SAMPLING_TIMEOUT_MS

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingCalls.test.ts, 90, 6

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp.ts

(a) 172 lines; ledger id 1395; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp.rs (skeleton)

(b) exports (kind name line):
- function listMcpServers 30

(c) leans on:
- apps/zcode-cli/packages/adapters/src/config/config-factory.ts -> crates/zc-adapters/src/config/config_factory.rs [ported]: createConfig
- apps/zcode-cli/packages/adapters/src/config/file-config.adapter.ts -> crates/zc-adapters/src/config/file_config_adapter.rs [ported]: resolvePath
- apps/zcode-cli/packages/bootstrap/src/app/paths.ts -> crates/zc-bootstrap/src/app/paths.rs [ported]: getCliStorageRoot
- apps/zcode-cli/packages/bootstrap/src/app/startup-marks.ts -> crates/zc-bootstrap/src/app/startup_marks.rs [ported]: resolveStartupPlugins
- apps/zcode-cli/packages/bootstrap/src/mcp-config.ts -> crates/zc-bootstrap/src/mcp_config.rs [ported]: listMcpServerStatuses, omitMcpServers, resolveTrustedOfficialCuaServerNames
- apps/zcode-cli/packages/bootstrap/src/startup-logging.ts -> crates/zc-bootstrap/src/startup_logging.rs [ported]: StartupTimer, startupNow
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts -> crates/zc-bootstrap/src/zcode_protocol/protocol_mcp_config.rs [skeleton]: protocolMcpServersToRuntimeMcpConfig
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpConnectionSnapshot, type McpPort, type McpServerStatus
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpListResult, zcodeMcpListParamsSchema, zcodeMcpListResultSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/mcp-protocol.test.ts, 179, 7

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-io-preferences.ts

(a) 28 lines; ledger id 1400; Rust file crates/zc-bootstrap/src/zcode_protocol/model_io_preferences.rs (skeleton)

(b) exports (kind name line):
- function updateModelIoPreferences 8

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeWorkspaceUpdateModelIoPreferencesParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/model-io-preferences.test.ts, 46, 1

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/off-peak-tool-policy.ts

(a) 17 lines; ledger id 1401; Rust file crates/zc-bootstrap/src/zcode_protocol/off_peak_tool_policy.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- function updateOffPeakToolPolicy 10

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeWorkspaceUpdateOffPeakToolPolicyParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/off-peak-tool-policy.test.ts, 36, 2

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/official-mcp-auth-port.ts

(a) 78 lines; ledger id 1045; Rust file crates/zc-bootstrap/src/zcode_protocol/official_mcp_auth_port.rs (skeleton)

(b) exports (kind name line):
- type OfficialMcpAuthRequestContext 16
- function createOfficialMcpAuthHeadersPort 40

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type OfficialMcpAuthHeadersPort
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef, zcodeOfficialMcpAuthHeadersResponseSchema, zcodeProtocolMethods

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/official-mcp-auth-port.test.ts, 141, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/offpeak-port.ts

(a) 115 lines; ledger id 1597; Rust file crates/zc-bootstrap/src/zcode_protocol/offpeak_port.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant OFF_PEAK_CREATE_FROM_OFF_PEAK_RUN_ERROR 13
- constant OFF_PEAK_CREATE_IN_BOUND_SESSION_ERROR 15
- constant OFF_PEAK_CREATE_BOUND_SESSION_CHECK_ERROR 17
- function createProtocolOffPeakPort 34

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext, type ZCodeProtocolSessionRecord
- apps/zcode-cli/packages/contracts/src/interfaces/off-peak.port.ts -> crates/zc-contracts/src/interfaces/off_peak_port.rs [ported]: type OffPeakPort
- apps/zcode-cli/packages/contracts/src/tools/off-peak.ts -> crates/zc-contracts/src/tools/off_peak.rs [ported]: type OffPeakTaskSummary
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeOffPeakTaskProtocolSnapshot, zcodeOffPeakCreateResultSchema, zcodeOffPeakListResultSchema, zcodeProtocolMethods

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/offpeak-port.test.ts, 244, 9

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-reference-catalog.ts

(a) 294 lines; ledger id 1391; Rust file crates/zc-bootstrap/src/zcode_protocol/plugin_reference_catalog.rs (skeleton)

(b) exports (kind name line):
- function getPluginReferenceCatalog 31
- function resolveSuggestedPluginReference 67

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/plugins.ts -> crates/zc-bootstrap/src/plugins.rs [ported]: enrichCachedClaudeMarketplaceIconsForOverview, getZCodePluginsOverview, resolveZCodePlugins, updateZCodePluginMarketplace
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, requireSession, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/plugins/index.ts -> crates/zc-contracts/src/plugins/index.rs [ported]: type PluginReferenceCatalogEntry
- apps/zcode-cli/packages/core/src/plugin-reference/catalog.ts -> crates/zc-core/src/plugin_reference/catalog.rs [ported]: buildPluginReferenceCatalog
- packages/shared/src/plugin-marketplaces.ts -> crates/zc-shared/src/plugin_marketplaces.rs [ported]: ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginDiagnostic, type ZCodePluginReferenceCatalogEntry, type ZCodePluginsReferenceCatalogResult, type ZCodePluginsResolveSuggestedReferenceResult, zcodePluginsReferenceCatalogParamsSchema, zcodePluginsResolveSuggestedReferenceParamsSchema, zcodeProtocolNotifications

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/plugin-reference-protocol.test.ts, 192, 4
- apps/zcode-cli/packages/bootstrap/tests/suggested-plugin-reference-protocol.test.ts, 405, 10

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-ui-surfaces.ts

(a) 45 lines; ledger id 1397; Rust file crates/zc-bootstrap/src/zcode_protocol/plugin_ui_surfaces.rs (skeleton)

(b) exports (kind name line):
- function listPluginUiSurfacesFromPlugins 12
- function listPluginUiSurfaces 35

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/plugins.ts -> crates/zc-bootstrap/src/plugins.rs [ported]: resolveZCodePlugins
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/plugins/index.ts -> crates/zc-contracts/src/plugins/index.rs [ported]: type PluginMetadata
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodePluginUiSurface, type ZCodePluginsListUiSurfacesResult, zcodePluginsListUiSurfacesParamsSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugins.ts

(a) 616 lines; ledger id 1390; Rust file crates/zc-bootstrap/src/zcode_protocol/plugins.rs (skeleton)

(b) exports (kind name line):
- function normalizePluginRootForComparison 190
- function listPlugins 211
- function setPluginEnabled 241
- function getPluginsOverview 266
- function addPluginMarketplace 294
- function removePluginMarketplace 313
- function updatePluginMarketplace 329
- function installPlugin 350
- function uninstallPlugin 375
- function updatePlugin 394
- function restoreBuiltinPlugin 433
- function configurePlugin 446
- function resetPluginConfig 463
- function validatePlugin 477
- function describePlugin 503

(c) leans on:
- apps/zcode-cli/packages/adapters/src/config/config-factory.ts -> crates/zc-adapters/src/config/config_factory.rs [ported]: createConfig, type ConfigResult
- apps/zcode-cli/packages/adapters/src/config/file-config.adapter.ts -> crates/zc-adapters/src/config/file_config_adapter.rs [ported]: resolvePath
- apps/zcode-cli/packages/adapters/src/plugins/marketplace.ts -> crates/zc-adapters/src/plugins/marketplace.rs [ported]: listInstalledPluginRecords
- apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts -> crates/zc-bootstrap/src/app/official_plugin_definitions.rs [ported]: resolveOfficialPluginHostMcpServerNames
- apps/zcode-cli/packages/bootstrap/src/app/paths.ts -> crates/zc-bootstrap/src/app/paths.rs [ported]: getCliStorageRoot, getPluginStorageRoot
- apps/zcode-cli/packages/bootstrap/src/lib/plugin-storage-lock.ts -> crates/zc-bootstrap/src/lib_/plugin_storage_lock.rs [ported]: withPluginStorageLock
- apps/zcode-cli/packages/bootstrap/src/plugins.ts -> crates/zc-bootstrap/src/plugins.rs [ported]: addZCodePluginMarketplace, configureZCodePlugin, describeZCodePlugin, enrichCachedClaudeMarketplaceIconsForOverview, getZCodePluginsOverview, installZCodeMarketplacePlugin, removeZCodePluginMarketplace, resetZCodePluginConfig, resolveZCodePlugins, restoreBuiltinPlugin, setZCodePluginEnabled, uninstallZCodeMarketplacePlugin, updateZCodePluginMarketplace, validateZCodePlugin
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/plugins/index.ts -> crates/zc-contracts/src/plugins/index.rs [ported]: type PluginDiagnostic, type PluginMetadata
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeAvailablePluginSummary, type ZCodeInstalledPluginSummary, type ZCodePluginComponentGroup, type ZCodePluginDiagnostic, type ZCodePluginInfo, type ZCodePluginMarketplaceSummary, type ZCodePluginsConfigureResult, type ZCodePluginsDescribeResult, type ZCodePluginsInstallResult, type ZCodePluginsListResult, type ZCodePluginsMarketplaceMutationResult, type ZCodePluginsOverviewResult, type ZCodePluginsRestoreBuiltinResult, type ZCodePluginsSetEnabledResult, type ZCodePluginsUninstallResult, type ZCodePluginsValidateResult, zcodePluginsConfigureParamsSchema, zcodePluginsDescribeParamsSchema, zcodePluginsInstallParamsSchema, zcodePluginsListParamsSchema, zcodePluginsMarketplaceAddParamsSchema, zcodePluginsMarketplaceRemoveParamsSchema, zcodePluginsMarketplaceUpdateParamsSchema, zcodePluginsOverviewParamsSchema, zcodePluginsResetConfigParamsSchema, zcodePluginsRestoreBuiltinParamsSchema, zcodePluginsSetEnabledParamsSchema, zcodePluginsUninstallParamsSchema, zcodePluginsUpdateParamsSchema, zcodePluginsValidateParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/plugins-protocol-logger.test.ts, 54, 1
- apps/zcode-cli/packages/bootstrap/tests/plugins-protocol.test.ts, 734, 19

(e) what it does to the world (calls):
- environment 1: process.platform 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/provider-runtime-headers.ts

(a) 107 lines; ledger id 1602; Rust file crates/zc-bootstrap/src/zcode_protocol/provider_runtime_headers.rs (skeleton)

(b) exports (kind name line):
- function createProviderRuntimeHeadersPort 20

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeAppOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, protocolTraceFromTraceContext, type ZCodeProtocolAgentServerContext
- packages/shared/src/request-security-edition/verification-policy.ts -> crates/zc-shared/src/request_security_edition/verification_policy.rs [ported]: requestVerificationTimeoutMessage
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef, zcodeProtocolMethods, zcodeProtocolNotifications, zcodeProviderRuntimeHeadersResponseSchema
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/provider-runtime-headers-cancel.test.ts, 240, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-resources.ts

(a) 60 lines; ledger id 1388; Rust file crates/zc-bootstrap/src/zcode_protocol/runtime_resources.rs (skeleton)

(b) exports (kind name line):
- class ProtocolRuntimeResources 5; public methods: assertServing, close, constructor

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentDependencies

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/protocol-runtime-shutdown.test.ts, 188, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows-run.ts

(a) 201 lines; ledger id 1394; Rust file crates/zc-bootstrap/src/zcode_protocol/saved_workflows_run.rs (skeleton)

(b) exports (kind name line):
- function saveSavedWorkflowFromRunOp 94
- function findSavedWorkflowForRunOp 159

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: resolveDynamicWorkflowJournalStore
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/tools/saved-workflow.ts -> crates/zc-contracts/src/tools/saved_workflow.rs [ported]: SavedWorkflowMetaSchema, isValidSavedWorkflowName, type SavedWorkflowScope
- apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/store.ts -> crates/zc-core/src/tool/handlers/saved_workflows/store.rs [ported]: findSavedWorkflowShadowing, listSavedWorkflows, resolveSavedWorkflow, saveSavedWorkflow, savedWorkflowExists, savedWorkflowPath, savedWorkflowRoot, type ResolvedSavedWorkflow
- apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-analysis.ts -> crates/zc-core/src/tool/handlers/workflow_script_analysis.rs [ported]: analyzeScript
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type RunRecord
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSavedWorkflowEntry, type ZCodeWorkflowsForRunResult, type ZCodeWorkflowsSaveResult, zcodeWorkflowsForRunParamsSchema, zcodeWorkflowsSaveParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/saved-workflows-run-protocol.test.ts, 278, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts

(a) 267 lines; ledger id 1393; Rust file crates/zc-bootstrap/src/zcode_protocol/saved_workflows.rs (skeleton)

(b) exports (kind name line):
- function listSavedWorkflowsOp 51
- function getSavedWorkflowOp 69
- function updateSavedWorkflowMetaOp 95
- function deleteSavedWorkflowOp 118
- function listSavedWorkflowRunsOp 146
- function moveSavedWorkflowOp 230

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_projection.rs [skeleton]: artifactsOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: resolveDynamicWorkflowJournalStore, supportsRunIntrospection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/tools/saved-workflow.ts -> crates/zc-contracts/src/tools/saved_workflow.rs [ported]: SavedWorkflowMetaSchema, isValidSavedWorkflowName
- apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/frontmatter.ts -> crates/zc-core/src/tool/handlers/saved_workflows/frontmatter.rs [ported]: serializeSavedWorkflow
- apps/zcode-cli/packages/core/src/tool/handlers/saved-workflows/store.ts -> crates/zc-core/src/tool/handlers/saved_workflows/store.rs [ported]: listSavedWorkflows, moveSavedWorkflow, resolveSavedWorkflow, savedWorkflowPath, savedWorkflowRoot, type SavedWorkflowResolveFailure
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: ZCODE_WORKFLOWS_RUNS_MAX_LIMIT, type ZCodeSavedWorkflowRun, type ZCodeSavedWorkflowScope, type ZCodeWorkflowsDeleteResult, type ZCodeWorkflowsGetResult, type ZCodeWorkflowsListResult, type ZCodeWorkflowsMoveResult, type ZCodeWorkflowsRunsResult, type ZCodeWorkflowsUpdateMetaResult, zcodeWorkflowsDeleteParamsSchema, zcodeWorkflowsGetParamsSchema, zcodeWorkflowsListParamsSchema, zcodeWorkflowsMoveParamsSchema, zcodeWorkflowsRunsParamsSchema, zcodeWorkflowsUpdateMetaParamsSchema
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: unlink, writeFile

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/saved-workflows-protocol.test.ts, 737, 16

(e) what it does to the world (calls):
- file system 2: unlink 1, writeFile 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-residency.ts

(a) 94 lines; ledger id 1406; Rust file crates/zc-bootstrap/src/zcode_protocol/session_residency.rs (skeleton)

(b) exports (kind name line):
- function deactivateSessionRecord 24
- function createSessionResidentPoolHost 41
- function acquireSessionResidencyFinalization 10; passed on from apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts
- function runWithSessionResidencyFinalization 10; passed on from apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts
- interface SessionResidencyFinalizationOwner 10; passed on from apps/zcode-cli/packages/bootstrap/src/session-execution/contract.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/session-execution/contract.ts -> crates/zc-bootstrap/src/session_execution/contract.rs [skeleton]: type SessionResidencyFinalizationOwner
- apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts -> crates/zc-bootstrap/src/session_execution/residency_lease.rs [skeleton]: acquireSessionResidencyFinalization, runWithSessionResidencyFinalization
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts -> crates/zc-bootstrap/src/zcode_protocol/session_resident_pool.rs [skeleton]: type SessionDeactivationDecision, type SessionResidentPoolHost
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/session-resident-pool.test.ts, 999, 24

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/skill-reference-catalog.ts

(a) 66 lines; ledger id 1392; Rust file crates/zc-bootstrap/src/zcode_protocol/skill_reference_catalog.rs (skeleton)

(b) exports (kind name line):
- function getSkillReferenceCatalog 16

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/skills.ts -> crates/zc-bootstrap/src/skills.rs [ported]: listZCodeSkills
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, requireSession, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/skills/index.ts -> crates/zc-contracts/src/skills/index.rs [ported]: type SkillLoadOutcome, type SkillMetadata
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSkillReferenceCatalogEntry, type ZCodeSkillsReferenceCatalogResult, zcodeSkillsReferenceCatalogParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/skill-reference-catalog.test.ts, 113, 3
- apps/zcode-cli/packages/bootstrap/tests/visualize-skill-gate.test.ts, 143, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/topic-resource-port.ts

(a) 66 lines; ledger id 1598; Rust file crates/zc-bootstrap/src/zcode_protocol/topic_resource_port.rs (skeleton)

(b) exports (kind name line):
- function createProtocolTopicResourcePort 16

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: protocolTraceFromTraceContext, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/interfaces/topic-resource.port.ts -> crates/zc-contracts/src/interfaces/topic_resource_port.rs [ported]: type TopicResourcePort
- packages/shared/src/channel-mention.ts -> crates/zc-shared/src/channel_mention.rs [ported]: channelReplyResultSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeProtocolMethods, zcodeTopicResourceCancelResultSchema, zcodeTopicResourceReadResultSchema
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/topic-resource-port.test.ts, 158, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-workspace-config.ts

(a) 59 lines; ledger id 1629; Rust file crates/zc-bootstrap/src/zcode_protocol/v4_workspace_config.rs (skeleton)

(b) exports (kind name line):
- function toV4WorkspaceConfigState 11
- function buildLiveWorkspaceConfigStateV4 42

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs [ported]: mapSessionSettings
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/slash-commands.ts -> crates/zc-bootstrap/src/zcode_protocol/slash_commands.rs [skeleton]: listProtocolSlashCommands
- packages/shared/src/zcode-agent-model-state.ts -> crates/zc-shared/src/zcode_agent_model_state.rs [ported]: getZCodeAgentModeSelectOptions, normalizeAvailableZCodeMode
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: type WorkspaceConfigState
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionSettingsState
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeSlashCommand

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts

(a) 166 lines; ledger id 1604; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_protocol.rs (skeleton)

(b) exports (kind name line):
- function getMcpUiAppToolRegistry 34
- function registerMcpUiAppTools 95
- function unregisterMcpUiAppTools 114
- function claimMcpUiAppToolCall 126
- function resolveMcpUiAppToolCall 142
- function clearMcpUiAppToolsForSession 160

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appTools.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools.rs [skeleton]: McpUiAppToolRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs [skeleton]: McpUiServerScopeError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/handlers.rs [skeleton]: assertMcpUiServerScope
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs [skeleton]: mcpUiInstances
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/session_access.rs [skeleton]: createMcpUiSessionAccess
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, parseParams, requireSession, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type PluginUiAppToolCallRequestedPayload, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpUiAppToolAcceptedResult, type ZCodeMcpUiRegisterAppToolsResult, type ZCodeMcpUiUnregisterAppToolsResult, zcodeMcpUiClaimAppToolCallParamsSchema, zcodeMcpUiRegisterAppToolsParamsSchema, zcodeMcpUiResolveAppToolCallParamsSchema, zcodeMcpUiUnregisterAppToolsParamsSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: new Date() 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts

(a) 149 lines; ledger id 1389; Rust file crates/zc-bootstrap/src/zcode_protocol/workspace_model_runtime.rs (skeleton)

(b) exports (kind name line):
- function readWorkspacePresentation 21
- function testProviderModelConnectivity 39
- function createWorkspaceZCodeApp 71
- function hasSessionModelProvider 112
- function ensureSessionModelAvailable 132
- function resolveSessionModelContextWindow 141

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp, type ZCodeAppOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/model_config_mutation.rs [skeleton]: runSessionModelConfigMutation
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/provider-runtime-headers.ts -> crates/zc-bootstrap/src/zcode_protocol/provider_runtime_headers.rs [skeleton]: createProviderRuntimeHeadersPort
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, type ZCodeProtocolAgentServerContext, type ZCodeProtocolSessionRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/slash-commands.ts -> crates/zc-bootstrap/src/zcode_protocol/slash_commands.rs [skeleton]: listProtocolSlashCommands
- apps/zcode-cli/packages/contracts/src/events/in-memory-session-event-store.ts -> crates/zc-contracts/src/events/in_memory_session_event_store.rs [ported]: createInMemorySessionEventStore
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: offPeakLifecycleNotificationSchema
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: V4_NOTIFICATIONS
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef, zcodeProviderTestModelConnectivityParamsSchema, zcodeWorkspaceReadPresentationParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/provider-runtime-headers-cancel.test.ts, 240, 5
- apps/zcode-cli/packages/bootstrap/tests/session-context-window.test.ts, 41, 2
- apps/zcode-cli/packages/bootstrap/tests/visualize-skill-gate.test.ts, 143, 5
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-broker.ts

(a) 812 lines; ledger id 1385; Rust file crates/zc-bootstrap/src/zcode_protocol/interaction_broker.rs (skeleton)

(b) exports (kind name line):
- function createProtocolInteractionBroker 66
- function requestMcpElicitation 250

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/permission-options.ts -> crates/zc-bootstrap/src/permission_options.rs [ported]: PERMISSION_DENIED_BY_USER_CONTENT, SESSION_ALLOW_PERMISSION_OPTION_KIND, buildPermissionDeniedContent, buildProtocolPermissionOptions, buildSessionPermissionUpdates, toLegacyPermissionOptionsPolicy
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: type V4InteractionAnswer, type V4InteractionRegistrationOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/mcp_elicitation.rs [skeleton]: MCP_ELICITATION_INTERACTION, MCP_ELICITATION_TOOL_NAME, mcpElicitationContentFromAnswers, mcpElicitationQuestions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-response-race.ts -> crates/zc-bootstrap/src/zcode_protocol/interaction_response_race.rs [skeleton]: raceClientRequestWithV4Interaction
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: PROTOCOL_CLIENT_REQUEST_ERROR_CODES, ProtocolRequestError, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workflow-settings-answer.ts -> crates/zc-bootstrap/src/zcode_protocol/workflow_settings_answer.rs [skeleton]: withWorkflowSettingsAdjustment
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType, createCoreError
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpElicitationRequest, type McpElicitationResult
- apps/zcode-cli/packages/contracts/src/interfaces/permission.port.ts -> crates/zc-contracts/src/interfaces/permission_port.rs [ported]: type PermissionBrokerPort, type PermissionBrokerRequest, type PermissionBrokerRequestOptions, type PermissionBrokerResult
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: SESSION_ENTRY_USER_INPUT_AUTO_RESOLUTION
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId
- apps/zcode-cli/packages/contracts/src/tools/amend-workflow.ts -> crates/zc-contracts/src/tools/amend_workflow.rs [ported]: AMEND_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/ask-user-question.ts -> crates/zc-contracts/src/tools/ask_user_question.rs [ported]: ASK_USER_QUESTION_TOOL_NAME, AskUserQuestionInputSchema, type AskUserQuestion
- apps/zcode-cli/packages/contracts/src/tools/create-workflow.ts -> crates/zc-contracts/src/tools/create_workflow.rs [ported]: CREATE_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/plan-mode.ts -> crates/zc-contracts/src/tools/plan_mode.rs [ported]: EXIT_PLAN_MODE_TOOL_NAME
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: WORKFLOW_REFINE_PERMISSION_OPTION_ID, type ZCodePermissionResponse, zcodePermissionResponseSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeUserInputQuestion, type ZCodeUserInputResponse, zcodeProtocolMethods, zcodeUserInputResponseSchema
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodePermissionOption
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/guarded-interaction-lifecycle.test.ts, 287, 7
- apps/zcode-cli/packages/bootstrap/tests/permission-full-access-broker.test.ts, 191, 7
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117

(e) what it does to the world (calls):
- clock 9: new Date() 9

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts

(a) 68 lines; ledger id 1610; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/sampling_protocol.rs (skeleton)

(b) exports (kind name line):
- function sampleMcpUi 15
- function cancelMcpUiSampling 56

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs [skeleton]: mcpUiInstances
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingCalls.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/sampling_calls.rs [skeleton]: McpUiSamplingCalls
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: parseParams, requireSession, type ZCodeProtocolAgentServerContext
- packages/shared/src/mcp-apps/sampling.ts -> crates/zc-shared/src/mcp_apps/sampling.rs [ported]: mcpAppsSamplingResultSchema
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: zcodeMcpUiCancelSamplingParamsSchema, zcodeMcpUiSamplingParamsSchema

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts

(a) 332 lines; ledger id 1608; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/protocol.rs (skeleton)

(b) exports (kind name line):
- function readMcpUiResource 36
- function callMcpUiTool 60
- function cancelMcpUiToolCall 77
- function listMcpUiResources 92
- function listMcpUiResourceTemplates 108
- function subscribeMcpUiResource 127
- function unsubscribeMcpUiResource 146
- function readMcpUiResourceForUi 166
- function openMcpUiInstance 216
- function closeMcpUiInstance 299
- function validateMcpUiInstance 320

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_protocol.rs [skeleton]: getMcpUiAppToolRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs [skeleton]: McpUiResourceRejectedError, McpUiServerScopeError, McpUiToolAccessError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/handlers.rs [skeleton]: clearMcpUiInstanceCalls, createMcpUiHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/instances.rs [skeleton]: mcpUiInstances
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/resource_contract.rs [skeleton]: McpUiNotSupportedError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/session_access.rs [skeleton]: createMcpUiSessionAccess
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, parseParams, requireSession, type ZCodeProtocolAgentServerContext
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeMcpReadResourceResult, type ZCodeMcpUiCallToolResult, type ZCodeMcpUiCancelCallResult, type ZCodeMcpUiListResourceTemplatesResult, type ZCodeMcpUiListResourcesResult, type ZCodeMcpUiReadResourceResult, zcodeMcpReadResourceParamsSchema, zcodeMcpUiCallToolParamsSchema, zcodeMcpUiCancelCallParamsSchema, zcodeMcpUiCloseInstanceParamsSchema, zcodeMcpUiListResourcesParamsSchema, zcodeMcpUiOpenInstanceParamsSchema, zcodeMcpUiReadResourceParamsSchema, zcodeMcpUiResourceSubscriptionParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/mcp-ui-connection-ready.test.ts, 54, 1

(e) what it does to the world (calls):
- clock 2: new Date() 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/index.ts

(a) 32 lines; ledger id 1396; Rust file crates/zc-bootstrap/src/zcode_protocol/mcp_ui/index.rs (skeleton)

(b) exports (kind name line):
- re-export * of './appToolsContract.js' 1
- function claimMcpUiAppToolCall 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
- function clearMcpUiAppToolsForSession 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
- function registerMcpUiAppTools 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
- function resolveMcpUiAppToolCall 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
- function unregisterMcpUiAppTools 2; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
- re-export * of './contract.js' 9
- function abortMcpUiToolCallsForSession 10; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts
- function assertMcpUiServerScope 10; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts
- function createMcpUiHandlers 10; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts
- function routeMcpServerNotification 15; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/notifications.ts
- function callMcpUiTool 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function cancelMcpUiToolCall 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function closeMcpUiInstance 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function listMcpUiResourceTemplates 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function listMcpUiResources 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function openMcpUiInstance 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function readMcpUiResource 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function readMcpUiResourceForUi 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function subscribeMcpUiResource 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function unsubscribeMcpUiResource 16; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function createMcpUiSessionAccess 28; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts
- function validateMcpUiInstance 30; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts
- function sampleMcpUi 32; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts
- function cancelMcpUiSampling 32; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsContract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_contract.rs [skeleton]: (re-exports all)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_protocol.rs [skeleton]: claimMcpUiAppToolCall, clearMcpUiAppToolsForSession, registerMcpUiAppTools, resolveMcpUiAppToolCall, unregisterMcpUiAppTools
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/contract.rs [skeleton]: (re-exports all)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/handlers.rs [skeleton]: abortMcpUiToolCallsForSession, assertMcpUiServerScope, createMcpUiHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/notifications.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/notifications.rs [skeleton]: routeMcpServerNotification
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/protocol.rs [skeleton]: callMcpUiTool, cancelMcpUiToolCall, closeMcpUiInstance, listMcpUiResourceTemplates, listMcpUiResources, openMcpUiInstance, readMcpUiResource, readMcpUiResourceForUi, subscribeMcpUiResource, unsubscribeMcpUiResource, validateMcpUiInstance
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/sampling_protocol.rs [skeleton]: cancelMcpUiSampling, sampleMcpUi
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/session_access.rs [skeleton]: createMcpUiSessionAccess

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-operations.ts

(a) 4222 lines; ledger id 1386; Rust file crates/zc-bootstrap/src/zcode_protocol/server_operations.rs (skeleton)

(b) exports (kind name line):
- function createSession 1242
- function createSessionRecordForV4 1258
- interface ActivatedSessionForResume 1442
- function discardFailedSessionResume 1450
- function activateSessionForResume 1473
- function resumeSession 1590
- function listSessions 1693
- function listSessionSubagents 1764
- function getUsageStats 1859
- function readSession 1913
- function readSessionContextUsage 1932
- function readMessages 1960
- function readEvents 1973
- function subscribeSession 1984
- function sendPrompt 2012
- function compactSession 2109
- function goalSession 2216
- function forkSession 2323
- function registerForkedSession 2350
- function stopSession 2702
- function cancelBackgroundTask 2760
- function setModel 2790
- function setThoughtLevel 2801
- function setMode 2818
- function closeSession 2826
- function shouldCloseSessionForExpectedPersistence 2851
- function generateWorkspaceText 2858
- function ensureSessionModelAvailableForNextTurn 2954
- function getTaskTokenUsage 3021
- function onSessionEvent 3106
- function afterStateMutation 4168

(c) leans on:
- apps/zcode-cli/packages/adapters/src/exec/bash-shell-provider.ts -> crates/zc-adapters/src/exec/bash_shell_provider.rs [ported]: resolveEffectiveBashShellSelection
- apps/zcode-cli/packages/bootstrap/src/app/paths.ts -> crates/zc-bootstrap/src/app/paths.rs [ported]: projectIdFromDirectory
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type SendInputOptions
- apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts -> crates/zc-bootstrap/src/session_execution/model_context.rs [skeleton]: createModelExecutionContext
- apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts -> crates/zc-bootstrap/src/session_execution/residency_lease.rs [skeleton]: runWithSessionResidencyFinalization
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadata
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/model_config_mutation.rs [skeleton]: runSessionModelConfigMutation
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/task_list_session_membership.rs [skeleton]: TASK_LIST_SESSION_TYPES, isTaskListSessionType
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/automation-port.ts -> crates/zc-bootstrap/src/zcode_protocol/automation_port.rs [skeleton]: createProtocolAutomationPort
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/browser-control-broker.ts -> crates/zc-bootstrap/src/zcode_protocol/browser_control_broker.rs [skeleton]: createProtocolBrowserControlBroker
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/computer-use-operation-event.ts -> crates/zc-bootstrap/src/zcode_protocol/computer_use_operation_event.rs [skeleton]: mapComputerUseOperationEvent
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/dynamic-workflow-policy.ts -> crates/zc-bootstrap/src/zcode_protocol/dynamic_workflow_policy.rs [skeleton]: resolveDynamicWorkflowRuntimeGate
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-broker.ts -> crates/zc-bootstrap/src/zcode_protocol/interaction_broker.rs [skeleton]: createProtocolInteractionBroker
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_protocol.rs [skeleton]: clearMcpUiAppToolsForSession
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/handlers.rs [skeleton]: abortMcpUiToolCallsForSession
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/model_mapper.rs [skeleton]: formatProtocolModelSelection, optionalModelSelectionFromString
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/offpeak-port.ts -> crates/zc-bootstrap/src/zcode_protocol/offpeak_port.rs [skeleton]: createProtocolOffPeakPort
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts -> crates/zc-bootstrap/src/zcode_protocol/protocol_mcp_config.rs [skeleton]: protocolMcpServersToRuntimeMcpConfig
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: ProtocolRequestError, assertExpectedRevision, createProtocolLogger, createProtocolRootTraceContext, parseParams, protocolTraceFromTraceContext, requireSession, type ZCodeProtocolAgentServerContext, type ZCodeProtocolSessionRecord, type ZCodeProtocolToolInputTransmissionState
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-debug.ts -> crates/zc-bootstrap/src/zcode_protocol/session_debug.rs [skeleton]: observeSessionDebug
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts -> crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs [ported]: buildSessionSnapshot, mapSessionEventForProtocol, mapSessionInfo, resolveSessionContextUsage, shouldExposeSessionEventToProtocol
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/subagent-session-query.ts -> crates/zc-bootstrap/src/zcode_protocol/subagent_session_query.rs [ported]: collectSubagentChildSessionIds, paginateEndedSubagents, projectSessionSubagents
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/topic-resource-port.ts -> crates/zc-bootstrap/src/zcode_protocol/topic_resource_port.rs [skeleton]: createProtocolTopicResourcePort
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/usage-stats-builder.ts -> crates/zc-bootstrap/src/zcode_protocol/usage_stats_builder.rs [skeleton]: buildAppUsageSnapshot, resolveTzOffsetMs
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace_model_runtime.rs [skeleton]: createWorkspaceZCodeApp, ensureSessionModelAvailable
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace.rs [skeleton]: buildWorkspaceRef
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType, createCoreError
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type TargetCompletionVerificationPayload, type TurnBackgroundAttribution
- apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts -> crates/zc-contracts/src/interfaces/execution_port.rs [ported]: type ExecutionShellSelection
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION, type MessageWithParts, type SessionInfo, type SessionTaskType, type UsageStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type CollaborationMode
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createMessageId, createPartId, createSessionId, type EventId, type MessageId, type QueryId, type SessionId, type TraceId, type TurnId, type WorkspaceId
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type ModelId, type ModelProviderId
- apps/zcode-cli/packages/contracts/src/rewind/index.ts -> crates/zc-contracts/src/rewind/index.rs [ported]: RewindScope, RewindStrategy, parseRewindTriggeredPayload
- apps/zcode-cli/packages/core/src/agent/turn-state.ts -> crates/zc-core/src/agent/turn_state.rs [ported]: type TurnAttachment
- apps/zcode-cli/packages/core/src/runtime/helpers/persisted-remote-session-path-repair.ts -> crates/zc-core/src/runtime/helpers/persisted_remote_session_path_repair.rs [ported]: repairPersistedRemoteSessionPaths
- packages/shared/src/app-runtime-preferences.ts -> crates/zc-shared/src/app_runtime_preferences.rs [ported]: type AppToolSearchMode
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/conversation-message-projection-policy.ts -> crates/zc-shared/src/conversation_message_projection_policy.rs [ported]: getConversationMessageProjectionPolicy
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: OFF_PEAK_EXECUTION_TOOL_DENYLIST
- packages/shared/src/protocol.ts -> crates/zc-shared/src/protocol.rs [ported]: type IntegratedTerminalShellSelection
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: isRemoteWorkspaceIdentity, parseRemoteWorkspaceIdentity
- packages/shared/src/subagent-runtime-config.ts -> crates/zc-shared/src/subagent_runtime_config.rs [ported]: subagentRuntimeConfigSchema
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isAuxiliarySessionKind, isReadonlyAgentSessionKind
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY, ZCODE_SESSION_RUNTIME_PREFERENCES_REQUEST_TIMEOUT_MS, type ZCodeDeliveryKind, type ZCodeModelContextBudgetStrategy, type ZCodeSessionCreateParams, type ZCodeSessionEvent, type ZCodeSessionHistoryTarget, type ZCodeSessionPersistence, type ZCodeSessionResumeParams, type ZCodeSessionRuntimePreferencesResult, type ZCodeSessionRuntimePreferencesScope, type ZCodeStateUpdatedNotification, type ZCodeWorkspaceRef, zcodeProtocolErrorCodes, zcodeProtocolMethods, zcodeSessionCancelBackgroundTaskParamsSchema, zcodeSessionCloseParamsSchema, zcodeSessionCompactParamsSchema, zcodeSessionCreateParamsSchema, zcodeSessionEventsParamsSchema, zcodeSessionForkParamsSchema, zcodeSessionGoalParamsSchema, zcodeSessionListParamsSchema, zcodeSessionMessagesParamsSchema, zcodeSessionReadParamsSchema, zcodeSessionResumeParamsSchema, zcodeSessionRuntimePreferencesResultSchema, zcodeSessionSendParamsSchema, zcodeSessionSetModeParamsSchema, zcodeSessionSetModelParamsSchema, zcodeSessionSetThoughtLevelParamsSchema, zcodeSessionStopParamsSchema, zcodeSessionSubagentsParamsSchema, zcodeSessionSubscribeParamsSchema, zcodeTaskTokenUsageParamsSchema, zcodeUsageStatsParamsSchema, zcodeWorkspaceGenerateTextParamsSchema
- packages/shared/src/zcode-protocol/trace.ts -> crates/zc-shared/src/zcode_protocol/trace.rs [ported]: type ZCodeProtocolTrace
- packages/shared/src/zcode-session-content-profile.ts -> crates/zc-shared/src/zcode_session_content_profile.rs [ported]: elideSessionSnapshotForIndex

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-policy.test.ts, 181, 7
- apps/zcode-cli/packages/bootstrap/tests/offpeak-port.test.ts, 244, 9
- apps/zcode-cli/packages/bootstrap/tests/session-debug.test.ts, 120, 6
- apps/zcode-cli/packages/bootstrap/tests/session-lifecycle-logging.test.ts, 219, 6
- apps/zcode-cli/packages/bootstrap/tests/shared-context-selection-import.test.ts, 69, 1
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- environment 4: process.cwd 2, process.env 1, process.platform 1
- clock 39: Date.now 39

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-bridge.ts

(a) 2141 lines; ledger id 1405; Rust file crates/zc-bootstrap/src/zcode_protocol/v4_bridge.rs (skeleton)

(b) exports (kind name line):
- function resolveInputCommandForAdmission 298
- function isConversationInputAdmissionCommand 406
- function registerCommittedForkBestEffort 550
- interface HighspeedTurnTerminalPersistenceContext 582
- function persistHighspeedTimingOnTurnTerminal 600
- function createConversationV4Gateway 661

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/assistant-feedback-persistence.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/assistant_feedback_persistence.rs [skeleton]: persistAssistantFeedback
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-event-merge.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/cold_event_merge.rs [skeleton]: loadPersistedConversationMaterialization, mergeColdConversationEvents
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-file-change-summaries.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/cold_file_change_summaries.rs [skeleton]: buildColdFileChangeSummaries, readConversationFileChangesFromEvents
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/command_inbox.rs [skeleton]: queueItemIdForCommand
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: V4CommandExecutor
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/interaction_background.rs [skeleton]: V4CapabilityUnsupportedError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/queue.rs [skeleton]: V4QueuePromotionLeaseUnavailableError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4QueuedTurnExecution
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/create-session-command-fact.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/create_session_command_fact.rs [skeleton]: lookupGlobalCreateSessionCommand
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/highspeed-metrics-persistence.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/highspeed_metrics_persistence.rs [skeleton]: persistHighspeedMetrics, persistHighspeedTiming
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-facts.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/persistent_command_facts.rs [skeleton]: loadPersistentCommandFacts, savePersistentCommandFact
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/persistent_command_index.rs [skeleton]: PersistentCommandIndex
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: type ConversationRowTargetResolution, type SessionUsageSeed
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/projection_state.rs [skeleton]: HYDRATION_TRACE_ID
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/queue-auto-drain.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/queue_auto_drain.rs [skeleton]: shouldAutoDrainV4QueueHead
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/stable-fork-target.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/stable_fork_target.rs [skeleton]: resolveStableForkTargetFromTranscript
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/task_list_session_membership.rs [skeleton]: TASK_LIST_SESSION_TYPES, isTaskListSessionType
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs [skeleton]: ConversationV4Gateway, V4CommandNotImplementedError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/background-work-owner.ts -> crates/zc-bootstrap/src/zcode_protocol/background_work_owner.rs [skeleton]: readBackgroundBashOutputFromOwner
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/fork-model-selection.ts -> crates/zc-bootstrap/src/zcode_protocol/fork_model_selection.rs [skeleton]: cloneModelSelection, derivedSessionModelSelection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-operations.ts -> crates/zc-bootstrap/src/zcode_protocol/server_operations.rs [skeleton]: activateSessionForResume, afterStateMutation, createSessionRecordForV4, discardFailedSessionResume, ensureSessionModelAvailableForNextTurn, listSessionSubagents, readSessionContextUsage, registerForkedSession
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: createProtocolLogger, type ZCodeProtocolAgentServerContext, type ZCodeProtocolSessionRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-workspace-config.ts -> crates/zc-bootstrap/src/zcode_protocol/v4_workspace_config.rs [skeleton]: buildLiveWorkspaceConfigStateV4
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace_model_runtime.rs [skeleton]: hasSessionModelProvider, resolveSessionModelContextWindow
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace.rs [skeleton]: resolveWorkspaceRefFromId
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type DynamicWorkflowRunProgressPayload, type SessionEvent
- apps/zcode-cli/packages/contracts/src/index.ts -> crates/zc-contracts/src/index.rs [ported]: (whole module)
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION, type ForkCommitBundle, type MessageWithParts, type SessionStorePort, type StableForkGoalBoundaryMetadata
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type CollaborationMode, type SessionEventStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId, createSessionId, type EventId, type MessageId, type SessionId, type TraceId, type TurnId, type WorkspaceId
- apps/zcode-cli/packages/contracts/src/tools/target.ts -> crates/zc-contracts/src/tools/target.rs [ported]: type GoalStatus
- apps/zcode-cli/packages/core/src/runtime/helpers/turn-errors.ts -> crates/zc-core/src/runtime/helpers/turn_errors.rs [ported]: createExternalTurnFaultError
- packages/shared/src/conversation-message-projection-policy.ts -> crates/zc-shared/src/conversation_message_projection_policy.rs [ported]: isConversationRealUserTurnStarter
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: parseRemoteWorkspaceIdentity
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isReadonlyAgentSessionKind
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope
- packages/shared/src/zcode-protocol-v4/input-intent.ts -> crates/zc-shared/src/zcode_protocol_v4/input_intent.rs [ported]: conversationInputIntentSchema, type ConversationInputIntent
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: type SessionSummary
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: V4_NOTIFICATIONS, type V4ConversationFileChangesResult, type V4ConversationFileRewindPreviewResult
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeSessionContextUsage, type ZCodeWorkspaceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/highspeed-turn-terminal-guard.test.ts, 174, 3
- apps/zcode-cli/packages/bootstrap/tests/session-lifecycle-logging.test.ts, 219, 6
- apps/zcode-cli/packages/bootstrap/tests/v4-detached-child-hydration.test.ts, 358, 3
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94
- apps/zcode-cli/packages/bootstrap/tests/v4-input-admission.test.ts, 184, 6
- apps/zcode-cli/packages/bootstrap/tests/v4-workflow-cold-replay.test.ts, 293, 3

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 3: Date.now 3

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server.ts

(a) 1078 lines; ledger id 1046; Rust file crates/zc-bootstrap/src/zcode_protocol/server.rs (skeleton)

(b) exports (kind name line):
- function notifyWorkspaceHookTrustGrantSessions 161
- interface ZCodeProtocolPostResponseBatch 216
- class ZCodeProtocolAgentServer 233; public methods: clearPostResponseMessages, collectMemoryDiagnostics, constructor, disconnectClient, disposeProjections, handleMcpNotification, handleMessage, officialMcpAuthRequestContext, pruneDetachedChildPublishers, pruneSessionEventStores, rebalanceResidentSessions, requestMcpElicitation, setNotificationSink, shutdown, takePostResponseBatch, takePostResponseMessages
- interface ZCodeProtocolAgentDependencies 148; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
- interface ZCodeProtocolSessionRecord 148; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: V4InteractionRegistry, resolveV4InteractionRegistryOptionsFromEnv
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/account-provider-config.ts -> crates/zc-bootstrap/src/zcode_protocol/account_provider_config.rs [skeleton]: refreshProviderRegistry, updateAccountProviderConfig
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/browser-control-broker.ts -> crates/zc-bootstrap/src/zcode_protocol/browser_control_broker.rs [skeleton]: createProtocolBrowserControlBroker
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/dynamic-workflow-policy.ts -> crates/zc-bootstrap/src/zcode_protocol/dynamic_workflow_policy.rs [skeleton]: updateDynamicWorkflowPolicy
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-broker.ts -> crates/zc-bootstrap/src/zcode_protocol/interaction_broker.rs [skeleton]: requestMcpElicitation
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-preferences.ts -> crates/zc-bootstrap/src/zcode_protocol/interaction_preferences.rs [skeleton]: updateInteractionPreferences
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/app_tools_protocol.rs [skeleton]: claimMcpUiAppToolCall, registerMcpUiAppTools, resolveMcpUiAppToolCall, unregisterMcpUiAppTools
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/notifications.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/notifications.rs [skeleton]: routeMcpServerNotification
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/protocol.rs [skeleton]: callMcpUiTool, cancelMcpUiToolCall, closeMcpUiInstance, listMcpUiResourceTemplates, listMcpUiResources, openMcpUiInstance, readMcpUiResource, readMcpUiResourceForUi, subscribeMcpUiResource, unsubscribeMcpUiResource, validateMcpUiInstance
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/samplingProtocol.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp_ui/sampling_protocol.rs [skeleton]: cancelMcpUiSampling, sampleMcpUi
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp.ts -> crates/zc-bootstrap/src/zcode_protocol/mcp.rs [skeleton]: listMcpServers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-io-preferences.ts -> crates/zc-bootstrap/src/zcode_protocol/model_io_preferences.rs [skeleton]: updateModelIoPreferences
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/off-peak-tool-policy.ts -> crates/zc-bootstrap/src/zcode_protocol/off_peak_tool_policy.rs [skeleton]: updateOffPeakToolPolicy
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-reference-catalog.ts -> crates/zc-bootstrap/src/zcode_protocol/plugin_reference_catalog.rs [skeleton]: getPluginReferenceCatalog, resolveSuggestedPluginReference
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugin-ui-surfaces.ts -> crates/zc-bootstrap/src/zcode_protocol/plugin_ui_surfaces.rs [skeleton]: listPluginUiSurfaces
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/plugins.ts -> crates/zc-bootstrap/src/zcode_protocol/plugins.rs [skeleton]: addPluginMarketplace, configurePlugin, describePlugin, getPluginsOverview, installPlugin, listPlugins, removePluginMarketplace, resetPluginConfig, restoreBuiltinPlugin, setPluginEnabled, uninstallPlugin, updatePlugin, updatePluginMarketplace, validatePlugin
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/process-child-processes.ts -> crates/zc-bootstrap/src/zcode_protocol/process_child_processes.rs [skeleton]: listChildProcesses
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-resources.ts -> crates/zc-bootstrap/src/zcode_protocol/runtime_resources.rs [skeleton]: ProtocolRuntimeResources
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows-run.ts -> crates/zc-bootstrap/src/zcode_protocol/saved_workflows_run.rs [skeleton]: findSavedWorkflowForRunOp, saveSavedWorkflowFromRunOp
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts -> crates/zc-bootstrap/src/zcode_protocol/saved_workflows.rs [skeleton]: deleteSavedWorkflowOp, getSavedWorkflowOp, listSavedWorkflowRunsOp, listSavedWorkflowsOp, moveSavedWorkflowOp, updateSavedWorkflowMetaOp
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-operations.ts -> crates/zc-bootstrap/src/zcode_protocol/server_operations.rs [skeleton]: cancelBackgroundTask, closeSession, compactSession, createSession, forkSession, generateWorkspaceText, getTaskTokenUsage, getUsageStats, goalSession, listSessionSubagents, listSessions, readEvents, readMessages, readSession, resumeSession, sendPrompt, setMode, setModel, setThoughtLevel, stopSession, subscribeSession
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts -> crates/zc-bootstrap/src/zcode_protocol/server_types.rs [skeleton]: PROTOCOL_CLIENT_REQUEST_ERROR_CODES, ProtocolRequestError, createProtocolLogger, isErrorResponse, isNotification, isRequest, isResponse, parseParams, toProtocolError, type ParamsSchema, type ZCodeProtocolAgentDependencies, type ZCodeProtocolAgentServerContext, type ZCodeProtocolClientRequestOptions, type ZCodeProtocolSessionRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-debug.ts -> crates/zc-bootstrap/src/zcode_protocol/session_debug.rs [skeleton]: querySessionDebug
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-residency.ts -> crates/zc-bootstrap/src/zcode_protocol/session_residency.rs [skeleton]: createSessionResidentPoolHost
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts -> crates/zc-bootstrap/src/zcode_protocol/session_resident_pool.rs [skeleton]: DEFAULT_SESSION_RESIDENT_HIGH_WATER_COUNT, SessionResidentPool
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/skill-reference-catalog.ts -> crates/zc-bootstrap/src/zcode_protocol/skill_reference_catalog.rs [skeleton]: getSkillReferenceCatalog
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/v4-bridge.ts -> crates/zc-bootstrap/src/zcode_protocol/v4_bridge.rs [skeleton]: createConversationV4Gateway
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-hook-trust.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace_hook_trust.rs [skeleton]: grantWorkspaceHookTrustForProtocol
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts -> crates/zc-bootstrap/src/zcode_protocol/workspace_model_runtime.rs [skeleton]: readWorkspacePresentation, testProviderModelConnectivity
- apps/zcode-cli/packages/contracts/src/events/in-memory-session-event-store.ts -> crates/zc-contracts/src/events/in_memory_session_event_store.rs [ported]: createInMemorySessionEventStore
- apps/zcode-cli/packages/contracts/src/interfaces/browser-control.port.ts -> crates/zc-contracts/src/interfaces/browser_control_port.rs [ported]: type BrowserControlPort
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpElicitationRequest, type McpElicitationResult, type McpServerNotification
- apps/zcode-cli/packages/core/src/hooks/workspace-hook-policy.ts -> crates/zc-core/src/hooks/workspace_hook_policy.rs [ported]: InMemoryWorkspaceHookPolicyProvider
- packages/shared/src/networkCapture.ts -> crates/zc-shared/src/network_capture.rs [ported]: networkCaptureControlSchema
- packages/shared/src/node/networkCapture.ts -> crates/zc-shared/src/node/network_capture.rs [ported]: createNodeNetworkCapture
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: offPeakControlParamsSchema, offPeakControlResultSchema
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: parseSessionsIndexTopic
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: V4_METHODS, V4_NOTIFICATIONS, parseConversationTopic
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: parseWorkspaceConfigTopic
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolError, type ZCodeProtocolMessage, type ZCodeProtocolMethod, type ZCodeProtocolNotification, type ZCodeProtocolRequest, type ZCodeProtocolRequestId, type ZCodeProtocolResponse, zcodePluginsCancelOperationParamsSchema, zcodeProtocolMethods, zcodeProtocolNotifications, zcodeWorkspaceCancelGenerateTextParamsSchema, zcodeWorkspaceHookTrustGrantParamsSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/account-config-delivery.test.ts, 121, 4
- apps/zcode-cli/packages/bootstrap/tests/app-subagent-legacy-init.test.ts, 429, 9
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-policy.test.ts, 181, 7
- apps/zcode-cli/packages/bootstrap/tests/offpeak-port.test.ts, 244, 9
- apps/zcode-cli/packages/bootstrap/tests/protocol-runtime-shutdown.test.ts, 188, 6
- apps/zcode-cli/packages/bootstrap/tests/protocol-unbound-resume.test.ts, 298, 2
- apps/zcode-cli/packages/bootstrap/tests/provider-runtime-headers-cancel.test.ts, 240, 5
- apps/zcode-cli/packages/bootstrap/tests/session-event-store-retention.protocol.test.ts, 272, 3
- apps/zcode-cli/packages/bootstrap/tests/session-resident-pool.test.ts, 999, 24
- apps/zcode-cli/packages/bootstrap/tests/session-selection-protocol.test.ts, 114, 2
- apps/zcode-cli/packages/bootstrap/tests/shared-context-selection-import.test.ts, 69, 1
- apps/zcode-cli/packages/bootstrap/tests/v4-auto-drain-race.test.ts, 254, 1
- apps/zcode-cli/packages/bootstrap/tests/v4-cold-resume.test.ts, 3397, 47
- apps/zcode-cli/packages/bootstrap/tests/workspace-hook-trust-protocol.test.ts, 246, 8
- apps/zcode-cli/packages/bootstrap/tests/zcode-protocol.test.ts, 8233, 116

(e) what it does to the world (calls):
- timers 2: setTimeout 2
- environment 1: process.env 1
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/resource-sampler.ts

(a) 67 lines; ledger id 1049; Rust file crates/zc-bootstrap/src/zcode_protocol/resource_sampler.rs (skeleton)

(b) exports (kind name line):
- function startProtocolResourceSampler 15

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/process-resource-sampler.ts -> crates/zc-bootstrap/src/process_resource_sampler.rs [skeleton]: createZCodeProcessResourceSampler, type ZCodeProcessResourceSampler
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server.ts -> crates/zc-bootstrap/src/zcode_protocol/server.rs [skeleton]: type ZCodeProtocolAgentServer
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- packages/shared/src/memoryDiagnostics.ts -> crates/zc-shared/src/memory_diagnostics.rs [ported]: createMemorySampleWriteGate, memoryUsageToSampleFields, type MemorySample
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeProtocolNotification, zcodeProtocolNotifications

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-cleanup.ts

(a) 66 lines; ledger id 1048; Rust file crates/zc-bootstrap/src/zcode_protocol/runtime_cleanup.rs (skeleton)

(b) exports (kind name line):
- function cleanupProtocolRuntime 12

(c) leans on:
- apps/zcode-cli/packages/adapters/src/mcp/pool.ts -> crates/zc-adapters/src/mcp/pool.rs [ported]: type McpConnectionPool
- apps/zcode-cli/packages/adapters/src/mcp/telemetry.ts -> crates/zc-adapters/src/mcp/telemetry.rs [ported]: type McpTelemetryTracker
- apps/zcode-cli/packages/adapters/src/storage/session-store/sqlite-session-store.ts -> crates/zc-adapters/src/storage/session_store/sqlite_session_store.rs [ported]: type SqliteSessionStore
- apps/zcode-cli/packages/bootstrap/src/app/node-repl-browser-broker.ts -> crates/zc-bootstrap/src/app/node_repl_browser_broker.rs [ported]: type NodeReplBrowserBroker
- apps/zcode-cli/packages/bootstrap/src/app/session-store.ts -> crates/zc-bootstrap/src/app/session_store.rs [ported]: closeSessionStore
- apps/zcode-cli/packages/bootstrap/src/process-resource-sampler.ts -> crates/zc-bootstrap/src/process_resource_sampler.rs [skeleton]: type ZCodeProcessResourceSampler
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server.ts -> crates/zc-bootstrap/src/zcode_protocol/server.rs [skeleton]: type ZCodeProtocolAgentServer
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpPort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/protocol-runtime-shutdown.test.ts, 188, 6

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2
