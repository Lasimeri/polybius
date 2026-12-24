// Lane t23 run 27: lines 253 to 278 of the ORIGINAL's bootstrap/src/app/create-app.ts: the session
// store, the project id, the persisted mode and the runtime configuration of createZCodeApp. The
// source is loaded as it is but for two marks: an early return before `const browserControlPort`,
// which hands out the locals, and a call before the failure path (lines 1290 to 1300) logs.
// One JSON object per case:
//   { case, files, options, store, saved, events, answer | error }
//   files:  path -> text below SCRATCH. storage.dir is SCRATCH/store.
//   store:  null (none handed in: the port opens its own at SCRATCH/db/s.sqlite), or a handed-in one:
//           { has: the methods of a local setting store it has, answer: what getProjectPermissionMode
//             does: a mode, null, "PROMISE" (a promise of "plan") or "THROWS" }.
//   saved:  [project directory, mode] pairs saved in the store at SCRATCH/db/s.sqlite beforehand.
//   events: those of these lines alone. ["clock"], [level, message, stage, phase] of a log line, and
//           ["store", method, argument] of a handed-in store.
//   answer: the locals; sessionStore and localSettingStore are told as "given", "opened", "the
//           session store" or null; runtimeConfig is told by the members the test compares.
//   error:  [name, message] of what the handed-in store threw; "rejects" where the opening failed.
// The working directory /w/Project One does not exist: the project id tells nothing of the machine.
// ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/app_session_store_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
let cut = 0;
Bun.plugin({
  name: "createZCodeApp up to its runtime configuration, sorted names, no author link",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /(src\/app\/(bundled-plugins|bundled-skills|official-plugin-definitions)\.ts|adapters\/dist\/(plugins|skills|commands)\/[^/]+\.js)$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text())
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replace('typeof __dirname === "string" ? __dirname : undefined', "undefined")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1"),
      loader: path.endsWith(".ts") ? "ts" : "js",
    }));
    build.onLoad({ filter: /bootstrap\/src\/app\/create-app\.ts$/ }, async ({ path }) => {
      const first = "    const ownsSessionStore = options.sessionStore === undefined;\n";
      const last = "    const browserControlPort = options.browserControlPort;\n";
      const failure = "    providerModelRuntime?.dispose();\n    void ownedNodeReplBrowserBroker?.close();\n    startupTimer.fail(";
      const source = await Bun.file(path).text();
      cut = source.split(first).length + source.split(last).length + source.split(failure).length - 3;
      const locals = "ownsSessionStore, sessionStore, localSettingStore, projectID, persistedMode, configuredMcpServers, runtimeConfig, untrustedProjectMcpServers";
      return {
        contents: source.replace(first, () => `    globalThis.BEGIN();\n${first}`)
          .replace(last, () => `    if (globalThis.BEGIN) return { ${locals} } as any;\n${last}`)
          .replace(failure, () => `    globalThis.END();\n${failure}`),
        loader: "ts",
      };
    });
  },
});
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${ROOT}/apps/zcode-cli/packages`;
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/src/app/create-app.ts`);
if (cut !== 3) throw new Error(`the marks were found ${cut} times`);
const { projectIdFromDirectory } = await import(`${PACKAGES}/bootstrap/src/app/paths.ts`);
const { SqliteSessionStore } = await import(`${PACKAGES}/adapters/dist/storage/index.js`);
const schema = await import(`${ROOT}/packages/provider/src/config/schema.ts`);
const { ProviderConfigResolver } = await import(`${ROOT}/packages/provider/src/resolver.ts`);
const { ProviderRegistry } = await import(`${ROOT}/packages/provider/src/registry.ts`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/app-session-store-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const WORK = "/w/Project One";

let events: Json[] = [];
let begin = 0;
let end: number | undefined;
(globalThis as Json).BEGIN = () => { begin = events.length; };
(globalThis as Json).END = () => { end = events.length; };
let now = 0;
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
const note = (level: string) => (message: string, context: Json) => events.push([level, message, context?.stage ?? null, context?.phase ?? null]);
const logger: Json = {
  debug: note("debug"), info: note("info"), warn: note("warn"),
  error: (message: string, _error: Json, context: Json) => note("error")(message, context),
  child: () => logger,
};
const loggerFactory: Json = { createLogger: () => logger };

type Files = Record<string, string>;
const json = (value: unknown) => JSON.stringify(value);
const config = (more: Json = {}): Files => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store", sessionDbPath: "SCRATCH/db/s.sqlite" }, ...more }) });
const GET = "getProjectPermissionMode";
const SAVE = "saveProjectPermissionMode";
const both = [GET, SAVE];
const agent = (name: string) => `---\nname: ${name}\ndescription: Does ${name}\n---\nPrompt`;
const command = (text: string) => [{ matcher: "Bash", hooks: [{ type: "command", command: text }] }];
type Case = { files?: Files; options?: Json; store?: { has: string[]; answer?: string | null }; saved?: [string, string][] };
const cases: Record<string, Case> = {
  "opened-with-nothing-saved": {},
  "opened-with-a-saved-mode": { saved: [[WORK, "plan"]] },
  "opened-with-the-mode-of-another-project": { saved: [["/w/other", "plan"]] },
  "opened-with-a-saved-mode-and-one-asked-for": { saved: [[WORK, "plan"]], options: { runtimeConfig: { mode: "yolo" } } },
  "opened-with-a-saved-mode-and-a-configured-one": { saved: [[WORK, "plan"]], files: config({ permission: { mode: "edit" } }) },
  "opened-with-a-configured-mode": { files: config({ permission: { mode: "edit" } }) },
  "the-database-is-a-directory": { files: { "db/s.sqlite/x": "x" } },
  "given-without-the-methods": { store: { has: [] } },
  "given-without-the-methods-and-a-configured-mode": { store: { has: [] }, files: config({ permission: { mode: "edit" } }) },
  "given-without-the-methods-though-one-is-saved": { store: { has: [] }, saved: [[WORK, "plan"]] },
  "given-that-only-reads": { store: { has: [GET], answer: "plan" } },
  "given-that-only-saves": { store: { has: [SAVE] } },
  "given-with-a-mode": { store: { has: both, answer: "yolo" } },
  "given-with-null": { store: { has: both, answer: null } },
  "given-with-a-promise": { store: { has: both, answer: "PROMISE" } },
  "given-that-throws": { store: { has: both, answer: "THROWS" } },
  "given-that-throws-and-a-mode-asked-for": { store: { has: both, answer: "THROWS" }, options: { runtimeConfig: { mode: "edit" } } },
  "given-with-a-mode-and-one-asked-for": { store: { has: both, answer: "yolo" }, options: { runtimeConfig: { mode: "plan" } } },
  "everything-is-handed-on": {
    store: { has: both, answer: "plan" },
    options: { runtimeConfig: { memory: { workspaceIdentity: "identity" } }, additionalDirectories: ["SCRATCH/x"] },
    files: {
      ...config({
        plugins: { dirs: ["SCRATCH/p"] }, mcp: { servers: { own: { type: "stdio", command: "own" } } },
        hooks: { enabled: true, events: { PreToolUse: command("own") } },
      }),
      "x/readme": "",
      "store/agents/a.md": agent("a"),
      "store/v2/agents-state.json": json({ builtInModelSelectionOverrides: { Explore: { providerId: "local", modelId: "m1" } } }),
      "p/.zcode-plugin/plugin.json": json({ name: "one", version: "1.0.0" }),
      "p/agents/b.md": agent("b"),
      "p/.mcp.json": json({ mcpServers: { side: { command: "side" } } }),
      "p/hooks/hooks.json": json({ hooks: { PreToolUse: command("of one"), Stop: command("stop") } }),
    },
  },
};

const LOG: string[] = [];
for (const [name, { files: more = {}, options = {}, store: kind, saved = [] }] of Object.entries(cases)) {
  const place = join(SCRATCH, name);
  const files: Files = { ...config(), ...more };
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, real(path))), { recursive: true });
    fs.writeFileSync(join(place, real(path)), real(text));
  }
  if (saved.length > 0) {
    const before = await SqliteSessionStore.open({ dbPath: join(place, "db/s.sqlite") });
    for (const [directory, mode] of saved) before[SAVE]({ mode, projectID: projectIdFromDirectory(directory) });
    before.close();
  }
  const methods: Json = {
    [GET]: (id: string) => {
      events.push(["store", GET, id]);
      if (kind?.answer === "THROWS") throw new Error("the mode cannot be read");
      return kind?.answer === "PROMISE" ? Promise.resolve("plan") : kind?.answer;
    },
    [SAVE]: () => { events.push(["store", SAVE]); },
  };
  const given: Json = kind && Object.fromEntries(kind.has.map((method) => [method, methods[method]]));
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  [events, now, begin, end] = [[], 0, 0, undefined];
  const row: Json = { case: name, files, options, store: kind ?? null, saved };
  const asked = JSON.parse(real(json(options)));
  let answer: Json;
  let error: Json;
  try {
    const made = await createZCodeApp({
      sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, loggerFactory, providerRegistry,
      userConfigPath: join(place, "user/config.json"), ...asked, runtimeConfig: { workingDirectory: WORK, ...asked.runtimeConfig },
      ...(given ? { sessionStore: given } : {}),
    });
    const { sessionStore, localSettingStore, runtimeConfig, persistedMode, untrustedProjectMcpServers, ...rest } = made;
    const { mode, workingDirectory, additionalDirectories, mcp, hooks, memory, subagents } = runtimeConfig;
    answer = {
      ...rest,
      sessionStore: sessionStore === given ? "given" : sessionStore instanceof SqliteSessionStore ? "opened" : "another",
      localSettingStore: localSettingStore === undefined ? null : localSettingStore === sessionStore ? "the session store" : "another",
      persistedMode: persistedMode ?? null,
      untrustedProjectMcpServers: [...untrustedProjectMcpServers],
      runtimeConfig: {
        mode, workingDirectory, additionalDirectories: additionalDirectories ?? null, mcpServers: mcp.servers, memory,
        hooks: hooks ? { enabled: hooks.enabled, events: hooks.events } : null,
        subagents: { outputRootDir: subagents.outputRootDir, builtInModelSelectionOverrides: subagents.builtInModelSelectionOverrides ?? null, profiles: subagents.profiles.map((each: Json) => each.name) },
      },
    };
    if (!given) sessionStore.close();
  } catch (thrown: Json) { error = given ? [thrown?.name, thrown?.message] : "rejects"; }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const text = json({ ...row, events: events.slice(begin, end), ...(answer ? { answer } : { error }) })
    .replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR");
  if (/[^\x20-\x7e]/.test(text) || /\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine or a character that is not ASCII`);
  LOG.push(text);
}
fs.writeFileSync(join(import.meta.dir, "app_session_store_probe.out"), `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
process.exit(0);
