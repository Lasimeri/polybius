// Lane t23 run 11: the ORIGINAL's bootstrap/src/app/bundled-plugins.ts over small plugins of the
// probe's own (the names of the table, nothing from the original's plugin directories).
// One JSON object per line:
//   kind "seed": { case, steps: [ { files, links, modes, assets, bases, input,
//                  result | error, logs, waited, tree, gone, replaced } ] }
//     files: path -> text or [text, mode]; mode 0644 when none is given. links: path -> target.
//     modes: path -> mode, set after the files and set back to 0755 after the step.
//     assets: key -> text of a packaged program (null = not packaged).
//     bases: [argv[1], __dirname, working directory], a missing one is null.
//     tree: what stands below store after the step and differs from the step before, path ->
//     [mode, text] (no mode outside of the cache); gone: what is not there any more; replaced: the
//     directories of versions that are other directories than after the step before.
//     waited: whole seconds of the step.
//   kind "missing": findMissingOfficialPluginSeedPaths; kind "bases": candidateBaseDirs.
// SCRATCH = the case's directory, EXEC = process.execPath, OWNPID = this process, STAMP = the
// process id and the time in a temporary name, WHEN = createdAt never appears (locks are removed).
// The author link of the definitions (a vendor address) is taken out when the file is loaded.
// The record is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/bundled_plugins_probe.ts
import { createHash } from "node:crypto";
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
let changed = 0;
Bun.plugin({
  name: "directories of the case, sorted names, no author link",
  setup(build) {
    build.onLoad({ filter: /src\/app\/(bundled-plugins|official-plugin-definitions)\.ts$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replace('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replace('typeof __dirname === "string" ? __dirname : undefined', "(globalThis as any).PROBE_RUNTIME_DIR")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1");
      if (contents !== source) changed += 1;
      return { contents, loader: "ts" };
    });
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src/app";
const { resolveOfficialPluginRoots, findMissingOfficialPluginSeedPaths, candidateBaseDirs } = await import(`${SRC}/bundled-plugins.ts`);
if (changed !== 2) throw new Error(`${changed} files were changed, not 2`);
const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/bundled-plugins-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const builtin = process.getBuiltinModule;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replaceAll(/\.(tmp|backup)-\d+-\d+/g, ".$1-STAMP");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

const M = ".zcode-plugin/plugin.json";
const json = (value: unknown) => JSON.stringify(value);
const CACHE = "store/cache/zcode-plugins-official";
const HOST = `${CACHE}/node-repl-host/0.6.1`;
const DROID = `${CACHE}/android-emulator/0.1.0`;
type Files = Record<string, string | [string, number]>;
type Step = {
  files?: Files; links?: Record<string, string>; modes?: Record<string, number>;
  assets?: Record<string, string> | null; bases?: [string | null, string | null, string]; input?: Json;
};
/** Files below a directory. */
const under = (directory: string, files: Files): Files =>
  Object.fromEntries(Object.entries(files).map(([path, file]) => [`${directory}/${path}`, file]));
const P = "d/e/entry/packages";
const host = (more: Files = {}, manifest: Json = {}, directory = `${P}/node-repl-host`) =>
  under(directory, { [M]: json({ name: "node-repl-host", version: "0.6.1", ...manifest }), "dist/mcp/server.js": "server", ...more });
const droid = (more: Files = {}, manifest: Json = {}, directory = `${P}/android-emulator-plugin`) =>
  under(directory, { [M]: json({ name: "android-emulator", version: "0.1.0", ...manifest }), ...more });
const CUA_FILES: Files = { "docs/computer-use.md": "d", "scripts/computer-use-client.mjs": "c", "skills/computer-use/SKILL.md": "s" };
const cua = (more: Files = CUA_FILES) =>
  under(`${P}/zcode-cua-plugin`, { [M]: json({ name: "computer-use", version: "0.6.5" }), ...more });
/** An installed version in the cache. */
const old = (name: string, version: string, more: Files = {}, manifestName: Json = name) =>
  under(`${CACHE}/${name}/${version}`, { [M]: json({ name: manifestName }), ...more });
const SERVER = { "dist/mcp/server.js": "old server" };
const servers = { mcpServers: { local: { command: "node", args: ["${ZCODE_PLUGIN_ROOT}/dist/mcp/server.js"] }, far: { type: "http", url: "http://127.0.0.1:1/" } } };
const sha = (text: string) => createHash("sha256").update(text).digest("hex");
/** The assets of a packaged program; a file is [path, text, mode?, sha?]. */
type Packed = { name: string; version: string; marketplace?: string; files: Array<[string, string, number?, string?]> };
const pack = (plugins: Packed[], manifest: Json = {}, leaveOut: string[] = []) => {
  const assets: Record<string, string> = {};
  const list = plugins.map(({ name, version, marketplace = "zcode-plugins-official", files }) => ({
    files: files.map(([path, text, mode, hash]) => {
      if (!leaveOut.includes(path)) assets[`zcode-official-plugins/${marketplace}/${name}/${version}/${path}`] = text;
      return { ...(mode === undefined ? {} : { mode }), path, sha256: hash ?? sha(text) };
    }),
    marketplace, name, version,
  }));
  return { "zcode-official-plugins/manifest.json": json({ hash: "h", plugins: list, version: 1, ...manifest }), ...assets };
};
const packedDroid = (files: Packed["files"] = []): Packed => ({ name: "android-emulator", version: "0.1.0", files: [[M, json({ name: "android-emulator", description: "packed" })], ...files] });
const HELD = (target: string): Files => ({ [`${target}.seed-lock/owner.json`]: json({ createdAt: "2026-01-01T00:00:00.000Z", pid: "OWNPID" }).replace('"OWNPID"', "OWNPID") });

const cases: Record<string, Step[]> = {
  // A. Directories.
  "nothing": [{}],
  "nothing-extra": [{ input: { extraRoots: ["/a", "/b", "/a", "", "/b/", ""] } }],
  "one": [{ files: host({}, servers) }, {}],
  "one-listed": [{ files: droid({ "README.md": "read" }, { description: "  about it " }) }, {}],
  "two": [{ files: { ...host(), ...droid({}, { description: "x" }) }, input: { extraRoots: ["/extra"] } }],
  "descriptions": [
    { files: droid({}, { description: " \t\u00a0\ufeff" }) }, { files: droid({}, { description: 5 }) }, { files: droid({}, { description: "\u0085" }) }, { files: droid({}, { description: "caf\u00e9" }) },
  ],
  "top-level": [{
    files: droid({
      ".mcp.json": "{}", "README.md": "r", "agents/a.md": "a", "commands/c.md": "c", "dist/d.js": "d", "docs/d.md": "d", "hooks/h.json": "h", "output-styles/o.md": "o", "package.json": "p", "scripts/s.mjs": "s", "skills/k/SKILL.md": "k", "templates/t.txt": "t",
      "src/no.ts": "n", "LICENSE": "n", "readme.md": "n", ".hidden": "n", "node_modules/m/index.js": "n", "tests/t.js": "n", ".zcode-plugin/more.json": "m",
    }),
  }],
  "skipped": [{
    files: droid({
      "dist/.turbo/a": "n", "dist/coverage/a": "n", "dist/.venv/a": "n", "dist/__pycache__/a": "n", "dist/node_modules/a": "n", "dist/.DS_Store": "n", "dist/a.pyc": "n", "dist/x.pyc/inside": "n", "dist/a.PYC": "y", "dist/.DS_Store2": "y", "dist/deep/er/node_modules2/a": "y",
      "skills/coverage": "n", "skills/node_modules": "n",
    }),
  }],
  "cua-node-modules": [{ files: cua({ ...CUA_FILES, "node_modules/a/index.js": "a", "node_modules/a/node_modules/b/index.js": "n", "node_modules/a/coverage/x": "n" }) }],
  "modes": [{
    files: droid({
      "dist/mcp/server.js": "a", "dist/x/dist/mcp/SERVER.JS": "a", "dist/xdist/mcp/server.js": "a", "dist/mcp/server.jsx": "a", "hooks/run": "a", "hooks/run.sh": "a", "hooks/a.json": "a", "hooks/a.MD": "a", "hooks/a.txt": "a", "hooks/deep/a.js": "a", "hooks/a.json5": "a",
      "scripts/run": ["a", 0o755], "scripts/group": ["a", 0o610], "scripts/other": ["a", 0o601], "scripts/hidden": ["a", 0o600], "docs/hooks/run": "a", "hooks/set.json": ["a", 0o744],
    }),
  }],
  "names": [{
    files: droid({
      "docs/a.md": "1", "docs/B.md": "1", "docs/b.md": "2", "docs/a/x": "1", "docs/a-b": "1", "docs/a_b": "1", "docs/ab": "1", "docs/A": "1", "docs/a b": "1", "docs/a1": "1", "docs/a10": "1", "docs/a2": "1", "docs/z.md": "1", "docs/.a": "1", "docs/a\"b": "1",
    }),
  }],
  "names-accent": [{ files: droid({ "docs/\u00e9.md": "1", "docs/f.md": "1", "docs/z.md": "1" }) }],
  "links": [{ files: { ...droid({ "docs/real.md": "r" }), "elsewhere/x.md": "x" }, links: { [`${P}/android-emulator-plugin/docs/link.md`]: "real.md", [`${P}/android-emulator-plugin/skills`]: "SCRATCH/elsewhere" } }],
  "manifest-link": [{ files: { [`${P}/android-emulator-plugin/README.md`]: "r", "elsewhere/m.json": json({ name: "android-emulator" }) }, links: { [`${P}/android-emulator-plugin/${M}`]: "SCRATCH/elsewhere/m.json" } }],
  "manifest-directory": [{ files: { [`${P}/android-emulator-plugin/${M}/x`]: "x" } }],
  "no-manifest": [{ files: { [`${P}/android-emulator-plugin/README.md`]: "r" } }],
  "not-utf8-like": [{ files: droid({ "docs/x": "a\u0000b\r\n\u2028" }) }],
  "places": [
    { files: droid({}, { description: "root" }, "android-emulator-plugin") }, { files: droid({}, { description: "d" }, "d/android-emulator-plugin") }, { files: droid({}, { description: "d/e" }, "d/e/android-emulator-plugin") },
    { files: droid({}, { description: "work" }, "d/e/work/packages/android-emulator-plugin") }, { files: droid({}, { description: "run" }, "d/e/run/packages/android-emulator-plugin") }, { files: droid({}, { description: "entry" }) },
  ],
  "places-run-first": [
    { files: { ...droid({}, { description: "work" }, "d/e/work/packages/android-emulator-plugin"), ...droid({}, { description: "run" }, "d/e/run/packages/android-emulator-plugin") }, bases: ["SCRATCH/none/main.js", "SCRATCH/d/e/run", "d/e/work"] },
    { bases: [null, null, "d/e/work"] }, { bases: ["", null, "d/e/work"] }, { bases: ["main.js", null, "d/e/run"] },
  ],
  "source-broken": [{ files: under(`${P}/android-emulator-plugin`, { [M]: "{ nope", "README.md": "r" }) }, {}],
  "source-null": [{ files: under(`${P}/android-emulator-plugin`, { [M]: "null" }) }, {}],
  "source-list": [{ files: under(`${P}/android-emulator-plugin`, { [M]: "[1]" }) }, {}],
  "source-bad-servers": [{ files: droid({}, { mcpServers: 5 }) }, {}],
  "source-marked": [{ files: under(`${P}/android-emulator-plugin`, { [M]: `\ufeff${json({ name: "android-emulator" })}` }) }],
  // B. A second start.
  "again-changed": [{ files: droid({ "docs/a": "1", "docs/b": "2" }) }, { files: droid({ "docs/a": "changed" }) }, { files: { [`${DROID}/extra`]: "kept" } }, { files: droid({ "docs/c": "3" }) }],
  "again-mode": [{ files: droid({ "docs/a": "1" }) }, { files: droid({ "docs/a": ["1", 0o755] }) }, { files: droid({ "docs/a": ["1", 0o700] }) }],
  "again-manifest": [{ files: host({}, servers) }, { files: { [`${HOST}/${M}`]: "{ nope" } }, { files: { [`${HOST}/${M}`]: json({ name: "other" }) } }],
  "again-servers-broken": [{ files: droid({}, servers) }, { files: { [`${DROID}/${M}`]: "{ nope" } }],
  "again-manifest-directory": [{ files: { ...droid(), ...under(DROID, { ".zcode-plugin-seed.json": "{}", [`${M}/x`]: "x" }) } }],
  "again-backup": [{ files: { ...droid(), [`${DROID}.backup/x`]: "x" } }, { files: { [`${DROID}.backup/x`]: "x" } }, { files: { [`${DROID}.backup`]: "a file", [`${DROID}.backup-1-2/x`]: "x", [`${DROID}.tmp-1-2/x`]: "x" } }],
  "again-markers": [
    { files: droid() }, { files: { [`${DROID}/.zcode-plugin-seed.json`]: "null" } }, { files: { [`${DROID}/.zcode-plugin-seed.json`]: "{ nope" } }, { files: { [`${DROID}/.zcode-plugin-seed.json`]: json({ hash: "x", pluginVersion: "0.1.0" }) } }, { files: { [`${DROID}/.zcode-plugin-seed.json`]: "[]" } },
  ],
  "again-gone": [{ files: { ...droid(), ...host() } }, { bases: [null, null, "d"] }],
  "again-other-partition": [{ files: { ...droid(), "store/marketplaces/zcode-plugins-official/cdn-marketplace.json": json({ name: "zcode-plugins-official", version: 1, plugins: [{ name: "far", source: "./far" }, { name: "android-emulator", description: "far" }] }) } }],
  "target-file": [{ files: { ...droid(), [DROID]: "a file" } }],
  // C. Degraded.
  "missing-path": [{ files: { ...host({}), ...droid() } }, { files: {}, bases: [null, null, "d"] }],
  "incomplete": [{ files: { ...under(`${P}/node-repl-host`, { [M]: json({ name: "node-repl-host" }) }), ...droid() } }],
  "incomplete-usable": [{ files: { ...under(`${P}/node-repl-host`, { [M]: json({ name: "node-repl-host" }) }), ...old("node-repl-host", "0.6.1", SERVER), ...old("node-repl-host", "0.6.0", SERVER) } }],
  "incomplete-older": [{
    files: {
      ...under(`${P}/node-repl-host`, { [M]: json({ name: "node-repl-host" }) }), ...old("node-repl-host", "0.9.0", SERVER), ...old("node-repl-host", "0.10.0", SERVER), ...old("node-repl-host", "0.11.0"), ...old("node-repl-host", "0.12.0", SERVER, "other"), ...old("node-repl-host", "0.13.0.backup-1-2", SERVER),
      ...old("node-repl-host", "0.14.0.seed-lock", SERVER), ...old("node-repl-host", "0.15.0.tmp-1-2", SERVER), ...under(`${CACHE}/node-repl-host/0.16.0`, { [M]: "{ nope", ...SERVER }), ...under(`${CACHE}/node-repl-host/0.17.0`, { [M]: "null", ...SERVER }), [`${CACHE}/node-repl-host/0.18.0`]: "a file",
    },
    links: { [`${CACHE}/node-repl-host/0.19.0`]: "0.9.0" }, input: { extraRoots: ["SCRATCH/extra", `SCRATCH/${CACHE}/node-repl-host/0.10.0`] },
  }],
  "incomplete-order": [{ files: { ...under(`${P}/node-repl-host`, { [M]: "{}" }), ...old("node-repl-host", "0.6.0-beta", SERVER), ...old("node-repl-host", "0.6.0-BETA", SERVER), ...old("node-repl-host", "0.06.0", SERVER), ...old("node-repl-host", "0.6", SERVER) } }],
  "incomplete-cua": [{ files: { ...cua({}), ...old("computer-use", "0.6.4", CUA_FILES) } }],
  "incomplete-name-file": [{ files: { ...under(`${P}/node-repl-host`, { [M]: "{}" }), [`${CACHE}/node-repl-host`]: "a file" } }],
  "held": [{ files: { ...droid(), ...host(), ...HELD(DROID), ...HELD(HOST), ...old("android-emulator", "0.0.9"), ...old("node-repl-host", "0.6.1", SERVER) } }],
  "locked-out": [{ files: { ...droid(), ...old("android-emulator", "0.0.9") }, modes: { [`${CACHE}/android-emulator`]: 0o555 } }],
  "backup-stuck": [{ files: droid() }, { files: { [`${DROID}.backup/in/x`]: "x" }, modes: { [`${DROID}.backup/in`]: 0o555 } }, {}],
  "cache-file": [{ files: { ...droid(), "store/cache": "a file" } }],
  "marketplace-file": [{ files: { ...droid(), "store/marketplaces": "a file" } }],
  "suppressed": [{ files: { ...cua(), ...droid() }, input: { suppressedBuiltins: ["android-emulator@zcode-plugins-official"], env: { ZCODE_CUA_PRODUCT_HELPER: "0" } } }],
  // D. Packaged.
  "packed": [{ assets: pack([packedDroid([["README.md", "r"]]), { name: "node-repl-host", version: "0.6.1", files: [[M, json({ name: "node-repl-host", ...servers })], ["dist/mcp/server.js", "s"]] }]) }, { files: { [`${DROID}/${M}`]: "{ nope" }, assets: pack([packedDroid([["README.md", "r"]])]) }],
  "packed-modes": [{ assets: pack([packedDroid([["dist/mcp/server.js", "a"], ["x/DIST/mcp/Server.js", "a"], ["hooks/run", "a"], ["hooks/a.JSON", "a"], ["hooks/b", "a", 0o644], ["bin/x", "a", 0o100755], ["bin/y", "a", 0o100644], ["src/any.pyc", "a"]])]) }],
  "packed-before-directories": [{ files: droid({}, { description: "directory" }), assets: pack([packedDroid()]) }],
  "packed-nothing": [{ files: droid({}, { description: "directory" }), assets: {} }, { assets: pack([packedDroid()], { version: 2 }) }, { assets: pack([packedDroid()], { plugins: {} }) }, { assets: pack([]) }, { assets: pack([{ ...packedDroid(), version: "0.0.9" }, { ...packedDroid(), marketplace: "other" }]) }],
  "packed-hash": [{ assets: pack([packedDroid([["docs/a", "a"], ["docs/b", "b", undefined, "0"]])]) }],
  "packed-incomplete": [{ assets: pack([{ name: "node-repl-host", version: "0.6.1", files: [[M, "{}"]] }]) }],
  "packed-no-manifest-file": [{ assets: pack([{ name: "android-emulator", version: "0.1.0", files: [["README.md", "r"]] }]) }],
};

const dump = (directory: string, prefix = "", tree: Json = {}): Json => {
  if (!fs.existsSync(directory)) return tree;
  for (const entry of fs.readdirSync(directory, { withFileTypes: true }).sort((a, b) => Buffer.compare(Buffer.from(a.name), Buffer.from(b.name)))) {
    const path = join(directory, entry.name);
    const name = prefix + entry.name;
    if (entry.isDirectory()) { tree[name] = null; dump(path, `${name}/`, tree); }
    else if (entry.isSymbolicLink()) tree[name] = "a link";
    else tree[name] = [name.startsWith("cache/") ? fs.statSync(path).mode & 0o777 : null, fs.readFileSync(path, "utf8")];
  }
  return tree;
};
const versions = (root: string) => {
  const found: Record<string, number> = {};
  for (const [name, entry] of Object.entries(dump(join(root, "store")))) if (entry === null && name.split("/").length === 4) found[name] = fs.statSync(join(root, "store", name)).ino;
  return found;
};
for (const [name, steps] of Object.entries(cases)) {
  const root = join(SCRATCH, name);
  place = root;
  const real = (text: string) => text.replaceAll("SCRATCH", root).replaceAll("OWNPID", String(process.pid));
  const at = (path: string) => { const full = join(root, path); fs.mkdirSync(dirname(full), { recursive: true }); return full; };
  for (const directory of ["d/e/entry", "d/e/run", "d/e/work"]) fs.mkdirSync(join(root, directory), { recursive: true });
  const rows: Json[] = [];
  for (const step of steps) {
    const { files = {}, links = {}, modes = {}, assets = null, bases = ["SCRATCH/d/e/entry/main.js", "SCRATCH/d/e/run", "d/e/work"], input = {} } = step;
    for (const [path, file] of Object.entries(files)) {
      const [text, mode] = typeof file === "string" ? [file, 0o644] : file;
      fs.writeFileSync(at(path), real(text));
      fs.chmodSync(at(path), mode);
    }
    for (const [path, target] of Object.entries(links)) fs.symlinkSync(real(target), at(path));
    for (const [path, mode] of Object.entries(modes)) fs.chmodSync(join(root, path), mode);
    const before = dump(join(root, "store"));
    const earlier = versions(root);
    const logs: Json[] = [];
    const logger = { warn: (message: string, context: Json) => logs.push([message, context]) };
    process.chdir(join(root, bases[2]));
    process.argv[1] = (bases[0] === null ? undefined : real(bases[0])) as string;
    (globalThis as any).PROBE_RUNTIME_DIR = bases[1] === null ? undefined : real(bases[1]);
    if (assets) {
      const asset = (key: string) => {
        const text = (assets as Record<string, string>)[key];
        if (text === undefined) throw new Error(`no asset ${key}`);
        return text;
      };
      const sea = { isSea: () => true, getAsset: asset, getRawAsset: (key: string) => new Uint8Array(Buffer.from(asset(key))).buffer };
      process.getBuiltinModule = ((id: string) => (id === "node:sea" ? sea : builtin.call(process, id))) as Json;
    }
    const row: Json = { files, links, modes, assets, bases, input };
    const live = JSON.parse(real(json(input)));
    if (live.suppressedBuiltins) live.suppressedBuiltins = new Set(live.suppressedBuiltins);
    const started = Date.now();
    try { row.result = resolveOfficialPluginRoots({ env: {}, ...live, logger, storageRoot: join(root, "store") }); }
    catch (error: Json) { row.error = { message: String(error?.message), ...(error?.code === undefined ? {} : { code: error.code }) }; }
    row.waited = Math.floor((Date.now() - started) / 1000);
    process.getBuiltinModule = builtin;
    process.argv[1] = ARGV1;
    process.chdir(HERE);
    for (const path of Object.keys(modes)) if (fs.existsSync(join(root, path))) fs.chmodSync(join(root, path), 0o755);
    const after = dump(join(root, "store"));
    const later = versions(root);
    row.logs = logs;
    row.tree = Object.fromEntries(Object.entries(after).filter(([path, entry]) => !(path in before) || json(before[path]) !== json(entry)));
    row.gone = Object.keys(before).filter((path) => !(path in after));
    row.replaced = Object.keys(later).filter((path) => path in earlier && earlier[path] !== later[path]);
    rows.push(row);
  }
  say({ kind: "seed", case: name, steps: rows });
}
place = SCRATCH;
for (const [required, paths] of [[undefined, ["a"]], [[], []], [["a", "b", "a"], ["b"]], [["a"], ["a", "a"]], [["x/y"], ["x"]]] as Array<[string[] | undefined, string[]]>)
  say({ kind: "missing", required: required ?? null, paths, value: findMissingOfficialPluginSeedPaths(required ? { requiredSeedPaths: required } : {}, paths.map((path) => ({ path }))) });
fs.mkdirSync(join(SCRATCH, "bases"), { recursive: true });
for (const [entry, runtime] of [["/a/b.js", "/r"], ["main.js", null], ["", "/r"], [null, null], ["/main.js", ""], ["a/", "/r/"]] as Array<[string | null, string | null]>) {
  process.chdir(join(SCRATCH, "bases"));
  process.argv[1] = (entry ?? undefined) as string;
  (globalThis as any).PROBE_RUNTIME_DIR = runtime ?? undefined;
  const value = candidateBaseDirs();
  process.argv[1] = ARGV1;
  process.chdir(HERE);
  say({ kind: "bases", entry, runtime, value });
}
fs.writeFileSync(`${HERE}/lanes/t23/bundled_plugins_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters, ${LOG.filter((line) => line.includes('"error":')).length} with an error`);
