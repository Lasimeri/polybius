// Lane t23 run 12: the ORIGINAL's bootstrap/src/app/plugin-facade.ts, one session per row:
//   { case, files, appOptions, steps: [ { op, input, value | error, config } ] }
//     files: path below the case's directory -> text. The session's configuration is loaded once
//     from user/config.json, for the workspace SCRATCH/work; appOptions: what the app is given
//     (pluginStorageRoot SCRATCH/store and env {} where a case names none).
//     op: list | on | off | uninstall (input: the plugin) | write (input: a new text of
//     user/config.json, written by another program). config: the text of user/config.json after
//     the step, null without a file.
// Masks and loader as in plugins_changes_probe.ts. No network. The record is ASCII. The probe
// deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugin_facade_probe.ts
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
const CLI = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createPluginFacadeForApp } = await import(`${CLI}/bootstrap/src/app/plugin-facade.ts`);
const { createConfig } = await import(`${CLI}/adapters/dist/config/index.js`);
for (const name of ["bundled-plugins.ts", "official-plugin-definitions.ts", "index.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugin-facade-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR")
    .replace(/20(2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "NOW");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const json = (value: unknown) => JSON.stringify(value);
type Files = Record<string, string>;
const U = "user/config.json", W = "work/PROJECTDIR/config.json";
const OFFICIAL = "zcode-plugins-official", DROID = `android-emulator@${OFFICIAL}`;
const T = "2025-01-01T00:00:00.000Z";
const plugin = (dir: string, name: string, version = "1.0.0"): Files => ({ [`${dir}/.zcode-plugin/plugin.json`]: json({ name, version }) });
const config = (plugins: Json): Files => ({ [U]: json({ plugins }) });
const installed = (...ids: string[]): Files => ({
  "store/installed_plugins.json": json({ version: 1, plugins: ids.map((id) => {
    const [name, marketplace] = id.split("@");
    return { id, name, marketplace, version: "1.0.0", installPath: `SCRATCH/store/cache/${marketplace}/${name}/1.0.0`, installedAt: T, scope: "user" };
  }) }),
});
const DROID_FILES = plugin("entry/packages/android-emulator-plugin", "android-emulator", "0.1.0");
const OWN = { ...plugin("store/cache/mk/a/1.0.0", "a"), ...installed("a@mk") };
type Step = [string, string?];
const cases: Record<string, { files?: Files; appOptions?: Json; steps: Step[] }> = {
  "installed": { files: { ...OWN, ...config({ enabledPlugins: { "a@mk": false } }) }, steps: [["list"], ["on", "a"], ["list"], ["off", "a@mk"], ["list"], ["on", "a"], ["uninstall", "a@mk"], ["list"], ["uninstall", "a@mk"], ["on", "a"]] },
  "bundled": { files: { ...DROID_FILES, ...config({ enabledPlugins: { [DROID]: true } }) }, steps: [["list"], ["uninstall", DROID], ["list"], ["uninstall", DROID], ["on", DROID], ["list"]] },
  "official-installed": { files: { ...DROID_FILES, ...plugin(`store/cache/${OFFICIAL}/docs/1.0.0`, "docs"), ...installed(`docs@${OFFICIAL}`), ...config({ enabledPlugins: { [`docs@${OFFICIAL}`]: true }, suppressedBuiltins: ["x@y"] }) }, steps: [["list"], ["uninstall", `docs@${OFFICIAL}`], ["list"]] },
  "changed-outside": { files: { ...plugin("p", "same"), ...config({ dirs: ["SCRATCH/p"] }) }, steps: [["list"], ["write", json({ plugins: { enabledPlugins: { "same@inline": false } } })], ["list"], ["on", "same"], ["write", "{ nope"], ["off", "same"], ["list"]] },
  "workspace-choice": { files: { ...plugin("p", "same"), ...config({ dirs: ["SCRATCH/p"] }), [W]: json({ plugins: { enabledPlugins: { "same@inline": false } } }) }, steps: [["list"], ["on", "same"], ["list"]] },
  "roots": { files: plugin("root", "same"), appOptions: { officialPluginRoots: ["SCRATCH/root"], env: { ZCODE_CUA_PRODUCT_HELPER: "1" } }, steps: [["list"], ["off", "same"], ["list"], ["uninstall", `same@${OFFICIAL}`], ["list"]] },
  "nothing": { steps: [["list"], ["on", "a"], ["uninstall", "a"], ["uninstall", ""]] },
};
let count = 0;
for (const [name, { files = {}, appOptions = {}, steps }] of Object.entries(cases)) {
  place = join(SCRATCH, name);
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode");
  for (const path of ["entry/main.js", "work/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const workingDirectory = join(place, "work"), userConfigPath = join(place, U);
  const facade = createPluginFacadeForApp({
    configResult: createConfig({ env: {}, userConfigPath, workingDirectory }),
    options: JSON.parse(real(json({ pluginStorageRoot: "SCRATCH/store", env: {}, ...appOptions }))),
    workingDirectory,
  });
  const operations: Record<string, (input: string) => Json> = {
    list: () => facade.listPlugins(), on: (id) => facade.setPluginEnabled(id, true), off: (id) => facade.setPluginEnabled(id, false),
    uninstall: (id) => facade.uninstallPlugin(id), write: (text) => fs.writeFileSync(userConfigPath, text),
  };
  const rows: Json[] = [];
  for (const [op, input = null] of steps) {
    count += 1;
    const row: Json = { op, input };
    try { row.value = (await operations[op]!(input as string)) ?? null; } catch (error: Json) { row.error = String(error?.message); }
    row.config = fs.existsSync(userConfigPath) ? fs.readFileSync(userConfigPath, "utf8") : null;
    rows.push(row);
  }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  say({ case: name, files, appOptions, steps: rows });
}
fs.writeFileSync(`${HERE}/lanes/t23/plugin_facade_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${count} steps, ${LOG.join("\n").length} characters`);
process.exit(0);
