// Lane t23 run 8, group B: the stored state of the ORIGINAL's adapters/src/plugins/marketplace.ts.
// One JSON object per line: { kind, name, text, ... }; `text` is the stored file (null: missing).
//   known:     { loaded, ensured, file }      loadKnownMarketplacesSync, ensureDefaultPluginMarketplaces, the file after it
//   remove:    { remove, file }               removeMarketplace, the file after it
//   installed: { loaded, file }               loadInstalledPluginsSync, the file after saveInstalledPlugins
//   manifest:  { loaded }                     loadMarketplaceManifestSync (null: none)
//   uninstall: { steps }                      uninstallMarketplacePlugin with its options: result, file, tree
// Mask: NOW (an ISO time of this run). The official marketplace switch is off, as it is by default.
// No network. Run: ./x js lanes/t23/marketplace_state_probe.ts
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
// The probe deletes nothing: raise RUN to record again.
const RUN = 1;
const ROOT = `/path/to/polybius-dev/target/t23/probe-scratch/marketplace-state-${RUN}`;
if (existsSync(ROOT)) throw new Error(`${ROOT} exists: raise RUN`);
const m = await import(`${SRC}/marketplace.ts`);
const lines: string[] = [];
const mask = (text: string): string => text.split(ROOT).join("SCRATCH").replace(/uninstall-\d+/g, "uninstall").replace(/20(2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "NOW");
const emit = (row: object): void => void lines.push(mask(JSON.stringify(row)));
function put(path: string, text: string | null): void {
  // The case of a missing file is the first of its kind.
  if (text === null && existsSync(path)) throw new Error(`${path} exists`);
  if (text === null) return;
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
}
const read = (path: string): string | null => (existsSync(path) ? readFileSync(path, "utf8") : null);
const T = "2020-01-01T00:00:00.000Z";
const claude = { id: "claude-plugins-official", source: { source: "github", repo: "anthropics/claude-plugins-official" }, name: "claude-plugins-official", addedAt: T, pluginCount: 3 };
const mine = { zeta: 1, id: "mine", name: "mine", pluginCount: 2, source: { source: "directory", path: "/x" }, addedAt: T, extra: { a: [1] } };
const knownFile = join(ROOT, "known_marketplaces.json");
const known: [string, string | null][] = [
  ["missing", null], ["not json", "{"], ["empty", ""], ["array", "[]"], ["text", '"x"'], ["no list", "{}"], ["bom", "\ufeff" + JSON.stringify({ marketplaces: [mine] })],
  ["list", JSON.stringify({ version: 1, marketplaces: [mine, claude] })], ["list without claude", JSON.stringify({ version: 1, marketplaces: [mine] })],
  ["map", JSON.stringify({ marketplaces: { b: mine, a: claude, 2: { ...mine, id: "two" }, 1: { ...mine, id: "one" } } })],
  ["bad records", JSON.stringify({ marketplaces: [null, 1, {}, { ...mine, id: 1 }, { ...mine, name: null }, { ...mine, pluginCount: "2" }, { ...mine, source: "x" }, { ...mine, source: [] }, { ...mine, pluginCount: 1.5 }] })],
  ["other version", JSON.stringify({ version: 9, other: true, marketplaces: [claude] })], ["twice", JSON.stringify({ marketplaces: [mine, mine] })],
];
for (const [name, text] of known) {
  put(knownFile, text);
  const loaded = m.loadKnownMarketplacesSync(ROOT);
  const ensured = m.ensureDefaultPluginMarketplaces(ROOT);
  emit({ kind: "known", name, text, loaded, ensured, file: read(knownFile) });
}
for (const remove of ["mine", "none", "claude-plugins-official"]) {
  const text = JSON.stringify({ version: 1, marketplaces: [mine, claude] });
  put(knownFile, text);
  await m.removeMarketplace({ marketplace: remove, storageRoot: ROOT });
  emit({ kind: "remove", name: remove, text, remove, file: read(knownFile) });
}

const installedFile = join(ROOT, "installed_plugins.json");
const plugin = { id: "p@m", name: "p", marketplace: "m", version: "1.0.0", installPath: "/i", installedAt: T, scope: "user", note: "kept" };
const installed: [string, string | null][] = [
  ["missing", null], ["not json", "nope"], ["array", "[1]"], ["no plugins", "{}"], ["plugins text", '{"plugins":"x"}'], ["list", JSON.stringify({ version: 1, plugins: [plugin, { ...plugin, id: "q@m", scope: "workspace" }] })],
  ["bad records", JSON.stringify({ plugins: [null, { ...plugin, scope: "project" }, { ...plugin, version: 1 }, { ...plugin, installedAt: undefined }, { ...plugin, installPath: "" }, { ...plugin, id: "" }] })],
  ["map", JSON.stringify({ version: 2, plugins: {
    "p@m": { installPath: "/i", version: "2", scope: "project", installedAt: T, lastUpdated: T, more: 1 }, "q@m": [{ installPath: "/a", scope: "local" }, { installPath: "/b", scope: "user" }, { installPath: "" }, 3],
    "bad": { installPath: "/c" }, "@m": { installPath: "/c" }, "x@": { installPath: "/c" }, "a@b@c": { installPath: "/d", version: 7, installedAt: 5, lastUpdated: 5, scope: 9 }, "n@m": null, "7": { installPath: "/e" },
  } })],
];
for (const [name, text] of installed) {
  put(installedFile, text);
  const loaded = m.loadInstalledPluginsSync(ROOT);
  await m.saveInstalledPlugins(ROOT, loaded);
  emit({ kind: "installed", name, text, loaded, file: read(installedFile) });
}

const manifestFile = m.getMarketplaceManifestPath(ROOT, "mk");
const full = {
  $schema: "s", name: " mk ", owner: { name: "o" }, description: "D", metadata: { description: "M", pluginRoot: "./plugins" }, allowCrossMarketplaceDependenciesOn: ["a", 1, "b"], featured: ["p", " ", 2, "q"],
  plugins: [
    { version: "1", name: " p ", source: "./p", category: "c", description: "d", cachePath: "/c", strict: false, tags: ["t", 1], dependencies: ["a", "b@m", "c@^1.2", "d@m@^2.0", { name: " e " }, { name: "f", marketplace: " g " }, { name: "" }, 5, null], displayName: "P", mine: { z: 1, a: 2 } },
    { name: "" }, { name: 1 }, null, 4, "x", ["y"], { name: "q", source: null, strict: "no", tags: "t", dependencies: "a", version: 2, category: 3, cachePath: 4, description: 5 }, { name: "Upper Case" },
  ],
};
const manifests: [string, string | null][] = [
  ["missing", null], ["not json", "{,}"], ["array", "[]"], ["full", JSON.stringify(full)], ["metadata description", JSON.stringify({ name: "mk", metadata: { description: "M" }, plugins: [] })],
  ["metadata text", JSON.stringify({ name: "mk", metadata: "x", description: 1 })], ["no name", JSON.stringify({ plugins: [] })], ["bad name", JSON.stringify({ name: "Bad", plugins: [] })], ["long name", JSON.stringify({ name: "a".repeat(129) })],
  ["longest name", JSON.stringify({ name: "a".repeat(128) })], ["dot name", JSON.stringify({ name: ".a" })],
  ["map", JSON.stringify({ name: "mk", plugins: { b: { source: "./b" }, a: { name: "other", source: "./a" }, c: 5, d: null, 3: {}, e: { name: "" }, f: [1] } })],
  ["plugins text", JSON.stringify({ name: "mk", plugins: "x" })], ["empty lists", JSON.stringify({ name: "mk", plugins: [{ name: "p", tags: [], dependencies: [] }], featured: [], allowCrossMarketplaceDependenciesOn: [] })],
  ["raw member", JSON.stringify({ name: "mk", raw: { a: 1 }, plugins: [{ name: " kept as is " }, 5], more: 1 })], ["raw text", JSON.stringify({ name: "mk", raw: "x", plugins: [{ name: "p", raw: { b: 1 } }] })],
];
for (const [name, text] of manifests) {
  put(manifestFile, text);
  emit({ kind: "manifest", name, text, loaded: m.loadMarketplaceManifestSync(ROOT, "mk") });
}

function tree(dir: string, prefix = ""): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir).sort()) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) out.push(`${prefix}${entry}/`, ...tree(path, `${prefix}${entry}/`));
    else out.push(prefix + entry);
  }
  return out;
}
for (const [name, options] of [["record only", {}], ["cache", { removeCache: true }], ["cache, data kept", { removeCache: true, keepData: true }], ["keepData alone", { keepData: true }], ["other plugin", { pluginId: "none@m", removeCache: true }]] as const) {
  const home = join(ROOT, `uninstall-${lines.length}`); // the mask takes the number away
  const installPath = join(home, "cache/m/p/1.0.0");
  put(join(installPath, "x"), "x");
  put(join(home, "data/p@m/y"), "y");
  put(join(home, "data/q@m/y"), "y");
  put(join(home, "installed_plugins.json"), JSON.stringify({ version: 1, plugins: [{ ...plugin, installPath }, { ...plugin, id: "q@m" }] }));
  const result = await m.uninstallMarketplacePlugin({ pluginId: "p@m", storageRoot: home, ...options });
  emit({ kind: "uninstall", name, text: null, options, result, file: read(join(home, "installed_plugins.json")), tree: tree(home) });
}
writeFileSync(new URL("./marketplace_state_probe.out", import.meta.url), lines.join("\n") + "\n");
console.log(`marketplace_state_probe: ${lines.length} rows written`);
