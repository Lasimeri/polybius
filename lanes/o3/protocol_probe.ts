// Differential probe of packages/shared/src/zcode-protocol/index.ts: runs sample messages through
// the original zod schemas and prints accept/reject, the parsed output and the issues. The Rust
// tests in crates/zc-shared/src/zcode_protocol/index.rs pin these results.
// The reference build is byte-identical to ZCodium here and carries the workspace node_modules.
import * as p from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/zcode-protocol/index.ts";

type Case = [string, keyof typeof p, unknown];

const cases: Case[] = [
  ["request ok", "zcodeProtocolRequestSchema", { id: 1, method: "session/read", params: { a: 1 } }],
  ["request trimmed method empty", "zcodeProtocolRequestSchema", { id: "x", method: "  " }],
  ["request extra key", "zcodeProtocolRequestSchema", { id: 1, method: "m", extra: true }],
  ["request float id", "zcodeProtocolRequestSchema", { id: 1.5, method: "m" }],
  ["message response", "zcodeProtocolMessageSchema", { id: 2, result: null }],
  ["message error", "zcodeProtocolMessageSchema", { id: 2, error: { code: -32004, message: "gone" } }],
  ["message bad", "zcodeProtocolMessageSchema", { id: 2 }],
  ["mcp list default mode", "zcodeMcpListParamsSchema", { workspace: { path: "/w" } }],
  ["subscribe default", "zcodeSessionSubscribeParamsSchema", { sessionId: "s", deliveryKind: "desktop-continuous" }],
  ["subagents default", "zcodeSessionSubagentsParamsSchema", { sessionId: "s" }],
  ["fork default target", "zcodeSessionForkParamsSchema", { sessionId: "s" }],
  ["send exclusive", "zcodeSessionSendParamsSchema", { sessionId: "s", content: "hi", automationId: "a", offPeakTaskId: "o" }],
  ["send runType alone", "zcodeSessionSendParamsSchema", { sessionId: "s", content: "hi", offPeakRunType: "init" }],
  ["storage failed no code", "zcodeStorageStartupStateSchema", { schemaVersion: 1, attemptId: "a", sequence: 1, databaseId: "d", databaseKind: "session", phase: "failed", elapsedMs: 3 }],
  ["account access team", "zcodeAccountAccessSchema", { type: "zhipu-account", family: "zai", planKind: "team-coding-plan", productId: "p", organizationId: "o", projectId: "j" }],
  ["account access bad kind", "zcodeAccountAccessSchema", { type: "zhipu-account", family: "zai", planKind: "x" }],
  ["telemetry crash", "zcodeMcpTelemetryEventSchema", { arch: "x64", occurredAt: 1, platform: "linux", kind: "process_crash", mcpId: "custom:0123456789ab", mcpInstanceId: "i", mcpIsolation: "session", mcpSource: "custom", affectedSessionCount: 0, exitCode: null, signal: null, uptimeMs: 5 }],
  ["automation create pair", "zcodeAutomationCreateParamsSchema", { cronExpr: "* * * * *", prompt: "p", intervalUnit: "daily" }],
  ["automation update empty", "zcodeAutomationUpdateParamsSchema", { automationId: "a" }],
  ["automation update clear", "zcodeAutomationUpdateParamsSchema", { automationId: "a", maxRuns: null }],
  ["runtime prefs defaults", "zcodeSessionRuntimePreferencesResultSchema", { nativeSearchEnhancementsEnabled: true }],
  ["generate text neither", "zcodeWorkspaceGenerateTextParamsSchema", { workspace: { path: "/w" }, selection: { providerId: "p", modelId: "m" }, querySource: "q" }],
  ["resolve app tool both", "zcodeMcpUiResolveAppToolCallParamsSchema", { instance: {}, workspace: { path: "/w" }, sessionId: "s", pluginId: "p", serverName: "n", scopeId: "x", generation: 0, callId: "c" }],
  ["workflow get failure", "zcodeWorkflowsGetResultSchema", { ok: false, reason: "not_found" }],
  ["catalog default subagents", "zcodePluginReferenceCatalogEntrySchema", { pluginId: "p", name: "n", marketplace: "m", enabled: true, conflictingPluginIds: [], skillQualifiedNames: [], mcpServerNames: [] }],
  ["suggested ready untrusted", "zcodePluginsResolveSuggestedReferenceResultSchema", { stableId: "s", status: "ready", diagnostics: [] }],
  ["tool result display", "zcodeToolUpdatedEventPayloadSchema", { toolCallId: "t", kind: "result", result: { display: { kind: "bash_output", output: 1, truncated: false } }, duration: 1 }],
  ["mcp list default mode ok", "zcodeMcpListParamsSchema", { workspace: { workspacePath: "/w", workspaceKey: "k" } }],
  ["generate text neither ok", "zcodeWorkspaceGenerateTextParamsSchema", { workspace: { workspacePath: "/w", workspaceKey: "k" }, selection: { providerId: "p", modelId: "m" }, querySource: "q" }],
  ["relay metadata", "zcodeTopicResourceRelayMetadataSchema", { fileName: "f", mime: "m", bytes: 0, totalChunks: 1000, checksum: "sha256:" + "a".repeat(64) }],
];

for (const [name, key, input] of cases) {
  const schema = p[key] as { safeParse: (v: unknown) => { success: boolean; data?: unknown; error?: { issues: unknown } } };
  const result = schema.safeParse(input);
  if (result.success) {
    console.log(`${name}\tACCEPT\t${JSON.stringify(result.data)}`);
  } else {
    console.log(`${name}\tREJECT\t${JSON.stringify(result.error?.issues)}`);
  }
}
console.log(`methods\t${Object.keys(p.zcodeProtocolMethods).length}\tcontracts\t${Object.keys(p.zcodeProtocolSessionMethodContracts).length}`);
