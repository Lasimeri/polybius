// Lane t8, fourth brief step 1: tool/search description, local-projection, exposure.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const D = await import(`${R}/core/src/tool/search/description.ts`);
const L = await import(`${R}/core/src/tool/search/local-projection.ts`);
const E = await import(`${R}/core/src/tool/search/exposure.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

out("native", D.NATIVE_TOOL_SEARCH_DESCRIPTION);
out("local", D.LOCAL_TOOL_SEARCH_DESCRIPTION);
out("lengths", [D.NATIVE_TOOL_SEARCH_DESCRIPTION.length, D.LOCAL_TOOL_SEARCH_DESCRIPTION.length]);

const render = L.createLocalToolDefinitionRenderer();
const t = { name: "Grep", description: "find", inputSchema: { type: "object", properties: { q: { type: "string" } } } };
out("render", render(t));
out("render_nodesc", render({ name: "X", inputSchema: { type: "object" } }));
out("loaded1", L.localToolsLoadedReminder(["A"]));
out("loaded2", L.localToolsLoadedReminder(["A", "B"]));
out("already", L.localToolsAlreadyLoadedReminder(["A", "B"]));

const model = (protocolSupported: boolean | undefined, defaultEnabled: boolean, supportsToolCall: boolean) => ({
  requestCapabilities: protocolSupported === undefined ? undefined : { toolSearch: { protocolSupported, defaultEnabled } },
  properties: { supportsToolCall },
});
const tryMode = (m: unknown, mode: unknown) => {
  try {
    return E.resolveToolSearchMode(m, mode);
  } catch (error) {
    return `ERR:${(error as Error).message}`;
  }
};
for (const [ps, de, tc] of [[undefined, false, false], [undefined, false, true], [true, true, true], [true, false, true], [true, false, false]] as const)
  for (const mode of [undefined, "off", "native", "auto", "local"])
    out(`mode_${ps}_${de}_${tc}_${mode}`, tryMode(model(ps, de, tc), mode));

const schema = { type: "object" };
const tools = [
  { name: "Read", description: "read", inputSchema: schema },
  { name: "ToolSearch", description: "search", inputSchema: schema },
  { name: "DeferredToolCall", description: "call", inputSchema: schema },
  { name: "mcp__s__t", description: "mcp tool", inputSchema: schema, deferLoading: false },
  { name: "Todo", description: "todo", inputSchema: schema },
  { name: "Always", description: "always", inputSchema: schema },
];
const meta: Record<string, unknown> = {
  mcp__s__t: { mcpPresentation: { serverName: "s", toolName: "t" } },
  Todo: { shouldDefer: true, searchHint: "tasks" },
  Always: { shouldDefer: true, alwaysLoad: true },
};
const registry = { get: (name: string) => (name in meta ? { metadata: meta[name], aliases: name === "Todo" ? ["T"] : undefined } : undefined) };
const entries = [
  { kind: "message", message: { role: "assistant", content: "x" } },
  {
    kind: "message",
    message: {
      role: "tool",
      toolCallId: "c1",
      toolName: "ToolSearch",
      content: [{ type: "tool_reference", toolName: "Todo" }],
    },
  },
];
const show = (label: string, r: any) =>
  out(label, {
    tools: r.tools.map((x: any) => [x.name, x.deferLoading ?? null, x.description]),
    loaded: [...r.loadedToolCallIds].sort(),
    entries: r.entries,
    enabled: r.enabled,
    mode: r.context.mode,
    discovered: [...r.context.discovered].sort(),
    catalog: r.context.catalog,
    reason: r.reason,
  });
for (const mode of ["off", "native", "local", "auto"])
  show(`exp_${mode}`, E.buildToolExposure({ model: model(true, true, true), mode, tools, registry, entries }));
show("exp_nodeferred", E.buildToolExposure({ model: model(true, true, true), mode: "native", tools: tools.slice(0, 3), registry, entries }));
show("exp_nocontrol", E.buildToolExposure({ model: model(true, true, true), mode: "local", tools: tools.filter((x) => x.name !== "DeferredToolCall"), registry, entries }));
const ann = (added: string[], removed: string[], readded: string[] = []) => ({
  kind: "attachment",
  content: "a",
  metadata: { source: "tool_search_announcement", toolSearchAnnouncement: { addedNames: added, removedNames: removed, readdedNames: readded } },
});
const m = model(true, true, true);
const A = (label: string, input: any, compact?: Set<string>) => out(label, E.buildToolSearchAnnouncement(input, compact) ?? null);
A("ann_off", { model: m, mode: "off", tools, registry, entries: [] });
A("ann_native_first", { model: m, mode: "native", tools, registry, entries: [] });
A("ann_local_first", { model: m, mode: "local", tools, registry, entries: [] });
A("ann_nothing_new", { model: m, mode: "native", tools, registry, entries: [ann(["Todo", "mcp__s__t"], [])] });
A("ann_removed", { model: m, mode: "native", tools, registry, entries: [ann(["Todo", "mcp__s__t", "Gone", "mcp__z__q"], [])] });
A("ann_readded", { model: m, mode: "native", tools, registry, entries: [ann(["Todo", "mcp__s__t"], []), ann([], ["Todo"])] });
A("ann_readded_marker", { model: m, mode: "native", tools, registry, entries: [ann(["Todo", "mcp__s__t"], [], ["Todo"]), ann([], ["Todo"])] });
const many = Array.from({ length: 31 }, (_, i) => `mcp__srv${i % 3}__tool${i}`).concat(["Zeta", "alpha", "Alpha", "_x", "beta2", "beta10", "mcp__a"]);
A("ann_many_removed", { model: m, mode: "native", tools, registry, entries: [ann(["Todo", "mcp__s__t", ...many], [])] });
A("ann_compact_local", { model: m, mode: "local", tools, registry, entries: [{ kind: "attachment", content: "b", metadata: { source: "real_user", compactBoundary: { boundaryId: "b", preCompactDiscoveredTools: ["Todo"] } } }] });
A("ann_compact_arg_local", { model: m, mode: "local", tools, registry, entries: [] }, new Set(["mcp__s__t"]));
show("exp_noregistry", E.buildToolExposure({ model: model(true, true, true), mode: "native", tools, entries }));
