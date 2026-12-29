// Lane t23 run 56, the fourteenth step: lines 835 to 894 of the ORIGINAL's bootstrap/src/app/create-app.ts
// (the workflow facade, the session facade, the close). The compiled file is loaded with two marks: before
// `const workflowFacade` and after `const closeSession`. Between them the lines are the original's own; the
// two builders are told their arguments and then called as they are. The runtime is the original's own and
// tells three of its methods, which run. ONE PLANTED DOUBLE: an owned browser broker is put into the
// original's variable right before the range, because a real one needs a plugin's server. An owned MCP
// port comes from the host's `mcpPortFactory`; an owned execution port and an owned store are the
// original's own, and their close is told and then runs. No model, no turn, no server, no program.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_facades_probe.mjs [case]
// With the name of a case it prints that row's fields and writes no record.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
// One JSON object per case:
//   { case, owned, options, fails, hangs, callers, node, workflow, session, locales, events }
//   owned:    which of execution, mcp, broker, store the app owns; the others are given by the host.
//   options:  further options of the host. fails, hangs: the resource whose close refuses, or never ends.
//   callers:  how many callers ask the close at the same time; one more asks after the answer.
//   workflow, session: the arguments of the two builders by name, sorted. "the X" is an object or a function
//             first met under the name X, so one label in both is one and the same value.
//   locales:  [asked, answer] of resolveUiLocale.
//   events:   in their order: [method of the runtime, its arguments], ["begins", resource], ["ends", resource],
//             ["warn", message, context], ["answered", caller]. A double of execution, mcp and broker
//             ends after 3, 2 and 1 rounds of the event loop, so that the first to begin is the last to end.
// SCRATCH is the folder of the case. ASCII. The probe deletes nothing.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv[2];
const SCRATCH = `${TEMPORARY}/app-facades-${only ? "small" : "1"}`;
const OUT = fileURLToPath(new URL("./app_facades_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (!process.env.HOME.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");

const once = (text, part) => {
  const parts = text.split(part);
  if (parts.length !== 2) throw new Error(`${part.trim()} stands ${parts.length - 1} times`);
  return parts;
};
await import("./node_ts_hooks.mjs");
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    const first = "        const workflowFacade = ";
    const last = "        const closeSession = sessionFacade.close;\n";
    const [before, rest] = once(source, first);
    const [range, after] = once(rest, last);
    let told = once(range, "createWorkflowFacade(").join("globalThis.FACADE(\"workflow\", createWorkflowFacade, ");
    told = once(told, "createSessionFacade(").join("globalThis.FACADE(\"session\", createSessionFacade, ");
    return {
      format: "module", shortCircuit: true,
      source: `${before}        ownedNodeReplBrowserBroker = globalThis.BROKER(ownedNodeReplBrowserBroker);\n${first}${told}${last}        if (await globalThis.AFTER(closeSession)) return {};\n${after}`,
    };
  },
});
const { createZCodeApp } = await import(`${BUILD}/apps/zcode-cli/packages/bootstrap/dist/app/create-app.js`);
const PROVIDER = `${BUILD}/packages/provider/dist`;
const schema = await import(`${PROVIDER}/config/schema.js`);
const { ProviderConfigResolver } = await import(`${PROVIDER}/resolver.js`);
const { ProviderRegistry } = await import(`${PROVIDER}/registry.js`);
globalThis.fetch = () => { throw new Error("no network"); };
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const ALL = ["execution", "mcp", "broker", "store"];
const ROUNDS = { execution: 3, mcp: 2, broker: 1, store: 1 };
const cases = {
  "all-given": {},
  "all-owned": { owned: ALL },
  "owned-execution": { owned: ["execution"] },
  "owned-mcp": { owned: ["mcp"] },
  "owned-broker": { owned: ["broker"] },
  "owned-store": { owned: ["store"] },
  "given-execution": { owned: ["mcp", "broker", "store"] },
  "given-mcp": { owned: ["execution", "broker", "store"] },
  "given-broker": { owned: ["execution", "mcp", "store"] },
  "given-store": { owned: ["execution", "mcp", "broker"] },
  "two-callers": { owned: ALL, callers: 2 },
  "execution-fails": { owned: ALL, fails: "execution" },
  "mcp-fails": { owned: ALL, fails: "mcp" },
  "broker-fails": { owned: ALL, fails: "broker" },
  "store-fails": { owned: ALL, fails: "store" },
  "mcp-never-ends": { owned: ALL, hangs: "mcp" },
  "a-default-selection": { options: { configuredDefaultModelSelection: { providerId: "personal:a", modelId: "m1" } } },
  "detected-zh": { options: { uiDetectedLocale: "zh-CN" } },
  "detected-nothing": { options: { uiDetectedLocale: null } },
};

const json = (value) => JSON.stringify(value);
const round = () => new Promise((resolve) => { setImmediate(resolve); });
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const [name, asked] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const { owned = [], options = { uiDetectedLocale: "en-US" }, fails = null, hangs = null, callers = 1 } = asked;
  const place = join(SCRATCH, name);
  for (const [path, text] of Object.entries({ "entry/main.js": "", "user/config.json": json({ storage: { dir: join(place, "store") } }) })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), text);
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const row = { case: name, owned, options, fails, hangs, callers, node: process.version, workflow: {}, session: {}, locales: [], events: [] };
  let events = null;
  const refuse = (resource) => {
    if (fails === resource) throw new Error(`${resource} refuses to close`);
  };
  // The original's store closes without a promise, and the facade awaits none: so does the double.
  const close = (resource, real) => (resource === "store" ? () => {
    events.push(["begins", resource]);
    real?.();
    events.push(["ends", resource]);
    refuse(resource);
  } : async () => {
    events.push(["begins", resource]);
    if (hangs === resource) return await new Promise(() => {});
    for (let count = 0; count < ROUNDS[resource]; count += 1) await round();
    await real?.();
    events.push(["ends", resource]);
    refuse(resource);
  });
  const names = new Map();
  const double = (resource, more = {}) => {
    const port = { ...more, close: close(resource) };
    names.set(port, `${owned.includes(resource) ? "the owned" : "the given"} ${resource}`);
    return port;
  };
  const note = (level) => (message, context) => { events?.push([level, message, context ?? null]); };
  const logger = { debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"), child: () => logger };
  const loggerFactory = { createLogger: () => logger };
  names.set(logger, "the logger").set(loggerFactory, "the loggerFactory");
  const mcp = double("mcp", { status: async () => [], listTools: async () => [] });
  globalThis.BROKER = (own) => {
    if (own !== undefined) throw new Error("the app owns a broker already");
    return owned.includes("broker") ? double("broker") : undefined;
  };
  globalThis.FACADE = (kind, original, deps) => {
    for (const key of Object.keys(deps).sort()) {
      const value = deps[key];
      const plain = value === null || (typeof value !== "object" && typeof value !== "function");
      if (!plain && kind === "session" && key === "executionPort" && owned.includes("execution")) names.set(value, "the owned execution");
      if (!plain && key === "sessionStore" && owned.includes("store")) names.set(value, "the owned store");
      if (!plain && !names.has(value)) names.set(value, `the ${key}`);
      const whole = key === "traceContext" || key === "configuredDefaultModelSelection";
      row[kind][key] = value === undefined ? "undefined" : plain || whole ? value : names.get(value);
    }
    if (kind === "session") {
      for (const [key, resource] of [["executionPort", "execution"], ["sessionStore", "store"]]) {
        if (owned.includes(resource)) deps[key].close = close(resource, deps[key].close.bind(deps[key]));
      }
      for (const method of ["beginShutdown", "drainMemoryExtractions", "closeBrowserSession"]) {
        const real = deps.runtime[method].bind(deps.runtime);
        deps.runtime[method] = (...given) => { events?.push([method, given]); return real(...given); };
      }
      for (const locale of ["en-US", "zh-CN", "fa-IR", "auto"]) row.locales.push([locale, deps.resolveUiLocale(locale)]);
    }
    return original(deps);
  };
  let reached = false;
  globalThis.AFTER = async (closeSession) => {
    events = row.events;
    const ask = async (caller) => {
      try {
        const answer = await closeSession();
        events.push(["answered", caller, answer ?? null]);
      } catch (error) {
        events.push(["refused", caller, error.message]);
      }
    };
    await Promise.all(Array.from({ length: callers }, (_, caller) => ask(caller + 1)));
    await ask("later");
    for (let count = 0; count < 5; count += 1) await round();
    events = null;
    return (reached = true);
  };
  const given = (resource, member, port) => (owned.includes(resource) ? {} : { [member]: port });
  await createZCodeApp({
    sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, providerRegistry, loggerFactory,
    userConfigPath: join(place, "user/config.json"), runtimeConfig: { workingDirectory: "/w/Project One" },
    ...Object.fromEntries(["inputHistoryStore", "artifactStore", "imageProcessorPort", "sessionMailboxPort", "pdfDocumentPort", "fileSystemPort", "httpClientPort"].map((member) => [member, {}])),
    ...(owned.includes("mcp") ? { mcpPortFactory: () => mcp } : { mcpPort: mcp }),
    ...given("execution", "executionPort", double("execution")),
    ...given("broker", "nodeReplBrowserBroker", double("broker")),
    ...given("store", "sessionStore", double("store")),
    ...options,
  });
  if (!reached) throw new Error(`${name}: the range was not reached`);
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const text = json(row).replaceAll(place, "SCRATCH").replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
  if (/\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine`);
  LOG.push(text);
}
if (only) {
  const { workflow, session, locales, events } = JSON.parse(LOG[0]);
  console.log("workflow", json(workflow).slice(0, 1500));
  console.log("session", json(session).slice(0, 1800));
  console.log("locales", json(locales));
  for (const event of events) console.log(json(event).slice(0, 300));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
