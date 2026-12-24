// Lane t23 run 26: lines 214 to 252 of the ORIGINAL's bootstrap/src/app/create-app.ts: the agents, the
// plugins, the bundled skills and the server node_repl of createZCodeApp. The source is loaded as it
// is but for one early return before `const ownsSessionStore`, which hands out the locals; of what
// follows only the failure path (lines 1290 to 1300) runs, in a case that fails.
// One JSON object per case:
//   { case, files, options, opening, events, answer | error }
//   files:   path -> text below SCRATCH. storage.dir is SCRATCH/store, the project SCRATCH/work, the
//            entry of the program SCRATCH/entry/main.js.
//   opening: the number of events of lines 153 to 213; `events` holds only those after them, the
//            loggers numbered as in app_opening_probe.ts (1 is `logger`).
//   answer:  the locals. pluginOutcome is told by the ids of its plugins, [id, enabled].
//   error:   [name, message] of a call that rejects.
// SCRATCH, PROJECTDIR (the original's name of a project's directory) and EXEC (the interpreter)
// stand for facts of the run. ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/app_plugins_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
let cut = 0;
Bun.plugin({
  name: "createZCodeApp up to its plugins, sorted names, no author link",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /(src\/app\/(bundled-plugins|bundled-skills|official-plugin-definitions)\.ts|adapters\/dist\/(plugins|skills|commands)\/[^/]+\.js)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replace('typeof __dirname === "string" ? __dirname : undefined', "undefined")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1");
      if (contents !== source) changed.push(path.split("/").at(-1)!);
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
    build.onLoad({ filter: /bootstrap\/src\/app\/create-app\.ts$/ }, async ({ path }) => {
      const first = "    const zcodeSubagentProfileOutcome = await loadZCodeAgentProfiles({\n";
      const last = "    const ownsSessionStore = options.sessionStore === undefined;\n";
      const source = await Bun.file(path).text();
      cut = source.split(first).length + source.split(last).length - 2;
      const locals = "zcodeSubagentProfileOutcome, pluginOutcome, bundledSkillRoots, pluginTemplates, pluginSubagentProfiles, pluginRuntimeFeatures, builtInMcpServers, subagentProfiles";
      return {
        contents: source.replace(first, () => `    globalThis.PLUGINS();\n${first}`).replace(last, () => `    if (globalThis.PLUGINS) return { ${locals} } as any;\n${last}`),
        loader: "ts",
      };
    });
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/src/app/create-app.ts`);
if (cut !== 2) throw new Error(`the marks were found ${cut} times`);
for (const name of ["bundled-plugins.ts", "bundled-skills.ts", "official-plugin-definitions.ts", "index.js", "plugin-components.js", "scan.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/app-plugins-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;

let events: Json[] = [];
let now = 0;
let loggers = 0;
let opening = 0;
(globalThis as Json).PLUGINS = () => { opening = events.length; };
performance.now = () => {
  events.push(["clock"]);
  return (now += 10) - 10;
};
const logger = (): Json => {
  const number = loggers++;
  const note = (level: string) => (message: string, context: Json) => events.push([level, number, message, context ?? null]);
  return {
    debug: note("debug"), info: note("info"), warn: note("warn"),
    error: (message: string, error: Json, context: Json) => events.push(["error", number, message, context ?? null, [error?.name, error?.message]]),
    child: (context: Json) => {
      events.push(["child", number, context, loggers]);
      return logger();
    },
  };
};
const loggerFactory: Json = {
  createLogger: (category: string) => {
    events.push(["create", category, loggers]);
    return logger();
  },
};

type Files = Record<string, string>;
const json = (value: unknown) => JSON.stringify(value);
const below = (directory: string, files: Files): Files => Object.fromEntries(Object.entries(files).map(([path, text]) => [`${directory}/${path}`, text]));
const agent = (name: string, more = "", body = "Prompt") => `---\nname: ${name}\ndescription: Does ${name}\n${more}---\n${body}`;
const plugin = (dir: string, name: string, version: string, more: Files = {}): Files =>
  below(dir, { ".zcode-plugin/plugin.json": json({ name, version }), ...more });
const config = (plugins: Json): Files => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store" }, plugins }) });
const pack = below("entry/packages/bundled-skills/skills/dynamic-workflows", {
  "SKILL.md": "---\nname: own\ndescription: d\n---\nbody", "patterns.md": "patterns", "examples.md": "examples",
});
const MARKET = "zcode-plugins-official";
const local = { providerId: "local", modelId: "m1" };
const high = { ...local, options: { reasoningLevel: "high" } };
const state = (value: Json): Files => ({ "store/v2/agents-state.json": json(value) });
const one = plugin("p", "one", "1.0.0", { "agents/a.md": agent("a", "", "of one"), "agents/both.md": agent("both", "", "of one"), "agents/own.md": agent("own", "", "of one") });
const two = plugin("q", "two", "1.0.0", { "agents/both.md": agent("both", "", "of two") });
const browser = plugin("entry/packages/browser-use-plugin", "browser-use", "0.1.0", { "skills/b/SKILL.md": "---\nname: b\ndescription: d\n---\nbody" });
const host = plugin("entry/packages/node-repl-host", "node-repl-host", "0.6.1", { "dist/mcp/server.js": "server" });
const cases: Record<string, { files?: Files; options?: Json }> = {
  "nothing": {},
  "skill-pack": { files: pack },
  "agents-of-the-user-and-the-project": { files: { "store/agents/a.md": agent("a"), "work/PROJECTDIR/agents/p.md": agent("p") } },
  "agents-of-added-directories": {
    files: { "x/PROJECTDIR/agents/r.md": agent("r"), "work/PROJECTDIR/agents/r.md": agent("r") }, options: { additionalDirectories: ["SCRATCH/x"] },
  },
  "agents-of-plugins": { files: { ...one, ...two, ...config({ dirs: ["SCRATCH/p", "SCRATCH/q"] }) } },
  "agent-of-a-plugin-with-the-name-of-a-users": { files: { "store/agents/a.md": agent("a", "", "of the user"), ...one, ...config({ dirs: ["SCRATCH/p"] }) } },
  "models-chosen-for-agents": {
    files: {
      "store/agents/a.md": agent("a"), ...one, ...config({ dirs: ["SCRATCH/p"] }),
      ...state({ builtInModelSelectionOverrides: { "general-purpose": local, Explore: high }, pluginAgentModelSelectionOverrides: { "plugin:one@inline:own": high, "plugin:one@inline:a": local } }),
    },
  },
  "plugin-switched-off": { files: { ...one, ...two, ...config({ dirs: ["SCRATCH/p", "SCRATCH/q"], enabledPlugins: { "one@inline": false } }) } },
  "every-stage-has-something-to-say": {
    files: { "store/agents/bad.md": "no front matter", ...plugin("p", "one", "1.0.0", { "agents/bad.md": "no front matter" }), ...config({ dirs: ["SCRATCH/none", "SCRATCH/p"] }) },
  },
  "browser-and-its-host": { files: { ...pack, ...browser, ...host, ...config({ enabledPlugins: { [`browser-use@${MARKET}`]: true } }) } },
  "browser-without-its-host": { files: { ...pack, ...browser, ...config({ enabledPlugins: { [`browser-use@${MARKET}`]: true } }) } },
  "state-is-a-directory": { files: { "store/v2/agents-state.json/x": "x" } },
};

const LOG: string[] = [];
for (const [name, { files: more = {}, options = {} }] of Object.entries(cases)) {
  const place = join(SCRATCH, name);
  const files: Files = { ...config({}), ...more };
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
  for (const [path, text] of Object.entries({ "entry/main.js": "", "work/readme": "", ...files })) {
    fs.mkdirSync(dirname(join(place, real(path))), { recursive: true });
    fs.writeFileSync(join(place, real(path)), real(text));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  [events, now, loggers, opening] = [[], 0, 0, 0];
  const row: Json = { case: name, files, options };
  try {
    const made = await createZCodeApp({
      sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, loggerFactory, providerRegistry: {},
      userConfigPath: join(place, "user/config.json"), runtimeConfig: { workingDirectory: join(place, "work") }, ...JSON.parse(real(json(options))),
    });
    row.answer = {
      ...made, pluginOutcome: made.pluginOutcome.plugins.map((each: Json) => [each.id, each.enabled]),
      pluginTemplates: made.pluginTemplates.profiles.map((each: Json) => [each.bareName, each.plugin.id]),
    };
  } catch (error: Json) { row.error = [error?.name, error?.message]; }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const { answer, error, ...rest } = row;
  const text = json({ ...rest, opening, events: events.slice(opening), ...(answer ? { answer } : { error }) })
    .replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR");
  if (/[^\x20-\x7e]/.test(text) || /\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine or a character that is not ASCII`);
  LOG.push(text);
}
fs.writeFileSync(join(import.meta.dir, "app_plugins_probe.out"), `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
process.exit(0);
