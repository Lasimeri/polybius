// Lane t23 run 39, the ninth step: lines 359 to 447 of the ORIGINAL's bootstrap/src/app/create-app.ts:
// the permission service, the input history, tool artifacts, the image processor, the mailbox, MCP,
// execution, PDF, the file system and web fetch. The compiled file is loaded with two marks (before
// `const permissionService` and before `const getRuntime`), and between them each builder is replaced by
// a double that records its name and its argument and builds nothing.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_ports_probe.mjs [case]
// With the name of a case it prints that row's fields and writes no record. The record stands from
// RUN 2: in RUN 1 the case of the app's own store opened a database that an earlier run had left.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
// One JSON object per case:
//   { case, files, env, tmp, given, store, node, ports, owns, built, factory, events }
//   env:     options.env. tmp: TMPDIR, TMP and TEMP of the process while the range runs.
//   given:   the members of the options that the host hands in. store: the methods of the session
//            store it hands in, or null when the app opens its own.
//   ports:   for each local "given <member>", "built <builder>", "the factory's", "the session store"
//            or "none".
//   built:   [builder, argument] in the order of the calls; a set is a list, a member that is
//            undefined is "undefined".
//   factory: the arguments the MCP factory was called with.
//   events:  from the first statement of the range to its end: ["clock"], [level, message, context].
// SCRATCH is the folder of the case, HOME the home directory. ASCII. The probe deletes nothing.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv[2];
const RUN = only ? `small-${Date.now()}` : "2";
const SCRATCH = `${TEMPORARY}/app-ports-${RUN}`;
const OUT = fileURLToPath(new URL("./app_ports_probe.out", import.meta.url));
const HOME = process.env.HOME;
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (!HOME.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (fs.existsSync(SCRATCH)) throw new Error("the record exists: raise RUN");

const BUILDERS = [
  "createNodeToolArtifactStore", "createJimpImageProcessorAdapter", "createNodeSessionMailboxAdapter", "createMcpAdapter",
  "createNodeExecutionAdapter", "createPopplerPdfDocumentAdapter", "createNodeFileSystemAdapter", "createNodeWebFetchHttpClientAdapter",
];
const LOCALS = [
  "permissionService", "inputHistoryStore", "artifactStore", "imageProcessorPort", "sessionMailboxPort", "mcpPort", "executionPort",
  "pdfDocumentPort", "fileSystemPort", "httpClientPort",
];
await import("./node_ts_hooks.mjs");
let marks = 0;
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    const first = "        const permissionService = new PermissionService(";
    const last = "        const getRuntime = () => {";
    const [before, rest, ...more] = source.split(first);
    const [range, after, ...evenMore] = rest.split(last);
    marks = more.length + evenMore.length;
    let told = range;
    for (const name of BUILDERS) {
      const parts = told.split(`${name}(`);
      if (parts.length !== 2) throw new Error(`${name} stands ${parts.length - 1} times in the range`);
      told = parts.join(`globalThis.BUILT("${name}", `);
    }
    return {
      format: "module", shortCircuit: true,
      source: `${before}        globalThis.BEFORE();\n        const permissionService = globalThis.BUILT("PermissionService", ${told}`
        + `        if (globalThis.AFTER({ ${LOCALS.join(", ")} }, { ownsMcpPort, ownsExecutionPort }, sessionStore)) return {};\n${last}${after}`,
    };
  },
});
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
if (marks !== 0) throw new Error("a mark stands more than once");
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
const own = { type: "stdio", command: "own", args: ["a"] };
const config = (more = {}) => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store" }, ...more }) });
const off = config({ features: { mcp: false } });
const MESSAGES = { ZCODE_MESSAGE_ENABLED: "1" };
const EVERY = [
  "inputHistoryStore", "artifactStore", "imageProcessorPort", "sessionMailboxPort", "mcpPort", "executionPort", "pdfDocumentPort",
  "fileSystemPort", "httpClientPort",
];
const BOTH = ["recordInputHistory", "recallPreviousInputHistory"];
const cases = {
  "nothing": {},
  "every-port-given": { given: EVERY, env: MESSAGES },
  "mcp-switched-off": { files: off },
  "mcp-switched-off-and-given": { files: off, given: ["mcpPort"] },
  "mcp-switched-off-with-a-factory": { files: off, given: ["mcpPortFactory"] },
  "mcp-by-the-factory": { given: ["mcpPortFactory"] },
  "mcp-given-with-a-factory": { given: ["mcpPort", "mcpPortFactory"] },
  "mcp-servers": { files: config({ mcp: { servers: { one: own, two: own } } }), env: { A: "b" } },
  "messages": { env: MESSAGES },
  "messages-by-the-word": { env: { ZCODE_MESSAGE_ENABLED: "true" } },
  "messages-by-another-word": { env: { ZCODE_MESSAGE_ENABLED: "yes" } },
  "messages-off-with-a-root": { env: { ZCODE_MAILBOX_ROOT: "/box" } },
  "a-root-of-the-mailbox": { env: { ...MESSAGES, ZCODE_MAILBOX_ROOT: "/box/../post" } },
  "a-root-below-the-home": { env: { ...MESSAGES, ZCODE_MAILBOX_ROOT: "~/post" } },
  "a-relative-root": { env: { ...MESSAGES, ZCODE_MAILBOX_ROOT: "post" } },
  "an-empty-root": { env: { ...MESSAGES, ZCODE_MAILBOX_ROOT: "" } },
  "the-network": { files: config({ network: { httpProxy: "http://127.0.0.1:1", noProxy: "a.test,b.test", caCertFile: "/ca.pem", timeout: 1234 } }) },
  "the-permissions": { files: config({ permission: { allowedTools: ["Read", "Bash", "Read"], disallowedTools: ["Write", "Write"], autoApproveHighRisk: true, allowMediumRiskInAuto: true } }) },
  "the-permissions-reversed": { files: config({ permission: { allowedTools: [], disallowedTools: ["Bash"], autoApproveHighRisk: false, allowMediumRiskInAuto: false } }) },
  "a-store-with-the-history": { store: BOTH },
  "a-store-with-the-history-and-one-given": { store: BOTH, given: ["inputHistoryStore"] },
  // The path is named: the default lies in the home directory, where an earlier run left a database.
  "a-store-of-its-own": { files: config({ storage: { dir: "SCRATCH/store", sessionDbPath: "SCRATCH/db/s.sqlite" } }), store: null },
  "execution-given": { given: ["executionPort"] },
  "a-temporary-directory-with-a-slash": { tmp: { TMPDIR: "/t/one/" } },
  "the-second-variable": { tmp: { TMPDIR: "", TMP: "/t/two" } },
  "no-temporary-directory": { tmp: {} },
  "a-temporary-directory-of-the-options": { tmp: { TMPDIR: "/t/one" }, env: { TMPDIR: "/t/options" } },
};

let events = [];
let now = 0;
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
const note = (level) => (message, context) => { events.push([level, message, context ?? null]); };
const logger = { debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"), child: () => logger };
const TEMP_NAMES = ["TMPDIR", "TMP", "TEMP"];
const setTemporary = (values) => {
  for (const name of TEMP_NAMES) {
    if (Object.hasOwn(values, name)) process.env[name] = values[name];
    else delete process.env[name];
  }
};
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const [name, asked] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const { files = config(), env = {}, tmp = { TMPDIR: "/t/one" }, given = [], store = [] } = asked;
  const place = join(SCRATCH, name);
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), text.replaceAll("SCRATCH", place));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const names = new Map([[logger, "the logger"]]);
  const handed = {};
  const factory = [];
  for (const member of given) {
    handed[member] = member === "mcpPortFactory"
      ? (input) => {
        factory.push(JSON.parse(json(input)));
        const port = {};
        names.set(port, "the factory's");
        return port;
      }
      : {};
    if (member !== "mcpPortFactory") names.set(handed[member], `given ${member}`);
  }
  const told = (value) => {
    if (value === undefined) return "undefined";
    if (names.has(value)) return names.get(value);
    if (value instanceof Set) return [...value];
    if (value === null || typeof value !== "object" || Array.isArray(value)) return value;
    return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, told(member)]));
  };
  const built = [];
  globalThis.BUILT = (builder, input) => {
    const port = {};
    built.push([builder, told(input)]);
    names.set(port, `built ${builder}`);
    return port;
  };
  const row = { case: name, files, env, tmp, given, store, node: process.version };
  let reached = false;
  [events, now] = [[], 0];
  globalThis.BEFORE = () => {
    events = [];
    setTemporary(tmp);
  };
  globalThis.AFTER = (locals, owns, sessionStore) => {
    setTemporary({ TMPDIR: TEMPORARY });
    names.set(sessionStore, "the session store");
    row.ports = Object.fromEntries(LOCALS.map((local) => [local, locals[local] === undefined ? "none" : names.get(locals[local]) ?? "UNKNOWN"]));
    Object.assign(row, { owns, built, factory, events: JSON.parse(json(events)) });
    return (reached = true);
  };
  const sessionStore = store && Object.fromEntries(store.map((method) => [method, () => {}]));
  await createZCodeApp({
    sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env, providerRegistry,
    loggerFactory: { createLogger: () => logger }, userConfigPath: join(place, "user/config.json"),
    runtimeConfig: { workingDirectory: "/w/Project One" }, ...(sessionStore ? { sessionStore } : {}), ...handed,
  });
  if (!reached) throw new Error(`${name}: the range was not reached`);
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const text = json(row).replaceAll(place, "SCRATCH").replaceAll(HOME, "HOME").replaceAll(BUILD, "BUILD");
  if (/[^\x20-\x7e]/.test(text) || /\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine or a character that is not ASCII`);
  if (text.includes("UNKNOWN")) throw new Error(`${name}: a port that nobody named`);
  LOG.push(text);
}
if (only) {
  const { ports, owns, built, factory, events: heard } = JSON.parse(LOG[0]);
  console.log("ports", json(ports));
  console.log("owns", json(owns), "factory", json(factory));
  for (const [builder, input] of built) console.log(builder, json(input ?? null));
  for (const event of heard) console.log("event", json(event).slice(0, 400));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
process.exit(0);
