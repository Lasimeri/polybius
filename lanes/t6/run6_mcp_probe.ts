// Run 6 probe of lane t6 (registerMcpTools): prints the values the Rust test pins.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";

const mcp = await import(`${ROOT}/mcp/index.ts`);
const reg = await import(`${ROOT}/tool/registry.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

const port = { callTool: async () => ({ content: [] }) };
const d = (extra: Record<string, unknown>) => ({
  serverName: "stand-in",
  toolName: "echo",
  description: "Tool echo.",
  inputSchema: { type: "object", properties: { text: { type: "string" } } },
  ...extra,
});
const cuaServer = "plugin:computer-use:computer-use";
const descriptors = [
  d({ serverName: cuaServer, toolName: "get_app_state" }),
  d({}),
  d({ toolName: "app_only", visibility: ["app"] }),
  d({ toolName: "kept", official: true }),
];
const run = (label: string, options: Record<string, unknown>) => {
  const registry = reg.createToolRegistry();
  const names = mcp.registerMcpTools(registry, port, descriptors, options);
  out(`${label} names`, names);
  for (const name of names) {
    const entry = registry.get(name);
    out(`${label} ${name}`, {
      aliases: entry.aliases ?? [],
      providerVisible: entry.metadata.providerVisible ?? null,
      group: entry.permissionCapabilityGroup ?? null,
      protection: entry.modelContentProtection ?? null,
      presentation: entry.metadata.mcpPresentation,
    });
  }
};
run("plain", {});
run("cua", {
  officialCuaServerNames: new Set([cuaServer]),
  disallowedTools: ["mcp__stand-in__echo"],
  pluginIdByServerName: new Map([["stand-in", "plug@1"]]),
});
run("allow", {
  officialCuaServerNames: new Set([cuaServer]),
  allowedTools: [`mcp__plugin_computer-use_computer-use__get_app_state`, "mcp__stand-in__kept"],
});
