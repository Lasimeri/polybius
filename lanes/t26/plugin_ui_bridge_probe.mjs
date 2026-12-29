// Rows of the original for plugin-ui-bridge/contract.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_ui_bridge_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_ui_bridge_probe.mjs record
//
// A `result` row is an answer of the original's own service over a double of the agent. Before the
// double gives an answer, the strict schema that the original's protocol has for it reads it. The
// row names the method and the method of the double that was called. Nothing is started and nothing
// is asked for over a network.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./plugin_ui_bridge_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const load = (path) => import(new URL(path, packages).href);
const contract = await load("services/src/plugin-ui-bridge/contract.ts");
const { createPluginUiBridgeService } = await load("services/src/plugin-ui-bridge/pluginUiBridgeService.ts");
const protocol = await load("shared/src/zcode-protocol/index.ts");

const rows = [{ kind: "meta", node: process.version }];
const name = "IPluginUiBridgeService";
rows.push({ kind: "descriptor", name, values: Object.keys(contract), descriptor: contract[name] });

const scope = {
  workspacePath: "/work",
  workspaceIdentity: "identity",
  instance: { runtimeId: "runtime", generation: 1, appIdentity: "a".repeat(64), token: "invented" },
  sessionId: "session",
  pluginId: "plugin",
  serverName: "plugin:name:server",
};
const methods = {
  callTool: ["callMcpToolForUi", protocol.zcodeMcpUiCallToolResultSchema, { ...scope, toolName: "tool", callId: "call" }],
  cancelToolCall: ["cancelMcpToolCallForUi", protocol.zcodeMcpUiCancelCallResultSchema, { ...scope, callId: "call" }],
  readResource: ["readMcpResourceForUi", protocol.zcodeMcpUiReadResourceResultSchema, { ...scope, uri: "ui://name/page" }],
  listResources: ["listMcpResourcesForUi", protocol.zcodeMcpUiListResourcesResultSchema, scope],
  listResourceTemplates: ["listMcpResourceTemplatesForUi", protocol.zcodeMcpUiListResourceTemplatesResultSchema, scope],
};
const answers = {
  callTool: [
    ["least", { content: [] }],
    ["full", { content: [{ type: "text", text: "one", more: { deep: [1, null] } }, {}], structuredContent: { value: 1.5 }, isError: false, _meta: { key: true } }],
    ["structured-null", { content: [], structuredContent: null }],
    ["structured-text", { content: [], structuredContent: "text", isError: true }],
  ],
  cancelToolCall: [
    ["cancelled", { cancelled: true }],
    ["not-cancelled", { cancelled: false }],
  ],
  readResource: [
    ["least", { contents: [] }],
    ["full", { contents: [{ uri: "ui://name/page", mimeType: "text/html", text: "<p></p>" }, { uri: "ui://name/image", blob: "AAEC" }, { uri: "ui://name/bare" }] }],
  ],
  listResources: [
    ["least", { resources: [] }],
    ["full", { resources: [{ uri: "ui://name/page", name: "page", title: "Page", description: "A page", mimeType: "text/html", _meta: { ui: {} } }, { uri: "ui://name/bare" }], nextCursor: "next" }],
  ],
  listResourceTemplates: [
    ["least", { resourceTemplates: [] }],
    ["full", { resourceTemplates: [{ uriTemplate: "ui://name/{id}", name: "item", title: "Item", description: "An item", mimeType: "text/html" }, { uriTemplate: "ui://name/{bare}" }], nextCursor: "next" }],
  ],
};
for (const [method, [asked, schema, params]] of Object.entries(methods)) {
  for (const [form, answer] of answers[method]) {
    const calls = [];
    const service = createPluginUiBridgeService({
      [asked]: async (given) => {
        calls.push(given === params ? asked : "other parameters");
        return schema.parse(answer);
      },
    });
    rows.push({ kind: "result", method, form, result: await service[method](params), calls });
  }
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  console.log(lines.filter((line) => line.includes('"descriptor"') || line.includes('"form":"full"') || line.includes("null")).join("\n"));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
