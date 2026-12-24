// Lane t23 run 32, part C3a: lines 304 to 312 of the ORIGINAL's bootstrap/src/app/create-app.ts: the
// startup mark of the runtime configuration and the plugin reference catalog that is set into it. The
// compiled file is loaded as it is but for two marks: a call before the startup mark and one before
// `let runtime;`, the first statement after the range.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_runtime_config_probe.mjs [case]
// With the name of a case it prints that row and writes nothing. The record is taken once, under
// real node, the runtime of the original. No row holds an error text of the engine.
// One JSON object per case:
//   { case, files, options, node, had, same, catalog, events }
//   files:   path -> text below SCRATCH. The session store is handed in and has no method.
//   had:     whether runtimeConfig held a member pluginReferenceCatalog before the range.
//   same:    whether the member set into runtimeConfig is the very object of the local.
//   catalog: that object.
//   events:  from the first statement of the range to its end: ["clock"], [level, message, context].
// ASCII. The probe deletes nothing: raise RUN to record again.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv[2];
const RUN = only ? `small-${Date.now()}` : "1";
const SCRATCH = `${TEMPORARY}/app-runtime-config-${RUN}`;
const OUT = fileURLToPath(new URL("./app_runtime_config_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (fs.existsSync(SCRATCH) || (!only && fs.existsSync(OUT))) throw new Error("the record exists: raise RUN");

await import("./node_ts_hooks.mjs");
let marks = 0;
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const first = '        startupTimer.mark("ZCode runtime configuration resolved"';
    const last = "        let runtime;\n";
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    marks = source.split(first).length + source.split(last).length - 2;
    return {
      format: "module", shortCircuit: true,
      source: source.replace(first, () => `globalThis.BEFORE(runtimeConfig);\n${first}`)
        .replace(last, () => `if (globalThis.AFTER(runtimeConfig, pluginReferenceCatalog)) return {};\n${last}`),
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
const below = (directory, files) => Object.fromEntries(Object.entries(files).map(([path, text]) => [`${directory}/${path}`, text]));
const skill = (name) => `---\nname: ${name}\ndescription: d\n---\nbody`;
const agent = (name) => `---\nname: ${name}\ndescription: Does ${name}\n---\nPrompt`;
const plugin = (dir, name, version, more = {}) => below(dir, { ".zcode-plugin/plugin.json": json({ name, version }), ...more });
const own = { type: "stdio", command: "own", args: ["a"] };
const full = (dir, name) => plugin(dir, name, "1.0.0", {
  "skills/zeta/SKILL.md": skill("zeta"), "skills/Alpha/SKILL.md": skill("Alpha"),
  "agents/b.md": agent("b"), "agents/a.md": agent("a"),
  ".mcp.json": json({ mcpServers: { two: own, One: own } }),
});
const config = (more = {}) => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store" }, ...more }) });
const browser = {
  ...plugin("entry/packages/browser-use-plugin", "browser-use", "0.5.1", Object.fromEntries([
    "docs/api.json", "docs/documents.json", "docs/overview.md", "docs/recording.md", "docs/workflow.md",
    "scripts/browser-client.mjs", "skills/control-browser/SKILL.md", "skills/web-gui-tester/SKILL.md",
  ].map((path) => [path, path.endsWith("SKILL.md") ? skill("s") : "{}"]))),
  ...plugin("entry/packages/node-repl-host", "node-repl-host", "0.6.1", { "dist/mcp/server.js": "{}" }),
};
const cases = {
  "nothing": { files: config() },
  "servers-of-the-user": { files: config({ mcp: { servers: { other: own } } }) },
  "servers-of-the-options": { files: config(), options: { runtimeConfig: { mcp: { servers: { asked: own } } } } },
  "mcp-switched-off": { files: config({ features: { mcp: false }, mcp: { servers: { other: own } } }) },
  "memory-switched-off": { files: config({ features: { memory: false } }) },
  "memory-not-used": { files: config({ memory: { use: false } }) },
  "memory-of-the-options": { files: config(), options: { runtimeConfig: { memory: { enabled: false, extractionEnabled: false, use: false, workspaceIdentity: "identity-1" } } } },
  "a-mode-and-a-model": { files: config(), options: { runtimeConfig: { mode: "plan", modelSelection: { providerId: "local", modelId: "m1" }, midConversationSystem: { mode: "force" } } } },
  "a-plugin": { files: { ...full("p", "one"), ...config({ plugins: { dirs: ["SCRATCH/p"] } }) } },
  "a-plugin-and-servers": { files: { ...full("p", "one"), ...config({ plugins: { dirs: ["SCRATCH/p"] }, mcp: { servers: { other: own } } }) } },
  "a-plugin-switched-off": { files: { ...full("p", "one"), ...full("q", "two"), ...config({ plugins: { dirs: ["SCRATCH/p", "SCRATCH/q"], enabledPlugins: { "one@inline": false } } }) } },
  "two-plugins-of-one-id": { files: { ...full("p", "one"), ...plugin("q", "one", "2.0.0"), ...config({ plugins: { dirs: ["SCRATCH/p", "SCRATCH/q"] } }) } },
  "two-plugins-of-one-name": { files: { ...browser, ...full("p", "browser-use"), ...config({ plugins: { dirs: ["SCRATCH/p"], enabledPlugins: { "browser-use@zcode-plugins-official": true } } }) } },
  "the-browser-and-its-host": { files: { ...browser, ...config({ plugins: { enabledPlugins: { "browser-use@zcode-plugins-official": true } } }) } },
};

let events = [];
let now = 0;
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
const note = (level) => (message, context) => { events.push([level, message, context ?? null]); };
const logger = { debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"), child: () => logger };
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const [name, { files, options = {} }] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const place = join(SCRATCH, name);
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), text.replaceAll("SCRATCH", place));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const row = { case: name, files, options, node: process.version };
  let reached = false;
  [events, now] = [[], 0];
  globalThis.BEFORE = (runtimeConfig) => {
    row.had = "pluginReferenceCatalog" in runtimeConfig;
    events = [];
  };
  globalThis.AFTER = (runtimeConfig, catalog) => {
    row.same = runtimeConfig.pluginReferenceCatalog === catalog;
    row.catalog = JSON.parse(json(catalog));
    row.events = JSON.parse(json(events));
    return (reached = true);
  };
  await createZCodeApp({
    sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, providerRegistry,
    loggerFactory: { createLogger: () => logger }, sessionStore: {}, userConfigPath: join(place, "user/config.json"),
    runtimeConfig: { workingDirectory: "/w/Project One", ...options.runtimeConfig },
  });
  if (!reached) throw new Error(`${name}: the range was not reached`);
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const text = json(row).replaceAll(place, "SCRATCH").replaceAll(BUILD, "BUILD");
  if (/[^\x20-\x7e]/.test(text) || /\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine or a character that is not ASCII`);
  LOG.push(text);
}
if (only) {
  const { files, ...rest } = JSON.parse(LOG[0]);
  console.log(json(rest));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
process.exit(0);
