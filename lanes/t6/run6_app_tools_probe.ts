// Run 6 probe of lane t6 (createMcpAppProvidedToolEntry): prints the values the Rust test pins.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";

const app = await import(`${ROOT}/mcp/app-tools.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

const base = {
  modelName: "app__srv__draw",
  serverName: "srv",
  pluginId: "plug",
  scopeId: "scope-1",
  generation: 1,
  toolName: "draw",
  inputSchema: { type: "object", properties: [] },
};
const never = async () => {
  throw new Error("never called");
};
for (const [label, extra] of [
  ["ro", { title: "Draw", description: "Draws.", readOnlyHint: true }],
  ["destructive", { title: "draw", destructiveHint: true }],
] as const) {
  const entry = app.createMcpAppProvidedToolEntry({ ...base, ...extra }, never);
  out(label, {
    description: entry.metadata.description,
    needsApproval: entry.metadata.needsApproval,
    riskLevel: entry.metadata.riskLevel,
    concurrentSafe: entry.metadata.concurrentSafe,
    timeoutMs: entry.metadata.timeoutMs,
    presentation: entry.metadata.mcpPresentation,
    inputSchema: entry.inputSchema,
    capability: entry.capability,
  });
}
