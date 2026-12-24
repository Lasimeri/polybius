// Lane t23 run 18: the ORIGINAL's bootstrap/src/startup-logging.ts and app/startup-marks.ts.
// `performance.now()` answers the times of `clock` in turn, so no time of this machine is read.
// Every call of the logger is one event [level, message, context, error?], keys in the order the
// original wrote them. One JSON object per line:
//   kind "timer":   { case, base, startedAt?, clock, steps: [[method, message, options, error?]], events }
//     startedAt missing: the constructor reads the clock. error: { name: "Error", message } of an
//     Error, or { thrown: value } of another value.
//   kind "marks":   { case, call, input, events }: one function of startup-marks.ts, its input
//     without timer and configuration; the timer started at 0, the clock says 5.
//   kind "config":  { case, files, env, project, events }: markConfigurationLoaded and then
//     debugRuntimeConfigResolved over createConfig of the case's files.
//   kind "plugins": { case, files, options, events, value | error }: resolveStartupPlugins.
// SCRATCH = the directory of the case, PROJECTDIR = the name of the project's directory, EXEC =
// process.execPath. The author link of the definitions is taken out. ASCII. The probe deletes
// nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/startup_marks_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
Bun.plugin({
  name: "directories of the case, sorted names, no author link",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /(src\/app\/(bundled-plugins|official-plugin-definitions)\.ts|adapters\/dist\/(plugins|skills|commands)\/[^/]+\.js)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replace('typeof __dirname === "string" ? __dirname : undefined', "undefined")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1");
      if (contents !== source) changed.push(path.split("/").at(-1)!);
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { StartupTimer } = await import(`${PACKAGES}/bootstrap/src/startup-logging.ts`);
const marks = await import(`${PACKAGES}/bootstrap/src/app/startup-marks.ts`);
const { createConfig } = await import(`${PACKAGES}/adapters/dist/config/index.js`);
for (const name of ["bundled-plugins.ts", "official-plugin-definitions.ts", "index.js", "plugin-components.js", "scan.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;

const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/startup-marks-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

let clock: number[] = [];
performance.now = () => {
  if (clock.length === 0) throw new Error("the clock has no more times");
  return clock.shift()!;
};
const recorder = () => {
  const events: Json[] = [];
  const note = (level: string) => (message: string, context: Json) => events.push([level, message, context ?? null]);
  const logger: Json = {
    debug: note("debug"), info: note("info"), warn: note("warn"),
    error: (message: string, error: Json, context: Json) => events.push(["error", message, context ?? null, { name: error?.name, message: error?.message }]),
    child: () => { throw new Error("no child is made"); },
  };
  return { events, logger };
};

// The timer.
const given = (error: Json) => (error && "thrown" in error ? error.thrown : Object.assign(new Error(error?.message), { name: error?.name ?? "Error" }));
const base = { traceId: "t", sessionId: "s", module: "bootstrap", startupKind: "zcode_app" };
const timers: [string, Json, number | undefined, number[], Json[]][] = [
  ["start", base, 10, [12.4], [["start", "began", { event: "e.start", stage: "one" }]]],
  ["marks-since-the-last", base, 10, [12.5, 20.49, 20.5, 35], [["mark", "a", { event: "e", stage: "1" }], ["mark", "b", { event: "e", stage: "2" }], ["mark", "c", { event: "e", stage: "3" }], ["mark", "d", { event: "e", stage: "4" }]]],
  ["start-moves-no-mark", base, 0, [10, 30], [["start", "a", { event: "e", stage: "1" }], ["mark", "b", { event: "e", stage: "2" }]]],
  ["complete-moves-no-mark", base, 0, [10, 30, 50, 60], [["mark", "a", { event: "e", stage: "1" }], ["complete", "b", { event: "e", stage: "2" }], ["mark", "c", { event: "e", stage: "3" }], ["complete", "d", { event: "e", stage: "4" }]]],
  ["fail", base, 1, [4.6, 9], [["fail", "failed", { event: "e", stage: "1" }, { message: "broken" }], ["mark", "after", { event: "e", stage: "2" }]]],
  ["fail-other-name", base, 1, [4.6], [["fail", "failed", { event: "e", stage: "1" }, { name: "TypeError", message: "broken" }]]],
  ["fail-text", base, 1, [4.6], [["fail", "failed", { event: "e", stage: "1" }, { thrown: "a text" }]]],
  ["fail-object", base, 1, [4.6], [["fail", "failed", { event: "e", stage: "1" }, { thrown: { a: 1 } }]]],
  ["fail-null", base, 1, [4.6], [["fail", "failed", { event: "e", stage: "1" }, { thrown: null }]]],
  ["halves", base, 0, [0.5, 1.5, 2.5, 4.4999], [["mark", "a", { event: "e", stage: "1" }], ["complete", "b", { event: "e", stage: "2" }], ["complete", "c", { event: "e", stage: "3" }], ["complete", "d", { event: "e", stage: "4" }]]],
  ["clock-goes-back", base, 100, [90, 95], [["mark", "a", { event: "e", stage: "1" }], ["mark", "b", { event: "e", stage: "2" }]]],
  ["reads-the-clock", base, undefined, [7, 9], [["mark", "a", { event: "e", stage: "1" }]]],
  ["empty-base", {}, 0, [1], [["mark", "a", { event: "e", stage: "1" }]]],
  ["context", base, 0, [3], [["mark", "a", { event: "e", stage: "1", context: { b: 1, a: [true, null], nested: { z: 1, a: 2 } } }]]],
  ["context-over-base", base, 0, [3], [["mark", "a", { event: "e", stage: "1", context: { extra: 1, startupKind: "other", sessionId: "s2", module: "m" } }]]],
  ["context-under-the-timer", base, 0, [3], [["mark", "a", { event: "e", stage: "1", context: { x: 1, totalDurationMs: 99, stage: "own", y: 2, event: "own", status: "waiting", durationMs: 98 } }]]],
  ["base-under-the-timer", { stage: "own", startupKind: "k", totalDurationMs: 9, status: "failed", event: "own", durationMs: 8 }, 0, [3], [["complete", "a", { event: "e", stage: "1", context: { x: 1 } }]]],
  ["long", base, 0, [86400000.4], [["complete", "a", { event: "e", stage: "1" }]]],
];
for (const [name, context, startedAt, times, steps] of timers) {
  const { events, logger } = recorder();
  clock = [...times];
  const timer = startedAt === undefined ? new StartupTimer(logger, context) : new StartupTimer(logger, context, startedAt);
  for (const [method, message, options, error] of steps)
    if (method === "fail") timer.fail(message, given(error), options);
    else timer[method](message, options);
  if (clock.length > 0) throw new Error(`${name}: times left`);
  say({ kind: "timer", case: name, base: context, startedAt, clock: times, steps, events });
}

// The marks that take only values.
const server = { type: "stdio", command: "c" };
const calls: [string, string, Json][] = [
  ["start-new", "startAppStartup", { hasInjectedModelAdapter: false, resume: false }],
  ["start-resume", "startAppStartup", { hasInjectedModelAdapter: true, resume: true }],
  ["storage", "markStorageAdaptersInitialized", { cliStorageRoot: "/s/cli", hasInjectedArtifactStore: false, hasInjectedSessionStore: true, storageRoot: "/s" }],
  ["storage-other", "markStorageAdaptersInitialized", { cliStorageRoot: "/t/cli", hasInjectedArtifactStore: true, hasInjectedSessionStore: false, storageRoot: "/t" }],
  ["mcp-none", "markMcpAdapterInitialized", { configuredMcpServers: {}, hasInjectedMcpPort: false, mcpEnabled: true, trustedMcpServerCount: 0 }],
  ["mcp-two", "markMcpAdapterInitialized", { configuredMcpServers: { b: server, a: server }, hasInjectedMcpPort: true, mcpEnabled: false, trustedMcpServerCount: 1 }],
  ["runtime", "markRuntimeConstructed", { hasInjectedModelAdapter: true, sessionId: "s2" }],
  ["complete", "completeAppStartup", { sessionId: "s2", workingDirectory: "/w" }],
];
for (const [name, call, input] of calls) {
  const { events, logger } = recorder();
  clock = [5];
  marks[call]({ ...input, startupTimer: new StartupTimer(logger, base, 0) });
  say({ kind: "marks", case: name, call, input, events });
}

// Files of a case.
const json = (value: unknown) => JSON.stringify(value);
const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
type Files = Record<string, string>;
const enter = (name: string, files: Files) => {
  place = join(SCRATCH, name);
  for (const path of ["entry/main.js", "work/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
};
const leave = () => { process.chdir(HERE); process.argv[1] = ARGV1; };
const U = "user/config.json", W = "work/PROJECTDIR/config.json";
const configOf = (env: Json, project: boolean) =>
  createConfig({
    env, userConfigPath: join(place, U), workingDirectory: join(place, "work"),
    ...(project ? { projectConfigPath: join(place, "own.json") } : {}),
  });

// The configuration.
const permission = (allowedTools: string[], disallowedTools: string[]) => ({ permission: { allowedTools, disallowedTools } });
const configs: Record<string, { files?: Files; env?: Json; project?: boolean; mode?: string }> = {
  "config-nothing": {},
  "config-user": { files: { [U]: json(permission(["Read", "Bash"], ["Write"])) }, mode: "plan" },
  "config-project": { files: { [W]: json(permission(["Read"], ["Write", "Edit"])) }, mode: "yolo" },
  "config-both": { files: { [U]: json(permission(["Read"], [])), [W]: json({ ui: { locale: "en-US" } }) }, mode: "edit" },
  "config-own-project-file": { files: { "own.json": json(permission([], ["Edit"])) }, project: true },
  "config-environment": { env: { ZCODE_MAX_TOOL_CONCURRENCY: "3" } },
  "config-other-environment": { env: { PATH: "/bin" } },
  "config-broken-user": { files: { [U]: "{" } },
};
for (const [name, { files = {}, env = {}, project = false, mode = "build" }] of Object.entries(configs)) {
  enter(name, files);
  const { events, logger } = recorder();
  const configResult = configOf(env, project);
  clock = [5];
  marks.markConfigurationLoaded({ configResult, startupTimer: new StartupTimer(logger, base, 0) });
  marks.debugRuntimeConfigResolved({ configResult, logger, runtimeConfig: { mode } });
  leave();
  say({ kind: "config", case: name, files, env, project, mode, events });
}

// The plugins.
const M = ".zcode-plugin/plugin.json";
const plugin = (dir: string, name: string, manifest: Json = {}, more: Files = {}): Files => ({
  [`${dir}/${M}`]: json({ name, version: "1.0.0", ...manifest }), ...Object.fromEntries(Object.entries(more).map(([path, text]) => [`${dir}/${path}`, text])),
});
const bundled = (name: string, manifest: Json = {}, more: Files = {}) => plugin(`entry/packages/${name}-plugin`, name, { version: "0.1.0", ...manifest }, more);
const skill = (name: string) => `---\nname: ${name}\ndescription: about ${name}\n---\nbody\n`;
const config = (plugins: Json): Files => ({ [U]: json({ plugins }) });
const hook = { type: "command", command: "true" };
const full = plugin("p", "full", {
  mcpServers: { one: { command: "c" }, two: { command: "d" } },
  hooks: { PreToolUse: [{ matcher: "a", hooks: [hook, hook] }, { matcher: "b", hooks: [hook] }], Stop: [{ hooks: [hook] }] },
}, { "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" });
const OFFICIAL = "zcode-plugins-official";
const visualize = { ...plugin("v", "visualize", {}, { "skills/visualize/SKILL.md": skill("visualize"), "skills/other/SKILL.md": skill("other") }), ...config({ enabledPlugins: { [`visualize@${OFFICIAL}`]: true } }) };
const plugins: Record<string, { files?: Files; options?: Json; env?: Json }> = {
  "plugins-nothing": {},
  "plugins-full": { files: { ...full, ...config({ dirs: ["SCRATCH/p"] }) } },
  "plugins-one-off": { files: { ...full, ...plugin("q", "other", {}, { "skills/t/SKILL.md": skill("t") }), ...config({ dirs: ["SCRATCH/p", "SCRATCH/q"], enabledPlugins: { "full@inline": false } }) } },
  "plugins-switched-off": { files: { ...full, ...config({ enabled: false, dirs: ["SCRATCH/p"] }) } },
  "plugins-diagnostic": { files: config({ dirs: ["SCRATCH/none"] }) },
  "plugins-storage": { files: { ...bundled("skill-creator", {}, { "skills/skill-creator/SKILL.md": skill("skill-creator") }) }, options: { pluginStorageRoot: "SCRATCH/own" } },
  "plugins-on-by-default": { files: { ...bundled("skill-creator", {}, { "skills/skill-creator/SKILL.md": skill("skill-creator") }), ...bundled("android-emulator", {}, { "skills/a/SKILL.md": skill("a") }) } },
  "plugins-suppressed": { files: { ...bundled("skill-creator"), ...config({ suppressedBuiltins: [`skill-creator@${OFFICIAL}`] }) } },
  "plugins-roots": { files: plugin("q", "other", {}, { "skills/t/SKILL.md": skill("t") }), options: { officialPluginRoots: ["SCRATCH/q", "SCRATCH/q"] } },
  "plugins-visualize-incomplete": { files: bundled("visualize", {}, { "skills/visualize/SKILL.md": skill("visualize") }) },
  "plugins-visualize-out": { files: visualize, options: { officialPluginRoots: ["SCRATCH/v"] } },
  "plugins-visualize-false": { files: visualize, options: { officialPluginRoots: ["SCRATCH/v"], includeVisualize: false } },
  "plugins-visualize-in": { files: visualize, options: { officialPluginRoots: ["SCRATCH/v"], includeVisualize: true } },
  "plugins-unreadable-store": { files: { "store/cli/plugins/installed_plugins.json/x": "x" } },
};
for (const [name, { files = {}, options = {}, env = {} }] of Object.entries(plugins)) {
  enter(name, files);
  const { events, logger } = recorder();
  const configResult = configOf(env, false);
  clock = [5];
  const row: Json = { kind: "plugins", case: name, files, options, events };
  try {
    row.value = marks.resolveStartupPlugins({
      cliStorageRoot: join(place, "store/cli"), configResult, env, logger, options: JSON.parse(real(json(options))),
      startupTimer: new StartupTimer(logger, base, 0), workingDirectory: join(place, "work"),
    });
  } catch (error: Json) { row.error = String(error?.message); }
  leave();
  say(row);
}
fs.writeFileSync(`${HERE}/lanes/t23/startup_marks_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
process.exit(0);
