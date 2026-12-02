// Lane t4, BRIEF-4 part 2: pins core/src/runtime/methods/config.ts of the ORIGINAL. Its
// functions take the runtime as `this`; each is called here with a fake runtime that holds only
// the members the function reads, and every effect on it is printed: the config after
// updateConfig, needsPlanModeExitReminder, how often the context prefix was rebuilt
// (rebuildContextPrefix without a context builder reads messageHistory once: counted), getMode,
// getPlanEnabled, getActiveTurnInfo, getTools (with the original's own callees: the embedded
// search filter, the provider order, resolveToolSearchMode, projectToolModelContract; their
// answers are printed too, the Rust host gives them back), the tool cache, the child event fan
// out, the lazy context builder, the pending permission requests.
// No network, no file. Printout: lanes/t4/scratch/runtime-config-out/<stamp>.txt.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/runtime_config_probe.ts
import { appendFileSync, mkdirSync } from "node:fs";
import { PK, scratch } from "./guard.ts";

const C = await import(`${PK}/core/src/runtime/methods/config.ts`);
const E = await import(`${PK}/core/src/runtime/methods/embedded-search-branch.ts`);
const X = await import(`${PK}/core/src/tool/search/exposure.ts`);

const stamp = `${Date.now()}`;
const outDir = `${scratch}/runtime-config-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
let lines = 0;
const show = (value: unknown) =>
  JSON.stringify(value, (_k, v) => (v === undefined ? "<undefined>" : v)) ?? "<undefined>";
const out = (label: string, value: unknown) => {
  lines += 1;
  appendFileSync(outFile, `${label}\t${typeof value === "string" ? value : show(value)}\n`);
};
const attempt = (label: string, f: () => unknown) => {
  try {
    out(label, f());
  } catch (error) {
    out(label, `THROWS ${(error as Error).name}: ${(error as Error).message}`);
  }
};

// ---------- updateConfig ----------
type Patch = Record<string, unknown>;
const updateCases: Array<[string, Patch, Patch, boolean]> = [
  ["mode-edit", {}, { mode: "edit" }, false],
  ["plan-off-by-mode", { mode: "build", planEnabled: true }, { mode: "auto" }, false],
  ["plan-on", { mode: "build" }, { planEnabled: true }, false],
  ["legacy-plan-mode", { mode: "build" }, { mode: "plan" }, false],
  ["legacy-plan-config", { mode: "plan" }, { planEnabled: false }, false],
  ["unknown-mode", { mode: "guarded", planEnabled: true }, { mode: "bogus" }, false],
  ["plan-same", { mode: "edit", planEnabled: true }, { mode: "plan" }, false],
  ["language-idle", {}, { language: "fr" }, false],
  ["language-active", {}, { language: "fr" }, true],
  ["language-empty", { language: "de" }, { language: "" }, false],
  ["style-undefined", { outputStyle: { name: "x", prompt: "p" } }, { outputStyle: undefined }, false],
  ["style-set-active", {}, { outputStyle: { name: "x", prompt: "p", keepCodingInstructions: true } }, true],
  ["all", { mode: "yolo" }, { mode: "plan", planEnabled: false, language: "it", outputStyle: { name: "s", prompt: "q" } }, false],
  ["nothing", { mode: "edit", planEnabled: true }, {}, false],
  ["undefined-keys", { mode: "edit" }, { mode: undefined, planEnabled: undefined }, false],
];
for (const [name, config, patch, active] of updateCases) {
  let rebuilds = 0;
  const runtime: Record<string, unknown> = {
    config: { ...config },
    activeTurn: active ? { kind: "regular" } : undefined,
    contextBuilder: undefined,
    contextInitialized: false,
    messageHistory: { borrowReadOnlyRuntimeEntries: () => { rebuilds += 1; return []; } },
  };
  try {
    C.updateConfig.call(runtime, patch);
    out(`update\t${name}`, {
      config: runtime.config,
      keys: Object.keys(runtime.config as object),
      needsPlanModeExitReminder: "needsPlanModeExitReminder" in runtime ? runtime.needsPlanModeExitReminder : "<absent>",
      rebuilds,
    });
  } catch (error) {
    out(`update\t${name}`, `THROWS ${(error as Error).message}`);
  }
}

// ---------- getMode, getPlanEnabled ----------
for (const [name, config] of [
  ["empty", {}], ["plan", { mode: "plan" }], ["plan-false", { mode: "plan", planEnabled: false }],
  ["auto", { mode: "auto" }], ["plan-flag", { planEnabled: true }], ["bogus", { mode: "bogus" }],
] as Array<[string, Patch]>) {
  out(`mode\t${name}`, C.getMode.call({ config }));
  out(`plan-enabled\t${name}`, C.getPlanEnabled.call({ config }));
}

// ---------- getActiveTurnInfo ----------
out("active\tnone", C.getActiveTurnInfo.call({ activeTurn: undefined }) ?? "<undefined>");
out("active\twith-input", C.getActiveTurnInfo.call({ activeTurn: { kind: "regular", inputId: "in-1", pendingInputs: [1, 2, 3], steerable: true, turnId: "turn-1", other: 1 } }));
out("active\tno-input", C.getActiveTurnInfo.call({ activeTurn: { kind: "compact", pendingInputs: [], steerable: false, turnId: "turn-2" } }));

// ---------- getTools ----------
const names = ["Write", "mcp__x__y", "Glob", "ToolSearch", "Bash", "WebSearch", "DeferredToolCall", "Grep", "Read", "zeta_local", "Agent"];
const contracts = () => names.map((n) => ({ name: n, description: `d-${n}`, inputSchema: { type: "object" } }));
const entries: Record<string, unknown> = {
  Read: { resolveModelContract: (ctx: { model?: { id?: string } }) => ({ description: `Read for ${ctx.model?.id ?? "no model"}` }) },
  Bash: { resolveModelContract: () => ({ inputSchema: { type: "object", title: "bash" } }) },
  Write: { resolveModelContract: () => undefined },
};
const model = (id: string, web: boolean, toolCall: boolean, protocol?: boolean, defaultEnabled?: boolean) => ({
  id,
  properties: { supportsNativeWebSearch: web, supportsToolCall: toolCall },
  ...(protocol === undefined ? {} : { requestCapabilities: { toolSearch: { protocolSupported: protocol, defaultEnabled } } }),
});
const toolCases: Array<[string, Patch, ReturnType<typeof model> | undefined]> = [
  ["no-model", {}, undefined],
  ["plain-model", {}, model("m-plain", false, true)],
  ["web-auto-local", { toolSearch: { mode: "auto" } }, model("m-web", true, true)],
  ["auto-native", { toolSearch: { mode: "auto" } }, model("m-native", false, true, true, true)],
  ["auto-no-toolcall", { toolSearch: { mode: "auto" } }, model("m-none", false, false)],
  ["native-unsupported", { toolSearch: { mode: "native" } }, model("m-x", false, true)],
  ["local-no-toolcall", { toolSearch: { mode: "local" } }, model("m-y", false, false)],
  ["bash-disallowed", { toolDisallowlist: ["Bash"] }, model("m-plain", false, true)],
];
for (const [name, config, m] of toolCases) {
  const runtime = { cachedTools: null, config, registry: { toContracts: contracts, get: (n: string) => entries[n] } };
  out(`tools\t${name}\tembedded`, E.resolveRuntimeEmbeddedSearchEnabled(runtime));
  if (m) attempt(`tools\t${name}\tsearch-mode`, () => X.resolveToolSearchMode(m, (config.toolSearch as { mode?: string } | undefined)?.mode));
  attempt(`tools\t${name}\tresult`, () =>
    (C.getTools.call(runtime, m) as Array<{ name: string; description?: string; inputSchema?: unknown }>).map(
      (t) => `${t.name}|${t.description}|${JSON.stringify(t.inputSchema)}`,
    ));
}
{
  // The cache: filled once from the registry (without a model), then reused per model until
  // invalidateToolCache.
  let calls = 0;
  const runtime: Record<string, unknown> = {
    cachedTools: null,
    config: {},
    registry: { toContracts: () => { calls += 1; return calls === 1 ? contracts() : [{ name: "Late", description: "d-Late" }]; }, get: () => undefined },
  };
  out("cache\tfirst", (C.getTools.call(runtime, model("m-web", true, true)) as Array<{ name: string }>).map((t) => t.name));
  out("cache\tsecond", (C.getTools.call(runtime, undefined) as Array<{ name: string }>).map((t) => t.name));
  C.invalidateToolCache.call(runtime);
  out("cache\tinvalidated", runtime.cachedTools);
  out("cache\tthird", (C.getTools.call(runtime, undefined) as Array<{ name: string }>).map((t) => t.name));
  out("cache\tregistry-calls", calls);
}

// ---------- notifyExternalChildSessionEvent ----------
for (const [name, traceContext, origin, event] of [
  ["root-trace", undefined, undefined, { type: "AssistantMessageDelta", payload: {} }],
  ["own-trace", { traceId: "t-own", sessionId: "ignored" }, undefined, { type: "AssistantMessageDelta", payload: {} }],
  ["origin-not-interaction", undefined, { agentId: "ag-1", childSessionId: "sess_child" }, { type: "AssistantMessageDelta", payload: { toolCallId: "c1" } }],
  ["origin-interaction-name", undefined, { agentId: "ag-1", childSessionId: "sess_child" }, { type: "PermissionRequested", payload: { toolCallId: "c1", toolName: "Bash" } }],
  ["origin-interaction", { traceId: "t-own" }, { agentId: "ag-1", childSessionId: "sess_child" }, { type: "permission_requested", payload: { toolCallId: "c1", toolName: "Bash" } }],
  ["origin-interaction-no-call", undefined, { agentId: "ag-1", childSessionId: "sess_child" }, { type: "permission_requested", payload: {} }],
] as Array<[string, Patch | undefined, Patch | undefined, { type: string; payload: Patch }]>) {
  const calls: unknown[] = [];
  const runtime = {
    rootTraceContext: { traceId: "t-root" },
    sessionId: "sess_parent",
    notifyEventSinks: async (e: { type: string; payload: Patch }, ctx: unknown) => { calls.push({ type: e.type, toolCallId: e.payload?.toolCallId ?? "<none>", ctx }); },
    appendEvent: () => { calls.push("APPEND"); },
  };
  try {
    await C.notifyExternalChildSessionEvent.call(runtime, {
      childSessionId: "sess_child", event,
      ...(traceContext ? { traceContext } : {}),
      ...(origin ? { interactionOrigin: origin } : {}),
    });
    out(`notify\t${name}`, calls);
  } catch (error) {
    out(`notify\t${name}`, `THROWS ${(error as Error).message}`);
  }
}

// ---------- getContextBuilder ----------
{
  const created: unknown[] = [];
  const runtime: Record<string, unknown> = {
    contextBuilder: undefined,
    workingDirectory: "/w",
    createConfigOnlyContextSnapshot: (wd: string) => ({ snapshotOf: wd }),
    createContextBuilderFromSnapshot: (snapshot: unknown, memoryRoot: unknown, options: unknown) => {
      created.push({ snapshot, memoryRoot: memoryRoot ?? "<undefined>", options });
      return { builder: created.length };
    },
  };
  out("context\tfirst", C.getContextBuilder.call(runtime));
  out("context\tsecond", C.getContextBuilder.call(runtime));
  out("context\tcreated", created);
  runtime.contextBuilder = { builder: "existing" };
  out("context\texisting", C.getContextBuilder.call(runtime));
}

// ---------- getPendingPermissionRequests ----------
attempt("pending\tno-broker", () => C.getPendingPermissionRequests.call({ permissionBroker: undefined }));
attempt("pending\tplain-broker", () => C.getPendingPermissionRequests.call({ permissionBroker: { request: () => undefined } }));
attempt("pending\tinspectable", () => C.getPendingPermissionRequests.call({ permissionBroker: { listPendingRequests: () => [{ requestId: "r1" }, { requestId: "r2" }] } }));
attempt("pending\tnot-a-function", () => C.getPendingPermissionRequests.call({ permissionBroker: { listPendingRequests: [1] } }));

console.log(`${lines} lines\t${outFile}`);
process.exit(0);
