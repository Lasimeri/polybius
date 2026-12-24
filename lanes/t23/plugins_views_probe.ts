// Lane t23 run 11: the first half of the ORIGINAL's bootstrap/src/plugins.ts (what is there, on
// and off, the marketplaces), over small trees. One JSON object per line:
//   kind "steps": { case, files, steps: [ { op, options, value | error, changes } ] }
//     files: path below the case's directory -> text.
//     op: resolve | overview | list | enable | add | remove | update, each with `options`; the
//     probe adds pluginStorageRoot SCRATCH/store, userConfigPath SCRATCH/user/config.json,
//     workingDirectory SCRATCH/work and env {} where a step names none (null: left out).
//     changes: what the step changed below the case's directory: path -> text | null (a new
//     directory) | false (gone).
//   kind "workspace": isWorkspacePluginConfigPath; kind "targets": resolveMarketplaceRefreshTargetIds.
// The script of the program is SCRATCH/entry/main.js: bundled plugins are fixtures of the case.
// Every tree with a marketplace operation holds records for both default ids, so that no default
// record is added (the port has no record for the vendor's marketplace). No network.
// SCRATCH = the case's directory, PROJECTDIR = the name of the project's directory, EXEC =
// process.execPath, NOW, UUID, `.stage-RANDOM`. The author link of the definitions is taken out.
// The record is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugins_views_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
Bun.plugin({
  name: "directories of the case, sorted names, no author link",
  setup(build) {
    // bun has no `node:sea`, and its stub (lanes/t3/sea_stub.ts) is not found from a plugin's files.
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
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const p = await import(`${SRC}/plugins.ts`);
for (const name of ["bundled-plugins.ts", "official-plugin-definitions.ts", "index.js", "plugin-components.js", "scan.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugins-views-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID").replace(/\.stage-[A-Za-z0-9_-]+/g, ".stage-RANDOM")
    .replace(/20(2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "NOW");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const json = (value: unknown) => JSON.stringify(value);
const M = ".zcode-plugin/plugin.json";
const U = "user/config.json";
const W = "work/PROJECTDIR/config.json";
const K = "store/known_marketplaces.json";
const OFFICIAL = "zcode-plugins-official", CLAUDE = "claude-plugins-official";
const T = "2025-01-01T00:00:00.000Z";
type Files = Record<string, string>;
const directory = (path: string) => ({ source: "directory", path: `SCRATCH/${path}` });
const plugin = (dir: string, name: string, manifest: Json = {}, more: Files = {}): Files => ({
  [`${dir}/${M}`]: json({ name, version: "1.0.0", ...manifest }), ...Object.fromEntries(Object.entries(more).map(([path, text]) => [`${dir}/${path}`, text])),
});
const record = (id: string, source: Json, more: Json = {}) => ({ id, source, name: id, addedAt: T, pluginCount: 0, ...more });
const defaults = [record(OFFICIAL, directory("none"), { description: "bundled" }), record(CLAUDE, { source: "github", repo: "anthropics/claude-plugins-official" })];
const known = (...records: Json[]): Files => ({ [K]: json({ version: 1, marketplaces: records }) });
const KNOWN = known(...defaults);
const config = (plugins: Json, more: Json = {}): Files => ({ [U]: json({ plugins, ...more }) });
const work = (plugins: Json): Files => ({ [W]: json({ plugins }) });
const catalog = (id: string, plugins: Json[], more: Json = {}): Files => ({ [`store/marketplaces/${id}/marketplace.json`]: json({ name: id, plugins, ...more }) });
const market = (path: string, name: string, plugins: Json[], more: Json = {}): Files => ({ [`${path}/marketplace.json`]: json({ name, plugins, ...more }) });
const owned = (name: string, marketplace: string, more: Json = {}) => ({ id: `${name}@${marketplace}`, name, marketplace, version: "1.0.0", installPath: `SCRATCH/installed/${name}`, installedAt: T, scope: "user", ...more });
const installed = (...plugins: Json[]): Files => ({ "store/installed_plugins.json": json({ version: 2, plugins }) });
const bundled = (name: string, version: string, manifest: Json = {}, more: Files = {}) => plugin(`entry/packages/${name}-plugin`, name, { version, ...manifest }, more);
const DROID = `android-emulator@${OFFICIAL}`, LEGACY = `restore-legacy-sessions@${OFFICIAL}`, CUA = `computer-use@${OFFICIAL}`;
const skill = (name: string) => `---\nname: ${name}\ndescription: about ${name}\n---\nbody\n`;
const declared = (sources: Record<string, Json>) => ({ extraKnownMarketplaces: Object.fromEntries(Object.entries(sources).map(([id, source]) => [id, { source }])) });
type Step = [string, Json?];
const two = { ...plugin("p", "same"), ...plugin("q", "other") };

const cases: Record<string, { files?: Files; steps: Step[] }> = {
  // Finding, over the whole chain.
  "resolve-nothing": { steps: [["resolve"], ["list"]] },
  "resolve-bundled": {
    files: { ...bundled("android-emulator", "0.1.0", { description: "droid" }, { "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" }), ...bundled("restore-legacy-sessions", "0.1.0"), ...config({ enabledPlugins: { [DROID]: true } }) },
    steps: [["resolve"], ["resolve"], ["list"]],
  },
  "resolve-suppressed": { files: { ...bundled("android-emulator", "0.1.0"), ...config({ suppressedBuiltins: [DROID] }) }, steps: [["resolve"]] },
  "resolve-off": { files: { ...bundled("android-emulator", "0.1.0"), ...config({ enabled: false }) }, steps: [["resolve"]] },
  "resolve-roots": { files: { ...two, ...config({ dirs: ["SCRATCH/p"] }) }, steps: [["resolve", { officialPluginRoots: ["SCRATCH/q", "SCRATCH/q"] }]] },
  "resolve-storage": { files: { ...config({}, { storage: { dir: "SCRATCH/data" } }), ...bundled("android-emulator", "0.1.0") }, steps: [["resolve", { pluginStorageRoot: null }]] },
  "resolve-storage-cli": { files: { ...config({}, { storage: { dir: "SCRATCH/data/cli" } }), ...bundled("android-emulator", "0.1.0") }, steps: [["resolve", { pluginStorageRoot: null }]] },
  "resolve-configs": {
    files: { ...two, ...config({ dirs: ["SCRATCH/p"], enabledPlugins: { "same@inline": false } }), ...work({ dirs: ["SCRATCH/q"], enabledPlugins: { "same@inline": true } }), "own.json": json({ plugins: { dirs: ["SCRATCH/q"] } }) },
    steps: [["resolve"], ["resolve", { skipUserConfig: true }], ["resolve", { projectConfigPath: "SCRATCH/own.json" }], ["resolve", { workingDirectory: "SCRATCH" }], ["resolve", { workingDirectory: null }]],
  },
  "resolve-broken-installs": { files: { "store/installed_plugins.json/x": "x" }, steps: [["resolve"], ["overview"]] },
  // The names the store shows.
  "list-names": {
    files: { ...known(...defaults, record("m", directory("m")), record("gone", directory("gone"))), ...catalog("m", [{ name: "a", source: "./a", displayName: "A", category: "c" }, { name: "b", source: "./b" }]), ...catalog(OFFICIAL, [{ name: "android-emulator", source: "./x", displayName: "Named" }, { name: "new", source: "./y", displayName: "New" }]) },
    steps: [["list"]],
  },
  // The overview.
  "overview-empty": { files: KNOWN, steps: [["overview"]] },
  "overview-bundled": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0", { description: "droid" }), ...plugin("entry/packages/node-repl-host", "node-repl-host", { version: "0.6.1" }, { "dist/mcp/server.js": "s" }) },
    steps: [["overview"], ["overview"]],
  },
  "overview-catalogs": {
    files: {
      ...known(...defaults, record("m", directory("m"), { name: "Market", description: "D", lastUpdated: T, pluginCount: 9, lastRefreshFailure: { code: "plugin_archive_fetch_failed", failedAt: T, message: "failed" } }), record("empty", directory("e"), { description: "", pluginCount: 4 })),
      ...catalog("m", [
        { name: "a", source: "./a", version: "2.0.0", description: "about a", displayName: "A", skills: [], agents: 1, commands: null, hooks: {}, mcpServers: {}, lspServers: {}, componentTypes: ["ui", "x"] },
        { name: "b", source: { source: "github", repo: "o/r", sha: "0123456789abcdef0123456789abcdef01234567" }, description: "", version: "" }, { name: "c", source: "./c", componentTypes: "ui" }, { name: "node-repl-host", source: "./n" },
      ], { featured: ["a", "b"] }),
    },
    steps: [["overview"]],
  },
  "overview-installed": {
    files: {
      ...known(...defaults, record("m", directory("m"))),
      ...catalog("m", [
        { name: "same", source: "./a", version: "1.0.0", displayName: "S" }, { name: "old", source: "./a", version: "2.0.0" }, { name: "sha", source: { source: "github", repo: "o/r", sha: "0123456789abcdef0123456789abcdef01234567" } }, { name: "both", version: "3.0.0", source: { source: "github", repo: "o/r", sha: "0123456789abcdef0123456789abcdef01234567" } }, { name: "word", source: "./a", version: "latest" }, { name: "bare", source: "./a" },
      ], { featured: [] }),
      ...plugin("installed/same", "same", { description: "about same", agents: "./agents", mcpServers: { s: { command: "x" } }, hooks: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } }, { "agents/a.md": "---\nname: a\ndescription: d\n---\nx", "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" }),
      ...plugin("installed/old", "old", { version: "1.5.0" }), ...plugin("installed/both", "both"), ...plugin("installed/word", "word"),
      ...installed(owned("same", "m"), owned("old", "m", { scope: "workspace" }), owned("sha", "m", { source: { source: "github", repo: "o/r", sha: "fedcba9876543210fedcba9876543210fedcba98" } }), owned("both", "m"), owned("word", "m"), owned("bare", "m"), owned("lost", "away", { installPath: "" })),
      ...config({ enabledPlugins: { "same@m": true, "old@m": false } }),
    },
    steps: [["overview"]],
  },
  "overview-restorable": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0"), ...config({ suppressedBuiltins: [CUA, DROID, `node-repl-host@${OFFICIAL}`, `docx@${OFFICIAL}`, "android-emulator@m", "nobody"] }) },
    steps: [["overview"], ["overview", { env: { ZCODE_CUA_PRODUCT_HELPER: "0" } }]],
  },
  "overview-declared": {
    files: {
      ...known(...defaults, record("same", directory("user/rel")), record("moved", directory("old"))), ...catalog("same", [{ name: "a", source: "./a" }]), ...catalog("moved", [{ name: "b", source: "./b" }]), ...catalog("new", [{ name: "c", source: "./c" }]),
      ...config(declared({ same: { source: "directory", path: "rel" }, moved: directory("elsewhere"), new: { source: "file", path: "../user/./x/marketplace.json" }, git: { source: "github", repo: "o/r" }, [OFFICIAL]: directory("mine"), [CLAUDE]: { repo: "anthropics/claude-plugins-official", source: "github" } })),
    },
    steps: [["overview"]],
  },
  "overview-declared-official-missing": { files: { ...known(defaults[0]!, defaults[1]!), ...config(declared({ [OFFICIAL]: directory("none"), [CLAUDE]: directory("x") })) }, steps: [["overview"]] },
  // On and off.
  "enable-user": { files: { ...two, ...config({ dirs: ["SCRATCH/p", "SCRATCH/q"] }) }, steps: [["enable", { plugin: "same@inline", enabled: false }], ["enable", { plugin: " same ", enabled: true }], ["enable", { plugin: "other", enabled: true, scope: "user" }]] },
  "enable-workspace": {
    files: { ...two, ...config({ dirs: ["SCRATCH/p"] }) },
    steps: [["enable", { plugin: "same", enabled: false, scope: "workspace" }], ["enable", { plugin: "same", enabled: true, scope: "workspace" }], ["enable", { plugin: "same", enabled: true, scope: "workspace", projectConfigPath: "SCRATCH/work/../work/PROJECTDIR/config.json" }], ["enable", { plugin: "same", enabled: false, scope: "workspace", workingDirectory: "SCRATCH/work/./sub/.." }]],
  },
  "enable-errors": {
    files: { ...plugin("p", "same"), ...plugin("root", "same"), ...config({ dirs: ["SCRATCH/p"] }) },
    steps: [["enable", { plugin: "none", enabled: true }], ["enable", { plugin: "", enabled: true }], ["enable", { plugin: "same", enabled: true, officialPluginRoots: ["SCRATCH/root"] }], ["enable", { plugin: `same@${OFFICIAL}`, enabled: true, officialPluginRoots: ["SCRATCH/root"] }]],
  },
  "enable-no-user-file": { files: plugin("p", "same"), steps: [["enable", { plugin: "same", enabled: true, officialPluginRoots: ["SCRATCH/p"] }]] },
  "enable-broken-file": { files: { ...plugin("p", "same"), [U]: "{ nope" }, steps: [["enable", { plugin: "same", enabled: true, officialPluginRoots: ["SCRATCH/p"] }]] },
  // Marketplaces.
  "add": {
    files: { ...KNOWN, ...market("m", "mk", [{ name: "a", source: "./a" }, { name: "b", source: "./b" }], { description: "D", featured: ["a"] }) },
    steps: [["add", { source: "SCRATCH/m", dryRun: true }], ["add", { source: "SCRATCH/m" }], ["add", { source: "./m" }], ["add", { source: "" }], ["add", { source: "SCRATCH/none" }], ["add", { source: "SCRATCH/m", abort: true }], ["overview"], ["remove", { marketplace: "mk" }], ["remove", { marketplace: "mk" }]],
  },
  "add-sparse": {
    files: KNOWN,
    steps: [["add", { source: "o/r", dryRun: true, sparsePaths: [" a ", "", "b/c", "\ufeff"] }], ["add", { source: "https://git.test/o/r.git", dryRun: true, sparsePaths: ["a"] }], ["add", { source: "o/r", dryRun: true, sparsePaths: [" "] }], ["add", { source: "https://x.test/marketplace.json", dryRun: true, sparsePaths: ["a"] }], ["add", { source: "SCRATCH/m", dryRun: true, sparsePaths: ["a"] }]],
  },
  "update-one": {
    files: { ...known(...defaults, record("mk", directory("m")), record("gone", directory("gone"))), ...market("m", "mk", [{ name: "a", source: "./a" }]) },
    steps: [["update", { marketplace: "mk" }], ["update", { marketplace: "none" }], ["update", { marketplace: "gone" }], ["update", { marketplace: "mk" }]],
  },
  "update-declared": {
    files: {
      ...known(...defaults, record("moved", directory("old")), record("kept", directory("user/k"))), ...market("user/n", "new", [{ name: "a", source: "./a" }]), ...market("user/k", "kept", []), ...market("user/w", "other-name", []),
      ...config(declared({ new: { source: "directory", path: "n" }, moved: directory("elsewhere"), kept: { source: "directory", path: "k" }, wrong: { source: "directory", path: "w" }, lost: { source: "directory", path: "lost" } })),
    },
    steps: [["update", { marketplace: "moved" }], ["update", { marketplace: "kept" }], ["update", { marketplace: "wrong" }], ["update", { marketplace: "lost" }], ["update", { marketplace: "new", abort: true }], ["update", { marketplace: "new" }], ["update", { marketplace: "new" }]],
  },
  "update-all": {
    files: {
      ...known(record(OFFICIAL, directory("o")), record(CLAUDE, directory("c")), record("mk", directory("m"))), ...market("o", OFFICIAL, [{ name: "x", source: "./x" }]), ...market("c", CLAUDE, []), ...market("m", "mk", [{ name: "a", source: "./a" }]), ...market("user/n", "new", []),
      ...config(declared({ new: { source: "directory", path: "n" }, mk: directory("elsewhere") })),
    },
    steps: [["update"], ["overview"]],
  },
};

const dump = (root: string, prefix = "", tree: Json = {}): Json => {
  for (const name of fs.readdirSync(root).sort()) {
    const full = join(root, name);
    if (fs.lstatSync(full).isDirectory()) { tree[prefix + name] = null; dump(full, `${prefix}${name}/`, tree); } else tree[prefix + name] = fs.readFileSync(full, "utf8");
  }
  return tree;
};
const operations: Record<string, (options: Json) => Json> = {
  resolve: p.resolveZCodePlugins, overview: p.getZCodePluginsOverview, list: p.listZCodePlugins, enable: p.setZCodePluginEnabled,
  add: p.addZCodePluginMarketplace, remove: p.removeZCodePluginMarketplace, update: p.updateZCodePluginMarketplace,
};
for (const [name, { files = {}, steps }] of Object.entries(cases)) {
  place = join(SCRATCH, name);
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
  for (const path of ["entry/main.js", "work/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const rows: Json[] = [];
  for (const [op, options = {}] of steps) {
    const { abort, ...live } = { pluginStorageRoot: "SCRATCH/store", userConfigPath: `SCRATCH/${U}`, workingDirectory: "SCRATCH/work", env: {}, ...options };
    for (const key of Object.keys(live)) if (live[key] === null) delete live[key];
    const input = JSON.parse(real(json(live)));
    if (abort) input.abortSignal = AbortSignal.abort();
    const before = dump(place);
    const row: Json = { op, options };
    try { row.value = (await operations[op]!(input)) ?? null; } catch (error: Json) { row.error = String(error?.message); }
    const after = dump(place);
    row.changes = {};
    for (const path of Object.keys(before)) if (!(path in after)) row.changes[path] = false;
    for (const path of Object.keys(after)) if (!(path in before) || before[path] !== after[path]) row.changes[path] = after[path];
    rows.push(row);
  }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  say({ kind: "steps", case: name, files, steps: rows });
}
for (const platform of ["linux", "win32"])
  for (const path of ["/w/PROJECTDIR/config.json", "/w/PROJECTDIR/Config.json", "/w/PROJECTDIR/x/config.json", "PROJECTDIR/config.json", "/w/config.json", "/w/PROJECTDIR/config.json/", "C:\\w\\PROJECTDIR\\CONFIG.JSON", "C:/w/PROJECTDIR/config.json", "", "config.json"])
    say({ kind: "workspace", platform, path, value: p.isWorkspacePluginConfigPath(path.replaceAll("PROJECTDIR", ".zcode"), platform) });
for (const [declaredIds, knownIds, marketplace] of [[["a"], ["b", "c", "b"], undefined], [["a"], ["b"], "a"], [[], [], "x"], [["a"], [], ""], [[], ["c", "a"], undefined]] as Array<[string[], string[], string | undefined]>)
  say({ kind: "targets", declaredIds, knownIds, marketplace: marketplace ?? null, value: p.resolveMarketplaceRefreshTargetIds({ declaredIds, knownIds, marketplace }) });
fs.writeFileSync(`${HERE}/lanes/t23/plugins_views_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
process.exit(0);
