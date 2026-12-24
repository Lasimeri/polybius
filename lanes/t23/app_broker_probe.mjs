// Lane t23 run 31, part C2: lines 279 to 303 of the ORIGINAL's bootstrap/src/app/create-app.ts: the
// browser broker of the `js` tool in createZCodeApp, and lines 1290 to 1298, where a failed start
// closes it. The compiled file is loaded as it is but for two marks: a call before
// `const browserControlPort` and one before the startup mark that follows the range.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_broker_probe.mjs [case]
// With the name of a case it prints that row and writes nothing. The record is taken once, under
// real node, because a row holds the socket and the engine's error of a socket that cannot be bound.
// One JSON object per case:
//   { case, files, options, port, given, temporary, fails, node, browserUse, before, after, broker,
//     events, ... }
//   files:     path -> text below SCRATCH. The session store is handed in and has no method.
//   port:      whether the options hold a browser control port; its list answers one browser.
//   given:     whether the options hold a broker of their own (it counts the calls of its close).
//   temporary: the system's temporary directory: "there"; "missing": it does not exist; "a file": it is
//              a file; "taken": it is there and a file has the very name of the socket (randomUUID of
//              node:crypto answers a fixed id in that case).
//   fails:     the start fails right after the range, with the error "the start fails here".
//   before, after: { configured, runtime }: the two sets of servers; SOCKET and TOKEN stand for the
//              broker in use. after.runtimeMembers: the names of the members of runtimeConfig.mcp.
//   broker:    "given", "owned" or null.
//   events:    from the first mark on: ["clock"], [level, message, error message or null, context].
//   exchange:  what an owned broker answers to a list request.
//   closed:    of a start that fails: { givenCloses, socketAtTheLog, socketAfter, unhandled } (null: no such one);
//              socketAtTheLog: whether the socket's file is there when the error line is written;
//              unhandled: the messages of the promises that nobody caught.
// ASCII. The probe deletes nothing: raise RUN to record again.
import fs from "node:fs";
import crypto from "node:crypto";
import { registerHooks, syncBuiltinESMExports } from "node:module";
import { createConnection } from "node:net";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TARGET = "/path/to/polybius-dev/target/t23";
const TEMPORARY = `${TARGET}/probe-scratch`;
const only = process.argv[2];
const RUN = only ? `small-${Date.now()}` : "1";
const SCRATCH = `${TEMPORARY}/app-broker-${RUN}`;
const OUT = fileURLToPath(new URL("./app_broker_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (fs.existsSync(SCRATCH) || (!only && fs.existsSync(OUT))) throw new Error("the record exists: raise RUN");

await import("./node_ts_hooks.mjs");
let marks = 0;
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const first = "        const browserControlPort = options.browserControlPort;\n";
    const last = '        startupTimer.mark("ZCode runtime configuration resolved"';
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    marks = source.split(first).length + source.split(last).length - 2;
    const locals = "{ configuredMcpServers, runtimeConfig, pluginRuntimeFeatures, nodeReplBrowserBroker, ownedNodeReplBrowserBroker }";
    return {
      format: "module", shortCircuit: true,
      source: source.replace(first, () => `globalThis.BEFORE(${locals});\n${first}`)
        .replace(last, () => `if (globalThis.AFTER(${locals})) return {};\n${last}`),
    };
  },
});
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
if (marks !== 2) throw new Error(`the marks were found ${marks} times`);
const schema = await import(`${BUILD}/packages/provider/dist/config/schema.js`);
const { ProviderConfigResolver } = await import(`${BUILD}/packages/provider/dist/resolver.js`);
const { ProviderRegistry } = await import(`${BUILD}/packages/provider/dist/registry.js`);
globalThis.fetch = () => { throw new Error("no network"); };
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const json = (value) => JSON.stringify(value);
const copy = (value) => JSON.parse(json(value));
const below = (directory, files) => Object.fromEntries(Object.entries(files).map(([path, text]) => [`${directory}/${path}`, text]));
const plugin = (dir, name, version, paths) =>
  below(dir, { ".zcode-plugin/plugin.json": json({ name, version }), ...Object.fromEntries(paths.map((path) => [path, path.endsWith("SKILL.md") ? "---\nname: s\ndescription: d\n---\nbody" : "{}"])) });
const browser = plugin("entry/packages/browser-use-plugin", "browser-use", "0.5.1", [
  "docs/api.json", "docs/documents.json", "docs/overview.md", "docs/recording.md", "docs/workflow.md",
  "scripts/browser-client.mjs", "skills/control-browser/SKILL.md", "skills/web-gui-tester/SKILL.md",
]);
const computer = plugin("entry/packages/zcode-cua-plugin", "computer-use", "0.6.5", [
  "docs/computer-use.md", "scripts/computer-use-client.mjs", "skills/computer-use/SKILL.md",
]);
const host = plugin("entry/packages/node-repl-host", "node-repl-host", "0.6.1", ["dist/mcp/server.js"]);
const config = (enabled, servers) => ({
  "user/config.json": json({
    storage: { dir: "SCRATCH/store" },
    plugins: { enabledPlugins: Object.fromEntries(["browser-use", "computer-use"].map((name) => [`${name}@zcode-plugins-official`, enabled.includes(name)])) },
    ...(servers ? { mcp: { servers } } : {}),
  }),
});
const own = { type: "stdio", command: "own", args: ["a"], env: { OWN: "1" } };
const retired = { type: "stdio", command: "old" };
const remote = { type: "http", url: "http://127.0.0.1:9/mcp" };
const both = { ...browser, ...host };
const BROWSER = ["browser-use"];
const cases = {
  "owned": { files: { ...both, ...config(BROWSER) } },
  "owned-beside-other-servers": { files: { ...both, ...config(BROWSER, { other: own, "computer-use": retired, far: remote, node_repl: own }) } },
  "owned-with-the-servers-of-the-options": { files: { ...both, ...config(BROWSER, { other: own }) }, options: { runtimeConfig: { mcp: { servers: { asked: own } } } } },
  "owned-for-a-server-of-the-user": { files: { ...browser, ...config(BROWSER, { node_repl: own }) } },
  "owned-over-old-variables": { files: { ...browser, ...config(BROWSER, { node_repl: { ...own, env: { ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET: "old", OWN: "1" } } }) } },
  "owned-for-both-plugins": { files: { ...both, ...computer, ...config(["browser-use", "computer-use"]) } },
  "owned-in-a-missing-directory": { files: { ...both, ...config(BROWSER) }, temporary: "missing" },
  "owned-below-a-file": { files: { ...both, ...config(BROWSER) }, temporary: "a file" },
  "owned-over-a-taken-path": { files: { ...both, ...config(BROWSER) }, temporary: "taken" },
  "given": { files: { ...both, ...config(BROWSER) }, given: true },
  "no-port": { files: { ...both, ...config(BROWSER) }, port: false },
  "no-port-and-a-given-broker": { files: { ...both, ...config(BROWSER) }, port: false, given: true },
  "no-browser-but-a-server-of-the-user": { files: config([], { node_repl: own }) },
  "no-browser-but-the-computer": { files: { ...both, ...computer, ...config(["computer-use"]) }, given: true },
  "no-server": { files: { ...browser, ...config(BROWSER) } },
  "a-remote-server": { files: { ...browser, ...config(BROWSER, { node_repl: remote }) }, given: true },
  "fails-with-an-owned-broker": { files: { ...both, ...config(BROWSER) }, fails: true },
  "fails-with-an-owned-broker-that-cannot-listen": { files: { ...both, ...config(BROWSER) }, temporary: "missing", fails: true },
  "fails-with-a-given-broker": { files: { ...both, ...config(BROWSER) }, given: true, fails: true },
  "fails-without-a-broker": { files: { ...both, ...config(BROWSER) }, port: false, fails: true },
};

let events = [];
let now = 0;
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
let owned;
let atTheLog = null;
const note = (level) => (message, context) => { events.push([level, message, null, context ?? null]); };
const logger = {
  debug: note("debug"), info: note("info"), warn: note("warn"),
  error: (message, error, context) => {
    events.push(["error", message, error?.message ?? null, context ?? null]);
    if (message === "ZCode app startup failed" && owned) atTheLog = fs.existsSync(owned.socketPath);
  },
  child: () => logger,
};
const LIST = { id: "3f0c2a52-8a63-4d0e-9b55-0c6a6a1f7d11", op: "list", runtimeScope: "main", sessionId: "s-1" };
const ask = async (broker) => {
  const socket = createConnection(broker.socketPath);
  const parts = [];
  socket.on("data", (part) => parts.push(part));
  const closed = new Promise((resolve, reject) => socket.once("close", resolve).once("error", reject));
  socket.write(`${json({ ...LIST, token: broker.token })}\n`);
  await closed;
  return Buffer.concat(parts).toString("utf8");
};
const TAKEN = "00000000-0000-4000-8000-000000000001";
const { randomUUID } = crypto;
let unhandled = [];
process.on("unhandledRejection", (error) => { unhandled.push(error?.message ?? null); });
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const [name, { files, options = {}, port = true, given = false, temporary = "there", fails = false }] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const place = join(SCRATCH, name);
  const real = (text) => text.replaceAll("SCRATCH", place);
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), real(text));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  process.env.TMPDIR = { missing: `${TARGET}/none`, "a file": join(HERE, "x") }[temporary] ?? TEMPORARY;
  crypto.randomUUID = temporary === "taken" ? () => TAKEN : randomUUID;
  syncBuiltinESMExports();
  if (temporary === "taken") fs.writeFileSync(`${TEMPORARY}/znr-${TAKEN}.sock`, "");
  unhandled = [];
  let givenCloses = 0;
  const givenBroker = { socketPath: "/given.sock", token: "given-token", ready: Promise.resolve(), close: async () => { givenCloses += 1; } };
  const row = { case: name, files, options, port, given, temporary, fails, node: process.version };
  [events, now, owned, atTheLog] = [[], 0, undefined, null];
  const servers = ({ configuredMcpServers, runtimeConfig }) => copy({ configured: configuredMcpServers, runtime: runtimeConfig.mcp.servers });
  globalThis.BEFORE = (locals) => {
    row.browserUse = locals.pluginRuntimeFeatures.browserUse ?? null;
    row.before = servers(locals);
    events = [];
  };
  globalThis.AFTER = (locals) => {
    const broker = locals.nodeReplBrowserBroker;
    owned = locals.ownedNodeReplBrowserBroker;
    row.after = { ...servers(locals), runtimeMembers: Object.keys(locals.runtimeConfig.mcp) };
    row.broker = broker === undefined ? null : broker === givenBroker ? "given" : broker === owned ? "owned" : "another";
    if (broker) row.after = JSON.parse(json(row.after).replaceAll(broker.socketPath, "SOCKET").replaceAll(broker.token, "TOKEN"));
    if (fails) throw new Error("the start fails here");
    return true;
  };
  let error = null;
  try {
    await createZCodeApp({
      sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, providerRegistry,
      loggerFactory: { createLogger: () => logger }, sessionStore: {}, userConfigPath: join(place, "user/config.json"),
      runtimeConfig: { workingDirectory: "/w/Project One", ...options.runtimeConfig },
      ...(port ? { browserControlPort: { list: async () => [{ id: "iab-1", generation: 7, type: "iab", name: "Browser", capabilities: { browser: [], tab: [] } }], execute: async () => { throw new Error("not asked"); } } } : {}),
      ...(given ? { nodeReplBrowserBroker: givenBroker } : {}),
    });
  } catch (thrown) { error = thrown?.message ?? "no error"; }
  if (error !== (fails ? "the start fails here" : null)) throw new Error(`${name}: ${error}`);
  const socketPath = owned?.socketPath;
  await owned?.ready.catch(() => {});
  if (name === "owned") row.exchange = await ask(owned);
  // The close of a failed start runs by itself: it is given its time before the row is told.
  if (fails) await new Promise((resolve) => setTimeout(resolve, 200));
  else await owned?.close().catch(() => {});
  row.events = events;
  if (fails) row.closed = { givenCloses: given ? givenCloses : null, socketAtTheLog: atTheLog, socketAfter: socketPath ? fs.existsSync(socketPath) : null, unhandled };
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  let text = json(row).replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC");
  if (socketPath) text = text.replaceAll(socketPath, "SOCKET").replaceAll(owned.token, "TOKEN");
  text = text.replaceAll(BUILD, "BUILD");
  if (/[^\x20-\x7e]/.test(text) || /\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine or a character that is not ASCII`);
  LOG.push(text);
}
if (only) {
  const { files, before, after, ...rest } = JSON.parse(LOG[0]);
  const told = (servers) => Object.entries(servers).map(([server, { type, env }]) => [server, type, env ?? null]);
  console.log(json({ ...rest, before: [told(before.configured), told(before.runtime)], after: [told(after.configured), told(after.runtime), after.runtimeMembers] }));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
process.exit(0);
