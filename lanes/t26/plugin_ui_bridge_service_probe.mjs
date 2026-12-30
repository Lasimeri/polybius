// Rows of the original for plugin-ui-bridge/pluginUiBridgeService.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_ui_bridge_service_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_ui_bridge_service_probe.mjs record
//
// Every function that the service is given is a double that records its calls; the answers of a
// plugin's server pass the strict schemas of the original's protocol first. The console is caught
// while a case runs, and its lines are rows with the time, the process and the duration masked.
// A long text is { fill, count, then }: one character, how often, and what follows it. Tokens and
// hosts are invented. Nothing is started and nothing is asked for over a network.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./plugin_ui_bridge_service_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const load = (path) => import(new URL(path, packages).href);
const original = await load("services/src/plugin-ui-bridge/pluginUiBridgeService.ts");
const protocol = await load("shared/src/zcode-protocol/index.ts");
const { createPluginUiBridgeService, pickHtmlResource, pickHtmlContent, assertUiReadResourceSize } = original;

const rows = [{ kind: "meta", node: process.version, exports: Object.keys(original).sort(), doubles: "every dependency" }];

// Long texts.
const expand = (value) => {
  if (Array.isArray(value)) return value.map(expand);
  if (value === null || typeof value !== "object") return value;
  if (typeof value.fill === "string") return value.fill.repeat(value.count) + (value.then ?? "");
  return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, expand(member)]));
};
const shorten = (value) => {
  if (typeof value === "string" && value.length > 300) {
    if (value !== value[0].repeat(value.length)) throw new Error("a long text is not one character");
    return { fill: value[0], count: value.length };
  }
  if (Array.isArray(value)) return value.map(shorten);
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, shorten(member)]));
};
const failure = (error) => ({ name: error.name, ...(error.code === undefined ? {} : { code: error.code }), message: error.message });
const settle = async (work) => {
  try {
    const answer = await work();
    return answer === undefined ? { undefined: true } : { answer: shorten(answer) };
  } catch (error) {
    return { error: failure(error) };
  }
};
const logged = [];
const real = { log: console.log, warn: console.warn, error: console.error, debug: console.debug };
const mask = (arg) => {
  if (typeof arg === "string") return arg.replace(/^\[[^\]]*\]/, "[TIME]").replace(/\[pid:\d+\]/, "[pid:PID]");
  return arg !== null && typeof arg === "object" && "durationMs" in arg ? { ...arg, durationMs: `a ${typeof arg.durationMs}` } : arg;
};
const caught = async (work) => {
  logged.length = 0;
  for (const level of Object.keys(real)) console[level] = (...args) => void logged.push([level, ...args.map(mask)]);
  try {
    const answer = await work();
    return [answer, structuredClone(logged)];
  } finally {
    Object.assign(console, real);
  }
};

const instance = { runtimeId: "runtime", generation: 1, appIdentity: "a".repeat(64), token: "invented-token" };
const base = {
  workspacePath: "/work",
  sessionId: "session",
  pluginId: "plugin",
  serverName: "plugin:name:server",
  scopeId: "surface:one",
  resourceUri: "ui://name/page",
  ownerWebContentsId: 7,
};
const uri = base.resourceUri;
const page = (more = {}) => ({ uri, mimeType: "text/html", text: "<p></p>", ...more });
const fails = (message) => () => {
  throw new Error(message);
};
const readAnswer = (contents) => protocol.zcodeMcpReadResourceResultSchema.parse({ contents: expand(contents) });
const uiAnswer = (contents) => protocol.zcodeMcpUiReadResourceResultSchema.parse({ contents: expand(contents) });
const listAnswer = (answer) => protocol.zcodeMcpUiListResourcesResultSchema.parse(answer);
/** The doubles of a preparation; a `null` in `more` takes one away. */
const preparing = (calls, more = {}) => {
  let registered = 0;
  const doubles = {
    openInstance: async () => instance,
    readMcpResource: async () => readAnswer([page()]),
    registerSandbox: async (input) => ({
      instance: input.instance,
      sandboxId: `sandbox ${input.scopeId}`,
      initId: (registered += 1),
      shellUrl: "https://shell.test/",
      partition: "partition",
    }),
    closeInstance: async () => {},
    ...more,
  };
  return Object.fromEntries(
    Object.entries(doubles)
      .filter(([, double]) => double !== null)
      .map(([name, double]) => [
        name,
        async (given, ...rest) => {
          calls.push([name, shorten(structuredClone(given))]);
          return double(given, ...rest);
        },
      ]),
  );
};

// What each method does without its function.
const scope = { workspacePath: "/work", instance, sessionId: "session", pluginId: "plugin", serverName: "plugin:name:server" };
const given = {
  recycleInstance: ["recycleInstance", scope, true],
  validateInstance: ["validateInstance", scope, undefined],
  closeInstance: ["closeInstance", scope, undefined],
  callTool: ["callMcpToolForUi", { ...scope, toolName: "tool", callId: "call" }, { content: [] }],
  cancelToolCall: ["cancelMcpToolCallForUi", { ...scope, callId: "call" }, { cancelled: true }],
  readResource: ["readMcpResourceForUi", { ...scope, uri }, { contents: [] }],
  listResources: ["listMcpResourcesForUi", { ...scope, cursor: "next" }, { resources: [] }],
  listResourceTemplates: ["listMcpResourceTemplatesForUi", scope, { resourceTemplates: [] }],
  subscribeResource: ["subscribeMcpResourceForUi", { ...scope, scopeId: "surface:one", generation: 1, uri }, { dropped: true }],
  unsubscribeResource: ["unsubscribeMcpResourceForUi", { ...scope, scopeId: "surface:one", generation: 1, uri }, { dropped: true }],
  listSurfaces: ["listPluginUiSurfaces", { workspacePath: "/work" }, { surfaces: [] }],
};
for (const [method, [name, params, answer]] of Object.entries(given)) {
  const [without, quiet] = await caught(() => settle(() => createPluginUiBridgeService()[method](params)));
  rows.push({ kind: "absent", method, ...without, logs: quiet });
  const calls = [];
  const options = { signal: new AbortController().signal };
  const double = async (one, two) => {
    calls.push({ name, same: one === params, options: two === options });
    return answer;
  };
  const [result, logs] = await caught(() => settle(() => createPluginUiBridgeService({ [name]: double })[method](params, options)));
  const [failed, warned] = await caught(() => settle(() => createPluginUiBridgeService({ [name]: fails("the agent failed") })[method](params)));
  rows.push({ kind: "through", method, calls, ...result, failed: failed.error, logs: [...logs, ...warned] });
}
rows.push({ kind: "absent", method: "prepareSandbox", ...(await settle(() => createPluginUiBridgeService().prepareSandbox(base))), logs: [] });

// Which page is chosen.
const picks = {
  empty: [],
  one: [page()],
  "same-uri-first": [page({ uri: "ui://name/other", text: "other" }), page({ text: "mine" })],
  "other-uri": [{ uri: "ui://name/data", mimeType: "application/json", text: "{}" }, page({ uri: "ui://name/other", text: "other" })],
  "same-uri-not-html": [{ uri, mimeType: "application/json", text: "{}" }, page({ uri: "ui://name/other", text: "other" })],
  "no-html": [{ uri, mimeType: "application/json", text: "{}" }, { uri, text: "x" }],
  "no-mime": [{ uri, text: "x" }],
  "empty-mime": [page({ mimeType: "" })],
  "charset-alone": [page({ mimeType: "charset=utf-8" })],
  charset: [page({ mimeType: "Text/HTML ; Charset=UTF-8" })],
  profile: [page({ mimeType: "text/html; profile=mcp-app" })],
  "profile-charset": [page({ mimeType: "text/html;charset=utf-8;;PROFILE=MCP-APP;" })],
  "other-profile": [page({ mimeType: "text/html;profile=other" })],
  "quoted-profile": [page({ mimeType: 'text/html;profile="mcp-app"' })],
  "blank-a0": [page({ mimeType: "\u00a0text/html\ufeff" })],
  "blank-85": [page({ mimeType: "text/html\u0085" })],
  blob: [{ uri, mimeType: "text/html", blob: "AAEC" }],
  "blob-before-text": [{ uri, mimeType: "text/html", blob: "AAEC" }, page()],
  "text-and-blob": [page({ blob: "AAEC" })],
  "empty-text": [page({ text: "" })],
  "at-limit": [page({ text: { fill: "a", count: 16777216 } })],
  "above-limit": [page({ text: { fill: "a", count: 16777217 } })],
  "above-limit-bytes": [page({ text: { fill: "\u00e9", count: 8388609 } })],
  "meta-of-chosen": [page({ uri: "ui://name/other", _meta: { ui: { prefersBorder: false } } }), page({ _meta: { ui: { prefersBorder: true } } })],
  "meta-nothing": [page({ _meta: { other: 1 } })],
};
for (const [form, contents] of Object.entries(picks)) {
  rows.push({ kind: "pick", form, uri, contents, ...(await settle(() => pickHtmlResource(readAnswer(contents), uri))) });
}
rows.push({ kind: "pick-content", ...(await settle(() => pickHtmlContent(readAnswer([page()]), uri))) });

// The bound of what a page reads: 8388608 bytes.
const text = (value) => ({ uri, text: value });
const blob = (value) => ({ uri, blob: value });
const sizes = {
  empty: [],
  bare: [{ uri }],
  "text-at": [text({ fill: "a", count: 8388608 })],
  "text-above": [text({ fill: "a", count: 8388609 })],
  "text-bytes": [text({ fill: "\u00e9", count: 4194305 })],
  "blob-at": [blob({ fill: "A", count: 11184811 })],
  "blob-above": [blob({ fill: "A", count: 11184812 })],
  "blob-one-pad": [blob({ fill: "A", count: 11184811, then: "=" })],
  "blob-two-pads": [blob({ fill: "A", count: 11184812, then: "==" })],
  "blob-three-pads": [blob({ fill: "A", count: 11184812, then: "===" })],
  "blob-blanks": [blob({ fill: "A", count: 11184811, then: " \n\t\u00a0\ufeff" })],
  "blob-85": [blob({ fill: "A", count: 11184811, then: "\u0085\u0085" })],
  "blob-units": [blob({ fill: "\u00e9", count: 11184811 })],
  "blob-lone-pad": [text({ fill: "a", count: 8388609 }), blob("=")],
  "blob-only-blanks": [text({ fill: "a", count: 8388609 }), blob(" \n")],
  sum: [{ uri, text: { fill: "a", count: 8388608 }, blob: "AAEC" }],
};
for (const [form, contents] of Object.entries(sizes)) {
  rows.push({ kind: "size", form, uri, contents, ...(await settle(() => assertUiReadResourceSize(uiAnswer(contents), uri))) });
}
const tooLarge = [text({ fill: "a", count: 8388609 })];
rows.push({
  kind: "size-through",
  ...(await settle(() => createPluginUiBridgeService({ readMcpResourceForUi: async () => uiAnswer(tooLarge) }).readResource({ ...scope, uri }))),
});

// One preparation: the calls in their order, the answer, the lines of the log.
const csp = { connectDomains: ["https://tool.test"] };
const ui = { ui: { prefersBorder: true } };
const all = {
  ui: { csp: { connectDomains: ["https://page.test"] }, permissions: { camera: {} }, prefersBorder: true, showInline: true },
  "zcode/csp": { unsafeEval: true },
  "openai/widgetHeightHint": 400,
  "openai/widgetMinFrameHeight": 200,
};
const reads = (more) => ({ readMcpResource: async () => readAnswer([page(more)]) });
/** Pages of a list by their cursor: the first has none, the next ones "1", "2", ... */
const lists = (pages) => ({ listMcpResourcesForUi: async ({ cursor }) => listAnswer(pages(Number(cursor ?? 0))) });
const found = { resources: [{ uri: "ui://name/other" }, { uri, _meta: ui }] };
const preparations = {
  least: [{}, { closeInstance: null }],
  "declared-by-tool": [{ csp, prefersBorder: false }, {}],
  "empty-csp-of-tool": [{ csp: {} }, {}],
  "page-declares-all": [{ csp, prefersBorder: false }, reads({ _meta: all })],
  "page-declares-border": [{ csp, prefersBorder: false }, { ...reads({ _meta: ui }), ...lists(() => found) }],
  "page-declares-nothing": [{ csp }, { ...reads({ _meta: {} }), ...lists(() => found) }],
  "list-entry-without-meta": [{ csp }, lists((at) => (at === 0 ? { resources: [{ uri }], nextCursor: "1" } : found))],
  "list-third-page": [{}, lists((at) => (at === 2 ? found : { resources: [], nextCursor: String(at + 1) }))],
  "list-eighth-page": [{}, lists((at) => (at === 7 ? found : { resources: [], nextCursor: String(at + 1) }))],
  "list-ninth-page": [{}, lists((at) => (at === 8 ? found : { resources: [], nextCursor: String(at + 1) }))],
  "list-empty-cursor": [{}, lists(() => ({ resources: [], nextCursor: "" }))],
  "list-fails": [{ prefersBorder: true }, lists((at) => (at === 1 ? fails("the list failed")() : { resources: [], nextCursor: "1" }))],
  identity: [{ workspaceIdentity: "identity" }, lists(() => found)],
  "identity-empty": [{ workspaceIdentity: "" }, lists(() => found)],
  "empty-page": [{}, reads({ text: "" })],
  "no-register": [{}, { registerSandbox: null }],
  "no-read": [{}, { readMcpResource: null }],
  "open-fails": [{}, { openInstance: fails("the opening failed") }],
  "read-fails": [{}, { readMcpResource: fails("the reading failed") }],
  "read-fails-no-close": [{}, { readMcpResource: fails("the reading failed"), closeInstance: null }],
  "read-and-close-fail": [{}, { readMcpResource: fails("the reading failed"), closeInstance: fails("the closing failed") }],
  "no-page": [{}, { readMcpResource: async () => readAnswer([]) }],
  "register-fails": [{}, { registerSandbox: fails("the registration failed") }],
  "register-and-close-fail": [{}, { registerSandbox: fails("the registration failed"), closeInstance: fails("the closing failed") }],
};
for (const [form, [params, more]] of Object.entries(preparations)) {
  const calls = [];
  const [result, logs] = await caught(() => settle(() => createPluginUiBridgeService(preparing(calls, more)).prepareSandbox({ ...base, ...params })));
  rows.push({ kind: "prepare", form, params, calls, ...result, logs });
}

// Two preparations at once: the second is asked for while the first is held in `held`, which goes on
// when both have been asked for.
const turns = async () => {
  for (let at = 0; at < 20; at += 1) await Promise.resolve();
};
const held = {
  same: ["readMcpResource", {}, [instance, instance]],
  "same-while-registering": ["registerSandbox", {}, [instance, instance]],
  "other-scope-and-csp": ["readMcpResource", { scopeId: "surface:two", csp }, [instance, instance]],
  "other-uri": ["readMcpResource", { resourceUri: "ui://name/other" }, [instance, instance]],
  "other-token": ["readMcpResource", {}, [instance, { ...instance, token: "other-token" }]],
  "other-generation": ["readMcpResource", {}, [instance, { ...instance, generation: 2 }]],
  "other-runtime": ["readMcpResource", {}, [instance, { ...instance, runtimeId: "other" }]],
  "other-app-identity": ["readMcpResource", {}, [instance, { ...instance, appIdentity: "b".repeat(64) }]],
  "same-and-fails": ["readMcpResource", {}, [instance, instance], fails("the reading failed")],
};
for (const [form, [name, second, instances, end]] of Object.entries(held)) {
  const calls = [];
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  let opened = 0;
  const doubles = preparing(calls, { openInstance: async () => instances[(opened += 1) - 1] });
  const real = doubles[name];
  doubles[name] = async (one) => {
    const answer = real(one);
    await gate;
    return end ? end() : answer;
  };
  const [answers] = await caught(async () => {
    const service = createPluginUiBridgeService(doubles);
    const first = service.prepareSandbox(base);
    first.catch(() => {});
    await turns();
    const other = service.prepareSandbox({ ...base, ...second });
    other.catch(() => {});
    await turns();
    const before = calls.map(([called]) => called);
    release();
    const [one, two] = [await settle(() => first), await settle(() => other)];
    const same = one.answer !== undefined && two.answer !== undefined && (await first) === (await other);
    return { before, one, two, same };
  });
  rows.push({ kind: "together", form, second, instances, ...answers, called: calls.map(([called]) => called) });
}

// One after the other: nothing is kept, behind a success and behind a failure.
for (const [form, first] of Object.entries({ "after-success": null, "after-failure": "the reading failed" })) {
  const calls = [];
  let asked = 0;
  const readMcpResource = async () => {
    if ((asked += 1) === 1 && first) throw new Error(first);
    return readAnswer([page()]);
  };
  const [answers] = await caught(async () => {
    const service = createPluginUiBridgeService(preparing(calls, { readMcpResource }));
    return [await settle(() => service.prepareSandbox(base)), await settle(() => service.prepareSandbox(base))];
  });
  rows.push({ kind: "again", form, one: answers[0], two: answers[1], called: calls.map(([called]) => called) });
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const kinds = {};
for (const { kind } of rows) kinds[kind] = (kinds[kind] ?? 0) + 1;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}, ${JSON.stringify(kinds)}`;
if (process.argv[2] === "small") {
  const shown = ["callTool", "same-uri-first", "above-limit-bytes", "blob-lone-pad", "page-declares-border", "read-and-close-fail", "same", "after-failure"];
  console.log(lines.filter((line, at) => shown.includes(rows[at].form ?? rows[at].method)).join("\n"));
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
