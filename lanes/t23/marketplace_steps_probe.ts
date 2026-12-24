// Lane t23 run 9, groups C, D and E: the operations of the ORIGINAL's
// adapters/src/plugins/marketplace.ts on a storage directory, step by step. One JSON object per
// line: { kind, name, before, answers, steps }.
//   kind     local | remote | git
//   before   the tree of the case's directory: path -> text | null (a directory)
//   answers  url -> { status, statusText?, headers?, body? | archive? (hexadecimal) | hang? }
//   steps    [ step, result, changes, requests ]
//     step      { op, ...input }; `abort: true` gives a signal that is aborted already
//     result    { value } or { error }
//     changes   what the step changed below the case's directory: path -> text | null (a new
//               directory) | false (gone)
//     requests  the HTTP requests of the step
// The storage root is SCRATCH/storage, TMPDIR is SCRATCH/temporary, HOME is SCRATCH/home, and
// ZCODE_GIT_BINARY is SCRATCH/git (a script of this probe: it writes its arguments to git.log,
// fails with the text of `git-fail-<call>` when that file exists, and gives `clone` a copy of
// `repository/`) or, with `noGit`, a file that does not exist.
// Masks: SCRATCH, UUID, NOW, TEMP-<kind>, `.stage-RANDOM`, and https://icons.test/assets/ for the
// original's built-in icon address (a parameter of the port).
// Every timer runs 100 times faster. No network: the HTTP adapter answers from `answers`.
// The probe deletes nothing: raise RUN to record again (the directories hold a few kilobytes).
// Run: ./x js lanes/t23/marketplace_steps_probe.ts  (writes marketplace_steps_probe.out)
import { chmodSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { crc32 } from "node:zlib";
const RUN = 2;
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
const ROOT = `/path/to/polybius-dev/target/t23/probe-scratch/marketplace-steps-${RUN}`;
if (existsSync(ROOT)) throw new Error(`${ROOT} exists: raise RUN`);
type Json = any;
let answers: Json = {};
let requests: Json[] = [];
let base = ROOT;
let iconBase = "\0";
const realTimeout = globalThis.setTimeout;
globalThis.setTimeout = ((run: () => void, ms = 0, ...rest: unknown[]) => realTimeout(run, ms / 100, ...rest)) as typeof setTimeout;
Bun.plugin({
  name: "http",
  setup(build) {
    build.onLoad({ filter: /adapters\/src\/http\/index\.ts$/ }, () => ({
      loader: "ts",
      contents: `export function createNodeWebFetchHttpClientAdapter(options) { return { request: (request, run) => globalThis.__answer(request, options, run) }; }`,
    }));
  },
});
const ICONS = "https://icons.test/assets/";
(globalThis as Json).__answer = async (request: Json, options: Json, run: Json) => {
  const url = request.url.replace(iconBase, ICONS);
  requests.push({ url, headers: request.headers ?? null, method: request.method, redirect: request.redirect, maxResponseBytes: request.maxResponseBytes ?? options.maxResponseBytes });
  const answer = answers[url];
  if (!answer) throw new Error(`no answer for ${url}`);
  if (answer.hang) await new Promise((_, reject) => run.signal.addEventListener("abort", () => reject(new Error("HTTP request cancelled"))));
  const body = answer.archive ? Buffer.from(answer.archive, "hex") : Buffer.from(answer.body ?? "");
  return { url, status: answer.status, statusText: answer.statusText ?? "", headers: answer.headers ?? {}, body: new Uint8Array(body) };
};
const m = await import(`${SRC}/marketplace.ts`);
iconBase = [...m.parsePluginIconSources([{ name: "a", icon: "a/b.png" }]).values()][0].slice(0, -"a/b.png".length);

const mask = (text: string) => text.replaceAll(iconBase, ICONS).replaceAll(base, "SCRATCH")
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID")
  .replace(/zcode-(plugin-zip|plugin-src|marketplace-src)-[A-Za-z0-9]+/g, "TEMP-$1").replace(/\.stage-[A-Za-z0-9_-]+/g, ".stage-RANDOM")
  .replace(/20(2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "NOW");
const dump = (root = base, prefix = ""): Json => {
  const tree: Json = {};
  for (const name of readdirSync(root).sort()) {
    const full = join(root, name);
    if (lstatSync(full).isDirectory()) { tree[prefix + name] = null; Object.assign(tree, dump(full, `${prefix}${name}/`)); }
    else tree[prefix + name] = readFileSync(full, "utf8");
  }
  return tree;
};
const changesOf = (before: Json, after: Json): Json => {
  const changes: Json = {};
  for (const path of [...new Set([...Object.keys(before), ...Object.keys(after)])].sort()) {
    if (!(path in after)) changes[path] = false;
    else if (!(path in before) || before[path] !== after[path]) changes[path] = after[path];
  }
  return changes;
};
const OPS: Record<string, (input: Json) => unknown> = {
  add: (i) => m.addMarketplace(i), update: (i) => m.updateMarketplace(i), remove: (i) => m.removeMarketplace(i), ensure: (i) => m.ensureMarketplaceManifestAvailable(i),
  install: (i) => m.installMarketplacePlugin({ ...i, ...(i.allow ? { allowCrossMarketplaces: new Set(i.allow) } : {}) }), uninstall: (i) => m.uninstallMarketplacePlugin(i),
  validate: (i) => m.validateMarketplacePlugin(i), describe: (i) => m.describeMarketplacePlugin(i), validateSource: (i) => m.validateMarketplaceSource(i),
  validateLocal: (i) => m.validateLocalPluginPath(i), enrich: (i) => m.enrichCachedClaudeMarketplaceIcons(i.storageRoot),
};
const LOG: string[] = [];
const count: Record<string, number> = {};
const GIT = `#!/bin/sh
root=\${0%/*}
{ for a in "$@"; do printf '[%s]' "$a"; done; echo; } >> "$root/git.log"
n=$(($(wc -l < "$root/git.log")))
if [ -f "$root/git-fail-$n" ]; then cat "$root/git-fail-$n" >&2; exit 128; fi
if [ "$1" = clone ]; then for dir; do :; done; mkdir -p "$dir"; cp -R "$root/repository/." "$dir"; fi
`;
async function run(kind: string, name: string, before: Json, steps: Json[], reply: Json = {}): Promise<void> {
  base = join(ROOT, `${kind}-${name.replaceAll(" ", "-")}`);
  answers = reply;
  const tree: Json = { storage: null, temporary: null, home: null, ...before, ...(kind === "git" ? { git: GIT } : {}) };
  for (const [path, text] of Object.entries(tree) as [string, string | null][]) {
    const full = join(base, path);
    mkdirSync(text === null ? full : dirname(full), { recursive: true });
    if (text !== null) writeFileSync(full, text.replaceAll("SCRATCH", base));
  }
  if (kind === "git") chmodSync(join(base, "git"), 0o755);
  process.env.HOME = join(base, "home");
  process.env.TMPDIR = join(base, "temporary");
  process.env.ZCODE_GIT_BINARY = join(base, kind === "git" ? "git" : "no-git");
  const rows: Json[] = [];
  let state = dump();
  for (const step of steps) {
    requests = [];
    const { op, abort, ...input } = JSON.parse(JSON.stringify(step).replaceAll("SCRATCH", base));
    if (abort) input.signal = AbortSignal.abort();
    let result: Json;
    try { result = { value: (await OPS[op]!({ storageRoot: join(base, "storage"), ...input })) ?? null }; } catch (error) { result = { error: (error as Error).message }; }
    const after = dump();
    rows.push([step, result, changesOf(state, after), requests]);
    state = after;
  }
  LOG.push(mask(JSON.stringify({ kind, name, before: tree, answers: reply, steps: rows })));
  count[kind] = (count[kind] ?? 0) + steps.length;
}

const T = "2020-01-01T00:00:00.000Z";
const j = (value: unknown) => JSON.stringify(value);
const directory = (path: string) => ({ source: "directory", path: `SCRATCH/${path}` });
const manifest = (name: string, extra: Json = {}) => j({ name, version: "1.2.3", ...extra });
const market = (name: string, plugins: Json[], extra: Json = {}) => j({ name, plugins, ...extra });
const known = (...records: Json[]) => j({ version: 1, marketplaces: records.map((record) => ({ name: record.id, addedAt: T, pluginCount: 0, ...record })) });
const K = "storage/known_marketplaces.json", I = "storage/installed_plugins.json";
// The default marketplace is on GitHub: every case whose known file is read has a local record.
const claude = { id: "claude-plugins-official", source: { source: "directory", path: "SCRATCH/none" } };
const withClaude = { [K]: known(claude) };

const alpha = {
  "m/.claude-plugin/marketplace.json": market("mk", [{ name: "alpha", source: "./plugins/alpha", description: "A", dependencies: ["beta"] }, { name: "beta", source: "./plugins/beta", version: "9.0.0" }], { description: "D" }),
  "m/plugins/alpha/.claude-plugin/plugin.json": manifest("alpha", { author: { name: " An ", url: "https://a.test" }, homepage: "https://h.test", description: "x" }),
  "m/plugins/alpha/commands/go.md": "---\ndescription: Goes\n---\nGo\n", "m/plugins/alpha/skills/s/SKILL.md": "---\nname: s\ndescription: Skill\n---\n",
  "m/plugins/alpha/hooks/hooks.json": j({ hooks: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } }), "m/plugins/alpha/.mcp.json": j({ mcpServers: { one: { command: "x", args: ["${NOT_SET}"] } } }),
  "m/plugins/beta/plugin.txt": "b", "m/plugins/beta/.zcode-plugin/plugin.json": j({ name: "beta" }), "m/other.txt": "o",
};
await run("local", "whole life", { ...withClaude, ...alpha }, [
  { op: "add", source: directory("m") }, { op: "describe", marketplace: "mk", name: "alpha" }, { op: "validate", marketplace: "mk", name: "alpha" }, { op: "install", marketplace: "mk", name: "alpha" },
  { op: "install", marketplace: "mk", name: "beta", scope: "workspace" }, { op: "describe", marketplace: "mk", name: "alpha" }, { op: "update", marketplace: "mk" }, { op: "uninstall", pluginId: "alpha@mk", removeCache: true },
  { op: "describe", marketplace: "mk", name: "beta" }, { op: "remove", marketplace: "mk" }, { op: "ensure", marketplace: "mk" }, { op: "ensure", marketplace: "none" },
]);
await run("local", "file and plugin root", {
  ...withClaude, "f/market.json": market("filed", [
    { name: "one", source: "one", strict: false, version: "3.0.0", category: "c", icon: "i", author: "me", displayName: "One", examplePrompts: ["p"], commands: ["x"] }, { name: "two", source: "two" }, { name: "three", source: "./gone" }, { name: "four", source: "../f/pack/one" }, { name: "five" }, { name: "six", source: "SCRATCH/f/pack/two" }, { name: "seven", source: "five" },
  ], { metadata: { pluginRoot: "pack", description: "M" } }),
  "f/pack/one/a.txt": "1", "f/pack/two/b.txt": "2", "f/pack/five/.codex-plugin/plugin.json": manifest("five", { version: " " }),
}, [
  { op: "add", source: { source: "file", path: "SCRATCH/f/market.json" } }, ...["one", "two", "three", "four", "five", "six", "seven", "eight"].map((name) => ({ op: "install", marketplace: "filed", name })),
  ...["one", "two", "three", "five", "seven", "eight"].flatMap((name) => [{ op: "validate", marketplace: "filed", name }, { op: "describe", marketplace: "filed", name }]),
]);
await run("local", "settings", { ...withClaude, "d/.claude-plugin/plugin.json": manifest("in-place"), "bad/.claude-plugin/plugin.json": "{", "list/.claude-plugin/plugin.json": "[]", "named/.claude-plugin/plugin.json": manifest("Bad Name") }, [
  { op: "add", source: { source: "settings", marketplace: { name: "set", plugins: [{ name: "in-place", source: directory("d") }, { name: "gone", source: directory("gone") }, { name: "blank", source: { source: "directory", path: " " } }, { name: "bad", source: directory("bad") }, { name: "list", source: directory("list") }, { name: "named", source: directory("named") }, { name: "npm", source: { source: "npm" } }, { name: "odd", source: { source: "odd" } }, { name: "kindless", source: {} }, { name: "number", source: 5 }, { name: "nothing" }, { name: "typed", source: { source: "url", type: "tar", url: "https://h.test/x" } }, { name: "urlless", source: { source: "url" } }, { name: "sumless", source: { source: "url", type: "zip", url: "https://h.test/x" } }] } } },
  ...["in-place", "gone", "blank", "bad", "list", "named", "npm", "odd", "kindless", "number", "nothing", "typed", "urlless", "sumless"].flatMap((name) => [{ op: "install", marketplace: "set", name }, { op: "validate", marketplace: "set", name }]),
  { op: "describe", marketplace: "set", name: "bad" }, { op: "add", source: { source: "settings", marketplace: { name: "set2", plugins: [{ name: "p", raw: {} }], raw: { name: "set2", plugins: [] } } } },
]);
await run("local", "names", {
  ...withClaude, "c/marketplace.json": market("claude-plugins-official", [{ name: "p", source: "./p" }]), "z/marketplace.json": market("zcode-plugins-official", [{ name: "p", source: "./p" }]), "o/marketplace.json": market("other", []), "bad/marketplace.json": market("Bad", []), "text/marketplace.json": "nope", "both/marketplace.json": market("second", []), "both/.claude-plugin/marketplace.json": market("first", []),
}, [
  { op: "add", source: directory("c") }, { op: "add", source: directory("z") }, { op: "add", source: directory("o"), expectedId: "this" }, { op: "add", source: directory("o"), trustedId: "zcode-plugins-official" }, { op: "add", source: directory("o"), expectedId: "other" },
  { op: "add", source: directory("bad") }, { op: "add", source: directory("text") }, { op: "add", source: directory("empty") }, { op: "add", source: directory("both") }, { op: "add", source: { source: "file", path: "SCRATCH/no.json" } },
  ...["npm", "hostPattern", "pathPattern"].map((source) => ({ op: "add", source: { source } })), { op: "add", source: directory("c"), trustedId: "claude-plugins-official" }, { op: "add", source: directory("z"), trustedId: "zcode-plugins-official" }, { op: "add", source: { source: "file", path: "SCRATCH/z/marketplace.json" }, trustedId: "zcode-plugins-official" },
]);
const dep = (name: string, ...dependencies: string[]) => ({ name, source: "./all", strict: false, dependencies });
await run("local", "dependencies", {
  ...withClaude, "x/all/t": "t", "y/all/t": "t", "x/marketplace.json": market("x", [dep("a", "b"), dep("b", "c@x"), dep("c", "a"), dep("cross", "far@y"), dep("wild", "far@w"), dep("lost", "none"), dep("deep", "one", "two", "one"), dep("one", "two"), dep("two"), dep("shape", "@x")], { allowCrossMarketplaceDependenciesOn: ["w", "y"] }),
  "y/marketplace.json": market("y", [dep("far", "near"), dep("near"), dep("back", "two@x")]),
}, [
  { op: "add", source: directory("x") }, { op: "install", marketplace: "x", name: "cross" }, { op: "validate", marketplace: "x", name: "cross" }, { op: "add", source: directory("y") },
  ...["a", "cross", "wild", "lost", "deep", "shape"].flatMap((name) => [{ op: "install", marketplace: "x", name }, { op: "validate", marketplace: "x", name }]), { op: "install", marketplace: "y", name: "back" }, { op: "validate", marketplace: "y", name: "back" }, { op: "install", marketplace: "y", name: "back", allow: ["x"] }, { op: "install", marketplace: "x", name: "cross", allow: [] },
]);
await run("local", "update", { [K]: known(claude, { id: "good", source: directory("g") }, { id: "gone", source: directory("gone"), lastUpdated: T, zeta: 1 }, { id: "renamed", source: directory("r") }), "g/marketplace.json": market("good", [{ name: "p", source: "./p" }]), "r/marketplace.json": market("zcode-plugins-official", []) }, [
  { op: "update" }, { op: "update", marketplace: "none" }, { op: "update", marketplace: "gone" }, { op: "update", marketplace: "good" }, { op: "update", marketplace: "good", abort: true },
]);
await run("local", "failure cleared", { [K]: known(claude, { id: "good", source: directory("g"), description: "old", extra: true, cacheTransactionId: "t", lastRefreshFailure: { code: "plugin_marketplace_invalid", failedAt: T, message: "x" } }), "g/marketplace.json": market("good", []) }, [{ op: "update", marketplace: "good" }, { op: "update", marketplace: "good" }]);
const zip = { source: "url", type: "zip", url: "https://h.test/p.zip", sha256: "a".repeat(64) };
const shapes: Json[] = [
  { name: "plain", source: "./plain" }, { name: "missing", source: "./missing" }, { name: "none" }, { name: "npm", source: { source: "npm" } }, { name: "pip", source: { source: "pip" } }, { name: "tar", source: { source: "url", type: "tar", url: "https://h.test/x" } }, { name: "no-url", source: { source: "url" } }, { name: "zip", source: zip }, { name: "zip-sum", source: { ...zip, sha256: "zz" } }, { name: "zip-no-sum", source: { source: "url", type: "zip", url: "https://h.test/p.zip" } },
  { name: "zip-headers", source: { ...zip, headers: [] } }, { name: "zip-header", source: { ...zip, headers: { a: 1 } } }, { name: "zip-path", source: { ...zip, path: 1 } }, { name: "zip-strip", source: { ...zip, stripRoot: "x" } }, { name: "gh", source: { source: "github", repo: "o/r" } }, { name: "git", source: { source: "git", url: "https://g.test/r.git" }, lspServers: {}, settings: {}, channels: null, outputStyles: "x" }, { name: "sub", source: { source: "git-subdir", url: 5 } },
  { name: "mcpb", source: "./plain", strict: false, mcpServers: ["a.json", "b.mcpb"] }, { name: "options", source: "./empty", strict: false, userConfig: { need: { type: "string", title: "N", required: true }, has: { type: "string", title: "H", required: true, default: "d" } }, mcpServers: { s: { command: "${user_config.need}" } } }, { name: "wrong-name", source: "./plain" }, { name: "dep", source: "./plain", dependencies: ["nobody"] }, { name: "bundled", source: "filesystem" }, { name: "cached", source: "sea", cachePath: "SCRATCH/s/plain" },
];
await run("local", "validate a source", { "s/marketplace.json": market("shapes", shapes), "s/plain/.claude-plugin/plugin.json": manifest("plain", { settings: {}, mcpServers: { bad: 5 } }), "s/empty/x": "x", "e/marketplace.json": market("empty", []) }, [
  { op: "validateSource", source: directory("s") }, ...["plain", "options", "nobody"].map((pluginName) => ({ op: "validateSource", source: directory("s"), pluginName })), { op: "validateSource", source: directory("s"), expectedId: "other" }, { op: "validateSource", source: directory("e") }, { op: "validateSource", source: directory("none") }, { op: "validateSource", source: { source: "npm" } }, { op: "validateSource", source: directory("e"), abort: true },
]);
await run("local", "validate a path", {
  "m/marketplace.json": market("mk", [{ name: "p", source: "./p" }]), "m/p/.claude-plugin/plugin.json": manifest("p"), "good/.zcode-plugin/plugin.json": manifest(" good ", { mcpServers: { s: { command: "x" } } }), "bad/.claude-plugin/plugin.json": "{\"name\":", "unnamed/.codex-plugin/plugin.json": "{}", "text/.claude-plugin/plugin.json": "\"x\"", "plain/x": "x",
}, ["m", "m/marketplace.json", "m/p", "good", "good/.zcode-plugin/plugin.json", "bad", "unnamed", "text", "plain", "plain/x", "none"].map((path) => ({ op: "validateLocal", path: `SCRATCH/${path}` })));
await run("local", "bundled", {
  ...withClaude, "b/marketplace.json": market("bun", [{ name: "at", source: "filesystem", cachePath: "SCRATCH/storage/cache/bun/at/1.0.0", version: "1.0.0" }, { name: "computed", source: "sea", version: "2.0.0" }, { name: "default", source: "filesystem", cachePath: "SCRATCH/none", strict: false }, { name: "gone", source: "sea" }]),
  "storage/cache/bun/at/1.0.0/.claude-plugin/plugin.json": manifest("at", { version: "1.0.0" }), "storage/cache/bun/computed/2.0.0/x": "x", "storage/cache/bun/default/0.0.0/x": "x",
}, [{ op: "add", source: directory("b") }, ...["at", "computed", "default", "gone"].flatMap((name) => [{ op: "install", marketplace: "bun", name }, { op: "describe", marketplace: "bun", name }])]);
await run("local", "roll back", { ...withClaude, "x/marketplace.json": market("x", [{ name: "top", source: "./gone", dependencies: ["low"] }, { name: "low", source: "./low" }]), "x/low/.claude-plugin/plugin.json": manifest("low"), "x/low/new": "n", "storage/cache/x/low/1.2.3/old": "o", [I]: j({ version: 1, plugins: [{ id: "low@x", name: "low", marketplace: "x", version: "1.2.3", installPath: "SCRATCH/storage/cache/x/low/1.2.3", installedAt: T, scope: "user", note: "kept" }] }) }, [
  { op: "add", source: directory("x") }, { op: "install", marketplace: "x", name: "top" }, { op: "install", marketplace: "x", name: "low" }, { op: "install", marketplace: "x", name: "low", abort: true }, { op: "add", source: directory("x"), abort: true }, { op: "ensure", marketplace: "x", abort: true }, { op: "uninstall", pluginId: "low@x", removeCache: true, keepData: true },
]);
await run("local", "lazy", { [K]: known(claude, { id: "late", source: directory("l") }, { id: "dead", source: directory("dead") }), "l/marketplace.json": market("late", [{ name: "p", source: "./p" }]), "l/p/.claude-plugin/plugin.json": manifest("p") }, [
  { op: "describe", marketplace: "late", name: "p" }, { op: "describe", marketplace: "dead", name: "p" }, { op: "validate", marketplace: "dead", name: "p" }, { op: "install", marketplace: "dead", name: "p" }, { op: "describe", marketplace: "who", name: "p" }, { op: "validate", marketplace: "who", name: "p" }, { op: "install", marketplace: "who", name: "p" }, { op: "ensure", marketplace: "late" },
]);

// D
const archiveOf = (entries: Record<string, string>): string => {
  const parts: Buffer[] = [], central: Buffer[] = [];
  let offset = 0;
  for (const [name, data] of Object.entries(entries)) {
    const raw = Buffer.from(data), file = Buffer.from(name), mode = name.endsWith("/") ? 0o40755 : 0o100644;
    const local = Buffer.alloc(30); local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4); local.writeUInt32LE(crc32(raw), 14); local.writeUInt32LE(raw.length, 18); local.writeUInt32LE(raw.length, 22); local.writeUInt16LE(file.length, 26);
    const head = Buffer.alloc(46); head.writeUInt32LE(0x02014b50, 0); head.writeUInt16LE(0x0314, 4); head.writeUInt16LE(20, 6); head.writeUInt32LE(crc32(raw), 16); head.writeUInt32LE(raw.length, 20); head.writeUInt32LE(raw.length, 24); head.writeUInt16LE(file.length, 28); head.writeUInt32LE((mode << 16) >>> 0, 38); head.writeUInt32LE(offset, 42);
    parts.push(local, file, raw); central.push(head, file); offset += 30 + file.length + raw.length;
  }
  const list = Buffer.concat(central), end = Buffer.alloc(22), n = Object.keys(entries).length; end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(n, 8); end.writeUInt16LE(n, 10); end.writeUInt32LE(list.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, list, end]).toString("hex");
};
const digest = (archive: string) => new Bun.CryptoHasher("sha256").update(Buffer.from(archive, "hex")).digest("hex");
const URL_ = "https://h.test/market.json";
const ok = (body: string) => ({ status: 200, statusText: "OK", body });
const to = (location: string, status = 302) => ({ status, headers: { location } });
const add = (url: string, extra: Json = {}) => ({ op: "add", source: { source: "url", url, ...extra } });
const web = market("web", [{ name: "p", source: { source: "github", repo: "o/r" } }]);
const auth = { headers: { authorization: "secret" } };
await run("remote", "json", withClaude, [
  add(URL_, auth), add("https://h.test/a", auth), add("https://h.test/away", auth), add("https://h.test/loop"), add("https://h.test/blind"), add("https://h.test/404"), add("https://h.test/304"), add("https://h.test/text"), add("https://h.test/list"), add("https://h.test/gone"), add("https://h.test/five"), add("https://h.test/official"), { op: "validateSource", source: { source: "url", url: URL_ } }, { op: "update", marketplace: "web" },
], {
  [URL_]: ok(web), "https://h.test/a": to("market.json", 301), "https://h.test/away": to("https://cdn.test/m"), "https://cdn.test/m": to("https://cdn.test/n", 308), "https://cdn.test/n": ok(web), "https://h.test/loop": to("/loop", 307), "https://h.test/blind": { status: 303 }, "https://h.test/404": { status: 404, statusText: "Not Found" }, "https://h.test/304": { status: 304, statusText: "Not Modified" },
  "https://h.test/text": ok("<html>"), "https://h.test/list": ok("[]"), "https://h.test/five": to("/4"), "https://h.test/4": to("/3"), "https://h.test/3": to("/2"), "https://h.test/2": to("/1"), "https://h.test/1": to("/market.json"), "https://h.test/official": ok(market("claude-plugins-official", [])),
});
const pack = archiveOf({ "p/": "", "p/.claude-plugin/plugin.json": manifest("zipped", { version: "4.0.0" }), "p/x": "x" }), wide = archiveOf({ "a/x": "x", "b/x": "x" });
const zipped = (name: string, url: string, archive: string, extra: Json = {}) => ({ name, source: { source: "url", type: "zip", url, sha256: digest(archive), ...extra } });
await run("remote", "zip", withClaude, [
  { op: "add", source: { source: "settings", marketplace: { name: "z", plugins: [zipped("zipped", "https://h.test/p.zip", pack, { headers: { "x-k": "v" } }), zipped("other", "https://h.test/p.zip", pack), zipped("wide", "https://h.test/w.zip", wide), { ...zipped("loose", "https://h.test/w.zip", wide), strict: false }, zipped("inner", "https://h.test/p.zip", pack, { path: "p", stripRoot: false }), zipped("wrong", "https://h.test/w.zip", pack), zipped("down", "https://h.test/500", pack)] } } },
  ...["zipped", "other", "wide", "loose", "inner", "wrong", "down"].flatMap((name) => [{ op: "install", marketplace: "z", name }, { op: "validate", marketplace: "z", name }]), { op: "describe", marketplace: "z", name: "zipped" }, { op: "describe", marketplace: "z", name: "other" }, { op: "describe", marketplace: "z", name: "down" },
], { "https://h.test/p.zip": { status: 200, archive: pack }, "https://h.test/w.zip": { status: 200, archive: wide }, "https://h.test/500": { status: 500 } });
const API = "https://api.github.com/repos/o/";
const repo = archiveOf({ "o-r-1/": "", "o-r-1/marketplace.json": market("hub", [{ name: "p", source: "./p" }, { name: "sub", source: { source: "git-subdir", url: "o/r", path: "p", ref: "v1" } }, { name: "pinned", source: { source: "github", repo: "o/r", commit: "abc", ref: "v1" } }, { name: "nowhere", source: { source: "github", repo: "o/r", path: "none" } }, { name: "whole", source: { source: "url", url: "https://github.com/o/r" } }, { name: "elsewhere", source: { source: "git", url: "https://g.test/r.git" } }, { name: "repoless", source: { source: "github" } }]), "o-r-1/in/m.json": market("deep", []), "o-r-1/p/.claude-plugin/plugin.json": manifest("p") });
await run("remote", "github", withClaude, [
  { op: "add", source: { source: "github", repo: "o/r" } }, { op: "add", source: { source: "github", repo: "o/r", ref: "v1", path: "in/m.json" } }, { op: "add", source: { source: "github", repo: "o/none" } }, { op: "add", source: { source: "git", url: "https://github.com/o/r.git" } }, { op: "add", source: { source: "github", repo: "o/500" } }, { op: "add", source: { source: "github", repo: "o/404" } }, { op: "add", source: { source: "git", url: "https://github.com/o/none.git" } },
  ...["p", "sub", "pinned", "nowhere", "whole", "elsewhere", "repoless"].flatMap((name) => [{ op: "install", marketplace: "hub", name }]), { op: "validate", marketplace: "hub", name: "sub" }, { op: "validate", marketplace: "hub", name: "elsewhere" }, { op: "update", marketplace: "hub" },
], { [`${API}r/zipball/HEAD`]: { status: 200, archive: repo },[`${API}r/zipball/v1`]: { status: 200, archive: repo }, [`${API}r/zipball/abc`]: { status: 200, archive: repo }, [`${API}none/zipball/HEAD`]: { status: 200, archive: archiveOf({ "a/x": "x" }) }, [`${API}500/zipball/HEAD`]: { status: 500 }, [`${API}404/zipball/HEAD`]: { status: 404 } });
const list = j([{ name: "p", icon: "plugins/p.png", mimeType: "image/png", extra: "/machine/path" }, { name: "q", icon: "plugins/q.png" }, { name: "r", icon: "../r.png" }]);
const official = market("claude-plugins-official", [{ name: "p", source: "./p" }, { name: "q", icon: "own" }, { name: "r" }]);
const claudeAt = { [K]: known({ id: "claude-plugins-official", source: { source: "url", url: URL_ } }) };
const icons = `${ICONS}icon-sources.json`;
await run("remote", "icons", claudeAt, [{ op: "update" }], { [URL_]: ok(official), [icons]: ok(list) });
await run("remote", "icons from the cache", { ...claudeAt, "storage/icon-sources.json": list }, [{ op: "update" }], { [URL_]: ok(official), [icons]: { status: 500 } });
await run("remote", "icons empty", { ...claudeAt, "storage/icon-sources.json": list }, [{ op: "update" }], { [URL_]: ok(official), [icons]: ok("[]") });
await run("remote", "icons hang", { ...claudeAt, "storage/icon-sources.json": list }, [{ op: "update" }], { [URL_]: ok(official), [icons]: { hang: true } });
await run("remote", "no icons", claudeAt, [{ op: "update" }], { [URL_]: ok(official) });
await run("remote", "market hangs", claudeAt, [{ op: "update" }, { op: "ensure", marketplace: "claude-plugins-official" }], { [URL_]: { hang: true }, [icons]: ok(list) });
await run("remote", "enrich", { "storage/marketplaces/claude-plugins-official/marketplace.json": official }, [{ op: "enrich" }, { op: "enrich" }], { [icons]: ok(list) });
await run("remote", "enrich nothing", {}, [{ op: "enrich" }], { [icons]: ok(list) });
await run("remote", "enrich without a list", { "storage/marketplaces/claude-plugins-official/marketplace.json": official }, [{ op: "enrich" }]);

// E
const repository = { "repository/.claude-plugin/marketplace.json": market("cloned", [{ name: "p", source: "./p" }, { name: "far", source: { source: "git", url: "https://g.test/far.git", ref: "main" } }, { name: "pin", source: { source: "git", url: "git@g.test:pin.git", sha: "abc", path: "p" } }, { name: "nowhere", source: { source: "git-subdir", url: "https://g.test/far.git", path: "none" } }]), "repository/p/.claude-plugin/plugin.json": manifest("p"), "repository/.claude-plugin/plugin.json": manifest("far", { version: "7.0.0" }) };
const git = (extra: Json = {}) => ({ op: "add", source: { source: "git", url: "https://g.test/m.git", ...extra } });
await run("git", "clone", { ...withClaude, ...repository }, [git(), git({ ref: "v2" }), git({ sparsePaths: ["a", "b c"] }), git({ path: "none.json" }), { op: "add", source: { source: "github", repo: "o/r", sparsePaths: ["a"] } }, ...["p", "far", "pin", "nowhere"].map((name) => ({ op: "install", marketplace: "cloned", name })), { op: "validate", marketplace: "cloned", name: "pin" }, { op: "describe", marketplace: "cloned", name: "nowhere" }, git({ path: "../out" })]);
await run("git", "retries", { ...withClaude, ...repository, "git-fail-1": "error: RPC failed; curl 56\n", "git-fail-2": "fatal: early EOF\n", "git-fail-4": "fatal: repository not found\n", "git-fail-5": "Recv failure\n", "git-fail-6": "Recv failure\n", "git-fail-7": "Connection reset\n", "git-fail-9": "fatal: bad path\n", "git-fail-11": "error: pathspec\n" }, [git(), git(), git(), git({ sparsePaths: ["a"] }), { op: "install", marketplace: "cloned", name: "pin" }, git({ ref: "late" }), { ...git(), abort: true }]);
await run("git", "archive first", { ...withClaude, ...repository }, [{ op: "add", source: { source: "github", repo: "o/r", ref: "v1" } }, { op: "add", source: { source: "github", repo: "o/s" } }], { [`${API}r/zipball/v1`]: { status: 404 }, [`${API}s/zipball/HEAD`]: { status: 200, archive: archiveOf({ "a/": "", "a/.gitmodules": "", "a/marketplace.json": market("never", []) }) } });
writeFileSync(new URL("./marketplace_steps_probe.out", import.meta.url), LOG.join("\n") + "\n");
console.log(`marketplace_steps_probe: ${LOG.length} cases, steps ${j(count)}`);
process.exit(0);
