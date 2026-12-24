// Lane t23 run 12: the second half of the ORIGINAL's bootstrap/src/plugins.ts (install, uninstall,
// update, restore, configure, reset, the checks, the details), over small trees. The rows "steps"
// have the form plugins_views_probe.ts describes, with these operations:
//   resolve | overview (as there), install | uninstall | refresh (updateZCodeMarketplacePlugin) |
//   check-path (validateZCodePluginPath) | restore | configure | reset | check
//   (validateZCodePlugin) | describe. `abort: true` gives a signal that is aborted already;
//   `lock: true` gives `describe` a withWriteLock, and its value is then { locks, described }.
// TMPDIR is SCRATCH/temporary, HOME is SCRATCH/home, DATAROOT the name of the data root. Every tree whose operation reads the marketplaces holds records for
// both default ids. No network. Masks as in plugins_views_probe.ts, and `-src-RANDOM`.
// The record is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugins_changes_probe.ts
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
    // bun's homedir() keeps the home the process was started with.
    build.onLoad({ filter: /adapters\/dist\/config\/file-config\.adapter\.js$/ }, async ({ path }) => {
      changed.push("home");
      return { contents: (await Bun.file(path).text()).replaceAll("homedir()", "process.env.HOME"), loader: "js" };
    });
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
for (const name of ["home", "bundled-plugins.ts", "official-plugin-definitions.ts", "index.js", "plugin-components.js", "scan.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const RUN = 4;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugins-changes-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID").replace(/\.stage-[A-Za-z0-9_-]+/g, ".stage-RANDOM")
    .replace(/\.zcodium(?=[/\\"])/g, "DATAROOT").replace(/-src-[A-Za-z0-9]{6}/g, "-src-RANDOM")
    .replace(/20(2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "NOW");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const json = (value: unknown) => JSON.stringify(value);
const M = ".zcode-plugin/plugin.json";
const U = "user/config.json";
const W = "work/PROJECTDIR/config.json";
const OFFICIAL = "zcode-plugins-official", CLAUDE = "claude-plugins-official";
const T = "2025-01-01T00:00:00.000Z";
type Files = Record<string, string>;
const directory = (path: string) => ({ source: "directory", path: `SCRATCH/${path}` });
const plugin = (dir: string, name: string, manifest: Json = {}, more: Files = {}): Files => ({
  [`${dir}/${M}`]: json({ name, version: "1.0.0", ...manifest }), ...Object.fromEntries(Object.entries(more).map(([path, text]) => [`${dir}/${path}`, text])),
});
const record = (id: string, source: Json, more: Json = {}) => ({ id, source, name: id, addedAt: T, pluginCount: 0, ...more });
const defaults = [record(OFFICIAL, directory("none"), { description: "bundled" }), record(CLAUDE, { source: "github", repo: "anthropics/claude-plugins-official" })];
const known = (...records: Json[]): Files => ({ "store/known_marketplaces.json": json({ version: 1, marketplaces: records }) });
const KNOWN = known(...defaults);
const MK = known(...defaults, record("mk", directory("m")));
const config = (plugins: Json, more: Json = {}): Files => ({ [U]: json({ plugins, ...more }) });
const work = (plugins: Json): Files => ({ [W]: json({ plugins }) });
const catalog = (id: string, plugins: Json[]): Files => ({ [`store/marketplaces/${id}/marketplace.json`]: json({ name: id, plugins }) });
const market = (path: string, name: string, plugins: Json[]): Files => ({ [`${path}/marketplace.json`]: json({ name, plugins }) });
const owned = (name: string, marketplace: string, more: Json = {}) => ({ id: `${name}@${marketplace}`, name, marketplace, version: "1.0.0", installPath: `SCRATCH/store/cache/${marketplace}/${name}/1.0.0`, installedAt: T, scope: "user", ...more });
const installed = (...plugins: Json[]): Files => ({ "store/installed_plugins.json": json({ version: 1, plugins }) });
const bundled = (name: string, version: string, manifest: Json = {}, more: Files = {}) => plugin(`entry/packages/${name}-plugin`, name, { version, ...manifest }, more);
const DROID = `android-emulator@${OFFICIAL}`, CUA = `computer-use@${OFFICIAL}`;
const HELPER = { env: { ZCODE_CUA_PRODUCT_HELPER: "1" } };
const skill = (name: string) => `---\nname: ${name}\ndescription: about ${name}\n---\nbody\n`;
const declared = (sources: Record<string, Json>) => ({ extraKnownMarketplaces: Object.fromEntries(Object.entries(sources).map(([id, source]) => [id, { source }])) });
const entry = (name: string, more: Json = {}) => ({ name, source: `./${name}`, ...more });
const A = { ...market("m", "mk", [entry("a")]), ...plugin("m/a", "a", { description: "about a" }, { "skills/s/SKILL.md": skill("s") }) };
const OWNED_A = { ...installed(owned("a", "mk")), ...plugin("store/cache/mk/a/1.0.0", "a"), "store/data/a-mk/note": "kept" };
type Step = [string, Json?];
const on = (pluginName: string, more: Json = {}): Json => ({ marketplace: "mk", pluginName, ...more });

const cases: Record<string, { files?: Files; steps: Step[] }> = {
  // Installing.
  "install": {
    files: { ...MK, ...A },
    steps: [["install", on("a", { dryRun: true })], ["install", on("a", { abort: true })], ["install", on("a")], ["install", on("a", { scope: "workspace" })], ["install", on("none")], ["install", on("none", { dryRun: true })], ["install", { marketplace: "gone", pluginName: "a" }], ["install", { marketplace: "gone", pluginName: "a", dryRun: true }], ["overview"]],
  },
  "install-choice": { files: { ...MK, ...A, ...config({ enabledPlugins: { "a@mk": false }, options: { "a@mk": { x: 1 } } }, { other: true }) }, steps: [["install", on("a")], ["install", on("a")]] },
  "install-default-config": { files: { ...MK, ...A, ...config({ enabledPlugins: { "a@mk": false } }) }, steps: [["install", on("a", { skipUserConfig: true })], ["install", on("a", { skipUserConfig: true })]] },
  "install-choice-workspace": { files: { ...MK, ...A, ...work({ enabledPlugins: { "a@mk": false } }) }, steps: [["install", on("a", { scope: "workspace" })]] },
  "install-broken-config": { files: { ...MK, ...A, [U]: "{ nope" }, steps: [["install", on("a")]] },
  "install-dependencies": {
    files: {
      ...MK, ...catalog(OFFICIAL, [entry("far")]),
      ...market("m", "mk", [entry("top", { dependencies: ["leaf"] }), entry("leaf"), entry("lost", { dependencies: ["nobody"] }), entry("ring", { dependencies: ["ring2"] }), entry("ring2", { dependencies: ["ring"] }), entry("cross", { dependencies: [`far@${OFFICIAL}`] }), entry("npm", { source: { source: "npm", package: "x" } }), entry("out", { source: "../out" }), entry("empty"), entry("bad")]),
      ...plugin("m/top", "top"), ...plugin("m/leaf", "leaf"), ...plugin("m/lost", "lost"), ...plugin("out", "out"), ...plugin("m/ring", "ring"), ...plugin("m/ring2", "ring2"), ...plugin("m/cross", "cross"), "m/empty/readme": "x", [`m/bad/${M}`]: "{ nope",
      ...config({ enabledPlugins: { "leaf@mk": false } }),
    },
    steps: [["install", on("top")], ...["lost", "ring", "cross", "npm", "out", "empty", "bad"].flatMap((name): Step[] => [["install", on(name)], ["install", on(name, { dryRun: true })]])],
  },
  "install-declared": {
    files: {
      ...known(...defaults, record("moved", directory("old")), record("kept", directory("user/k"))),
      ...market("user/n", "new", [entry("a")]), ...plugin("user/n/a", "a"), ...market("user/k", "kept", [entry("a")]), ...plugin("user/k/a", "a"), ...market("user/w", "other-name", [entry("a")]),
      ...config(declared({ new: { source: "directory", path: "n" }, moved: directory("elsewhere"), kept: { source: "directory", path: "k" }, wrong: { source: "directory", path: "w" }, lost: { source: "directory", path: "lost" } })),
    },
    steps: [...["moved", "new", "kept", "wrong", "lost"].flatMap((marketplace): Step[] => [["install", { marketplace, pluginName: "a", dryRun: true }], ["install", { marketplace, pluginName: "a" }]]), ["install", { marketplace: "new", pluginName: "a", dryRun: true }], ["install", { marketplace: "new", pluginName: "b" }]],
  },
  // A source of a kind that cannot be installed, and one no marketplace may have.
  "install-declared-odd": {
    files: { ...KNOWN, ...market("n", "new", [entry("a")]), ...plugin("n/a", "a"), ...config(declared({ new: directory("n"), odd: { source: "npm", package: "x" } })) },
    steps: [["install", { marketplace: "new", pluginName: "a", dryRun: true }], ["install", { marketplace: "new", pluginName: "a" }], ["install", { marketplace: "odd", pluginName: "a" }]],
  },
  "install-declared-pattern": {
    files: { ...KNOWN, ...config(declared({ pattern: { source: "hostPattern", hostPattern: "x" } })) },
    steps: [["install", { marketplace: "pattern", pluginName: "a", dryRun: true }], ["install", { marketplace: "pattern", pluginName: "a" }]],
  },
  "install-official": {
    files: { ...known(record(OFFICIAL, directory("o")), defaults[1]!), ...market("o", OFFICIAL, [entry("docs"), entry("android-emulator")]), ...plugin("o/docs", "docs"), ...plugin("o/android-emulator", "android-emulator"), ...config({ suppressedBuiltins: [`docs@${OFFICIAL}`, DROID, "x@y"] }) },
    steps: [["install", { marketplace: OFFICIAL, pluginName: "docs" }], ["install", { marketplace: OFFICIAL, pluginName: "android-emulator" }]],
  },
  "install-suppressed": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0", { description: "droid" }, { "commands/c.md": "c" }), ...catalog(OFFICIAL, [entry("android-emulator", { source: "filesystem" }), entry("docs", { source: "sea" })]), ...config({ suppressedBuiltins: [DROID, `docs@${OFFICIAL}`] }) },
    steps: [["install", { marketplace: OFFICIAL, pluginName: "android-emulator", dryRun: true }], ["install", { marketplace: OFFICIAL, pluginName: "android-emulator" }], ["install", { marketplace: OFFICIAL, pluginName: "android-emulator" }], ["install", { marketplace: OFFICIAL, pluginName: "docs" }]],
  },
  "install-suppressed-off": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0"), ...catalog(OFFICIAL, [entry("android-emulator", { source: "filesystem" })]), ...config({ enabled: false, suppressedBuiltins: [DROID] }) },
    steps: [["install", { marketplace: OFFICIAL, pluginName: "android-emulator" }]],
  },
  "install-suppressed-computer": {
    files: { ...KNOWN, ...bundled("computer-use", "0.1.0"), ...catalog(OFFICIAL, [entry("computer-use", { source: "filesystem" })]), ...config({ suppressedBuiltins: [CUA] }) },
    steps: [["install", { marketplace: OFFICIAL, pluginName: "computer-use" }], ["install", { marketplace: OFFICIAL, pluginName: "computer-use", ...HELPER }]],
  },
  // Uninstalling.
  "uninstall": { files: { ...MK, ...OWNED_A, ...config({ enabledPlugins: { "a@mk": true, "b@mk": true }, options: { "a@mk": { x: 1 } }, suppressedBuiltins: ["a@mk", "x@y"] }) }, steps: [["uninstall", { pluginId: "a@mk" }], ["uninstall", { pluginId: "a@mk" }]] },
  "uninstall-keep-data": { files: { ...MK, ...OWNED_A }, steps: [["uninstall", { pluginName: "a", marketplace: "mk", keepData: true }]] },
  "uninstall-keep-cache": { files: { ...MK, ...OWNED_A }, steps: [["uninstall", { pluginId: "a@mk", removeCache: false }]] },
  "uninstall-nothing": { files: KNOWN, steps: [["uninstall"], ["uninstall", { pluginName: "a" }], ["uninstall", { pluginId: "", marketplace: "mk" }], ["uninstall", { pluginId: "a@mk" }], ["uninstall", { pluginId: "a" }], ["uninstall", { pluginId: "x@y", pluginName: "a", marketplace: "mk" }]] },
  "uninstall-bundled": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0", { description: "droid" }), [`store/data/android-emulator-${OFFICIAL}/note`]: "data", ...config({ enabledPlugins: { [DROID]: true }, options: { [DROID]: { x: 1 } } }) },
    steps: [["uninstall", { pluginId: DROID }], ["uninstall", { pluginId: DROID }], ["restore", { pluginId: DROID }], ["uninstall", { pluginId: DROID, keepData: true }], ["overview"]],
  },
  "uninstall-bundled-keep-data": { files: { ...KNOWN, ...bundled("android-emulator", "0.1.0"), [`store/data/android-emulator-${OFFICIAL}/note`]: "data" }, steps: [["uninstall", { pluginId: DROID, keepData: true }]] },
  "uninstall-official-installed": {
    files: { ...KNOWN, ...bundled("android-emulator", "0.1.0"), ...installed(owned("android-emulator", OFFICIAL, { version: "9.0.0", installPath: `SCRATCH/store/cache/${OFFICIAL}/android-emulator/9.0.0` })), ...plugin(`store/cache/${OFFICIAL}/android-emulator/9.0.0`, "android-emulator", { version: "9.0.0" }), ...config({ suppressedBuiltins: [DROID] }) },
    steps: [["uninstall", { pluginId: DROID }]],
  },
  // Updating.
  "refresh": {
    files: { ...known(...defaults, record("mk", directory("m")), record("lost", directory("lost"))), ...market("m", "mk", [entry("a", { version: "2.0.0" })]), ...plugin("m/a", "a", { version: "2.0.0" }), ...installed(owned("a", "mk", { scope: "workspace" }), owned("b", "mk"), owned("c", "lost"), owned("d", "away")), ...plugin("store/cache/mk/a/1.0.0", "a"), ...config({ enabledPlugins: { "a@mk": false } }) },
    steps: [["refresh", { pluginId: "a@mk", abort: true }], ["refresh", { pluginId: "a@mk" }], ["refresh", { pluginId: "a@mk" }], ["refresh", { pluginId: "b@mk" }], ["refresh", { pluginId: "c@lost" }], ["refresh", { pluginId: "d@away" }], ["refresh", { pluginId: "none@mk" }], ["refresh", { pluginId: "a" }]],
  },
  "refresh-declared": {
    files: { ...known(...defaults, record("moved", directory("old"))), ...market("n", "new", [entry("a", { version: "2.0.0" })]), ...plugin("n/a", "a", { version: "2.0.0" }), ...installed(owned("a", "moved"), owned("a", "new")), ...config(declared({ moved: directory("elsewhere"), new: directory("n") })) },
    steps: [["refresh", { pluginId: "a@moved" }], ["refresh", { pluginId: "a@new" }]],
  },
  // Checking a directory.
  "check-path": {
    files: { ...A, ...market("dup", "dup", [entry("a"), entry("a"), entry("none")]), ...plugin("dup/a", "a"), "empty/readme": "x", [`bad/${M}`]: "{ nope", [`nameless/${M}`]: "{}", "badmarket/marketplace.json": "[]", file: "x", ...plugin("wide", "wide", { mcpServers: "./none.json", hooks: "../out.json", skills: "./none" }) },
    steps: ["m/a", "m", "./m/a/", "dup", "empty", "bad", "nameless", "badmarket", "file", "none", "wide", ""].map((path): Step => ["check-path", { path }]).concat([["check-path", { path: "m", abort: true }], ["check-path", { path: "SCRATCH/m/a" }]]),
  },
  // Restoring.
  "restore": {
    files: { ...bundled("android-emulator", "0.1.0"), ...config({ suppressedBuiltins: ["x@y", DROID, CUA], enabledPlugins: { [DROID]: false } }) },
    steps: [["restore", { pluginId: "none" }], ["restore", { pluginId: DROID }], ["restore", { pluginId: DROID }], ["restore", { pluginId: CUA }], ["restore", { pluginId: CUA, env: { ZCODE_CUA_PRODUCT_HELPER: "0" } }], ["restore", { pluginId: CUA, ...HELPER }]],
  },
  "restore-no-config": { files: bundled("android-emulator", "0.1.0"), steps: [["restore", { pluginId: DROID }]] },
  "restore-broken-config": { files: { [U]: "{ nope" }, steps: [["restore", { pluginId: DROID }]] },
  // The options.
  "configure": {
    files: { ...plugin("p", "same"), ...plugin("q", "other"), ...config({ dirs: ["SCRATCH/p", "SCRATCH/q"], options: { "same@inline": { old: 1, gone: 2 } } }) },
    steps: [
      ["configure", { pluginId: " same ", options: { b: "text", 2: 2, 1: true, none: null, list: [1], record: {} }, clearOptionKeys: [" gone ", "", " ", "gone", "b"] }], ["configure", { pluginId: "same@inline", options: {}, clearOptionKeys: ["old", "b", "1", "2"] }], ["configure", { pluginId: "same", options: { x: 1.5 }, dryRun: true }],
      ["configure", { pluginId: "same", options: { x: 1.5 }, scope: "workspace" }], ["configure", { pluginId: "other", options: { y: "" }, scope: "workspace", projectConfigPath: "SCRATCH/work/../work/PROJECTDIR/config.json" }], ["configure", { pluginId: "none", options: { x: 1 } }], ["configure", { pluginId: "none", options: {}, dryRun: true }], ["configure", { pluginId: "other", options: {}, scope: "user" }],
      ["reset", { pluginId: "same@inline", scope: "workspace" }], ["reset", { pluginId: "same@inline", scope: "user" }], ["reset", { pluginId: "none" }],
    ],
  },
  "reset": {
    files: { ...config({ enabledPlugins: { "a@m": true, "b@m": false }, options: { "a@m": { x: 1 } } }), ...work({ enabledPlugins: { "a@m": false }, options: { "a@m": { x: 2 } } }) },
    steps: [["reset", { pluginId: "a@m", scope: "workspace" }], ["reset", { pluginId: "a@m", scope: "workspace" }], ["reset", { pluginId: "a@m" }], ["reset", { pluginId: "a@m" }], ["reset", { pluginId: "a" }]],
  },
  "reset-no-files": { steps: [["reset", { pluginId: "a@m" }], ["reset", { pluginId: "a@m", scope: "workspace" }]] },
  // Checking a marketplace, or a plugin of one.
  "check": {
    files: { ...MK, ...market("m", "mk", [entry("a"), entry("bad"), entry("lost", { dependencies: ["nobody"] }), entry("npm", { source: { source: "npm", package: "x" } })]), ...plugin("m/a", "a"), ...plugin("m/lost", "lost"), [`m/bad/${M}`]: "{ nope", "broken/marketplace.json": "{ nope" },
    steps: [["check"], ["check", { marketplace: "mk" }], ["check", { pluginName: "a" }], ["check", { source: "SCRATCH/m" }], ["check", { source: "SCRATCH/broken" }], ["check", { source: "SCRATCH/none" }], ["check", { source: "not a source" }], ["check", { source: "SCRATCH/m", marketplace: "gone", pluginName: "a" }], ...["a", "bad", "lost", "npm", "none"].map((name): Step => ["check", on(name)]), ["check", { marketplace: "gone", pluginName: "a" }], ["check", { source: "", marketplace: "mk", pluginName: "a" }]],
  },
  "check-lost": { files: known(...defaults, record("lost", directory("lost"))), steps: [["check", { marketplace: "lost", pluginName: "a" }]] },
  // The details.
  "describe": {
    files: { ...MK, ...A, [`m/bad/${M}`]: "{ nope", ...market("m", "mk", [entry("a"), entry("bad")]), ...plugin("m/a", "a", { author: { name: "N" }, homepage: "https://h.test/", commands: "./commands" }, { "commands/c.md": "---\ndescription: about c\n---\nc" }) },
    steps: [["describe", on("a", { lock: true })], ["describe", on("a", { lock: true })], ["describe", on("bad")], ["describe", on("none")], ["describe", { marketplace: "gone", pluginName: "a", lock: true }], ["install", on("a")], ["describe", on("a", { lock: true })]],
  },
  "describe-no-lock": { files: { ...MK, ...A }, steps: [["describe", on("a")]] },
};

const dump = (root: string, prefix = "", tree: Json = {}): Json => {
  for (const name of fs.readdirSync(root).sort()) {
    const full = join(root, name);
    if (fs.lstatSync(full).isDirectory()) { tree[prefix + name] = null; dump(full, `${prefix}${name}/`, tree); } else tree[prefix + name] = fs.readFileSync(full, "utf8");
  }
  return tree;
};
const describe = async ({ lock, ...input }: Json) => {
  if (!lock) return p.describeZCodePlugin(input);
  let locks = 0;
  const described = await p.describeZCodePlugin({ ...input, withWriteLock: (write: () => Json) => { locks += 1; return write(); } });
  return { locks, described };
};
const operations: Record<string, (options: Json) => Json> = {
  resolve: p.resolveZCodePlugins, overview: p.getZCodePluginsOverview, install: p.installZCodeMarketplacePlugin, uninstall: p.uninstallZCodeMarketplacePlugin,
  refresh: p.updateZCodeMarketplacePlugin, "check-path": p.validateZCodePluginPath, restore: p.restoreBuiltinPlugin, configure: p.configureZCodePlugin,
  reset: p.resetZCodePluginConfig, check: p.validateZCodePlugin, describe,
};
let count = 0;
for (const [name, { files = {}, steps }] of Object.entries(cases)) {
  place = join(SCRATCH, name);
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
  for (const path of ["entry/main.js", "work/readme", "temporary/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  process.env.TMPDIR = join(place, "temporary");
  process.env.HOME = join(place, "home");
  const rows: Json[] = [];
  for (const [op, options = {}] of steps) {
    count += 1;
    const { abort, ...live } = { pluginStorageRoot: "SCRATCH/store", userConfigPath: `SCRATCH/${U}`, workingDirectory: "SCRATCH/work", env: {}, ...options };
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
fs.writeFileSync(`${HERE}/lanes/t23/plugins_changes_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${count} operations, ${LOG.join("\n").length} characters`);
process.exit(0);
