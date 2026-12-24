// Lane t23 run 7: the ORIGINAL's adapters/src/plugins/{atomic-directory, official-marketplace,
// zip-source, github-archive-source}.ts. One JSON object per line, `kind` says which part:
//   recover:  { name, target, before, result, after }   recoverAtomicTargetSync
//   activate, write: { name, steps }                    the steps of a flow, see the functions below
//   official: { name, steps }
//   zip, github: { name, input, archive, answers, result, requests, left }
// A tree is { path: text | null (a directory) | { link } }. Masks: SCRATCH (the case's directory),
// UUID, `.stage-RANDOM`, OWNPID (this process), DEADPID (2147483647).
// No network at all: the HTTP adapter the zip source creates is replaced by one that answers from
// `answers` (url -> { status, statusText?, headers?, archive? }); archives are hexadecimal.
// Run: ./x js lanes/t23/plugin_sources_probe.ts  (writes lanes/t23/plugin_sources_probe.out)
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { crc32, deflateRawSync } from "node:zlib";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
// The probe deletes nothing: raise RUN to record again.
const RUN = 1;
const ROOT = `/path/to/polybius-dev/target/t23/probe-scratch/plugin-sources-${RUN}`;
if (existsSync(ROOT)) throw new Error(`${ROOT} exists: raise RUN`);
type Json = any;
let answers: Json = {};
let requests: Json[] = [];
Bun.plugin({
  name: "http",
  setup(build) {
    build.onLoad({ filter: /adapters\/src\/http\/index\.ts$/ }, () => ({
      loader: "ts",
      contents: `export function createNodeWebFetchHttpClientAdapter(options) { return { request: (request) => globalThis.__answer(request, options) }; }`,
    }));
  },
});
(globalThis as Json).__answer = async (request: Json, options: Json) => {
  requests.push({ url: request.url, headers: request.headers ?? null, method: request.method, redirect: request.redirect, maxResponseBytes: request.maxResponseBytes });
  if (options.timeoutMs !== 180_000 || options.maxResponseBytes !== request.maxResponseBytes) throw new Error("other client options");
  const answer = answers[request.url];
  if (!answer) throw new Error(`no answer for ${request.url}`);
  return { url: request.url, status: answer.status, statusText: answer.statusText ?? "", headers: answer.headers ?? {}, body: new Uint8Array(Buffer.from(answer.archive ?? "", "hex")) };
};
const atomic = await import(`${SRC}/atomic-directory.ts`);
const official = await import(`${SRC}/official-marketplace.ts`);
const zip = await import(`${SRC}/zip-source.ts`);
const github = await import(`${SRC}/github-archive-source.ts`);
const LOG: string[] = [];
let base = ROOT;
const mask = (text: string) =>
  text.replaceAll(base, "SCRATCH").replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID").replace(/zcode-plugin-zip-[A-Za-z0-9]+/g, "TEMP").replace(/\.stage-[A-Za-z0-9_-]+/g, ".stage-RANDOM").replaceAll(`"ownerPid":${process.pid},`, '"ownerPid":OWNPID,').replaceAll(`\\"ownerPid\\":${process.pid},`, '\\"ownerPid\\":OWNPID,');
const say = (value: unknown) => LOG.push(mask(JSON.stringify(value)));
let cases = 0;
const fresh = (name: string) => { base = join(ROOT, `${cases++}-${name}`); mkdirSync(base, { recursive: true }); };
const build = (tree: Json) => {
  for (const [path, entry] of Object.entries(tree) as [string, Json][]) {
    const full = join(base, path);
    mkdirSync(dirname(full), { recursive: true });
    if (entry === null) mkdirSync(full, { recursive: true });
    else if (typeof entry === "object") symlinkSync(entry.link, full);
    else writeFileSync(full, entry.replaceAll("OWNPID", String(process.pid)).replaceAll("DEADPID", "2147483647").replaceAll("SCRATCH", base));
  }
};
const dump = (root = base, prefix = ""): Json => {
  const tree: Json = {};
  for (const name of readdirSync(root).sort()) {
    const full = join(root, name), info = lstatSync(full);
    if (info.isSymbolicLink()) tree[prefix + name] = { link: readlinkSync(full) };
    else if (info.isDirectory()) { tree[prefix + name] = null; Object.assign(tree, dump(full, `${prefix}${name}/`)); }
    else tree[prefix + name] = readFileSync(full, "utf8");
  }
  return tree;
};
const attempt = async (run: () => unknown) => { try { return { value: (await run()) ?? null }; } catch (error) { return { error: (error as Error).message }; } };

// recover
const marker = (extra: Json = {}, pid = "DEADPID") => JSON.stringify({ hadTarget: true, mode: "standalone", ownerId: "other-owner", ownerPid: 0, stageName: ".t.stage-old", transactionId: "tx-1", version: 2, ...extra }).replace('"ownerPid":0', `"ownerPid":${pid}`);
const both = { "t/new": "new", ".t.backup/old": "old" };
const coordinated = { mode: "coordinated", authorityPath: "SCRATCH/authority.json" };
const M = ".t.transaction.json";
for (const [name, before, target] of [
  ["nothing", {}], ["target", { "t/new": "new" }], ["backup", { ".t.backup/old": "old" }], ["both", both],
  ["v1", { ...both, [M]: '{"version":1,"stageName":".t.stage-old"}', ".t.stage-old/x": "x" }], ["v1-foreign-stage", { ...both, [M]: '{"version":1,"stageName":"other"}', "other/x": "x" }],
  ["standalone-dead", { ...both, [M]: marker(), ".t.stage-old/x": "x" }], ["standalone-dead-backup", { ".t.backup/old": "old", [M]: marker() }],
  ["committed-both", { ...both, [M]: marker(coordinated), "authority.json": '{"a":[{"cacheTransactionId":"tx-1"}]}' }],
  ["committed-backup", { ".t.backup/old": "old", [M]: marker(coordinated), "authority.json": '[[{"b":{"cacheTransactionId":"tx-1"}}]]' }],
  ["committed-target", { "t/new": "new", [M]: marker(coordinated), "authority.json": '{"cacheTransactionId":"tx-1"}' }],
  ["uncommitted-backup", { ...both, [M]: marker(coordinated), "authority.json": '{"a":{"cacheTransactionId":"tx-2"}}' }],
  ["uncommitted-new", { "t/new": "new", [M]: marker({ ...coordinated, hadTarget: false }) }], ["uncommitted-had", { "t/new": "new", [M]: marker(coordinated) }],
  ["authority-recovers", { ...both, [M]: marker(coordinated), ".authority.json.backup": '{"cacheTransactionId":"tx-1"}' }], ["authority-absent-path", { ...both, [M]: marker({ mode: "coordinated" }) }],
  ["alive-both", { ...both, [M]: marker({}, "1") }], ["alive-target", { "t/new": "new", [M]: marker({}, "1") }], ["alive-target-new", { "t/new": "new", [M]: marker({ hadTarget: false }, "1") }],
  ["alive-committed", { ...both, [M]: marker(coordinated, "1"), "authority.json": '{"cacheTransactionId":"tx-1"}' }], ["alive-uncommitted", { ...both, [M]: marker(coordinated, "1") }],
  ["own-pid-other-owner", { ...both, [M]: marker({}, "OWNPID") }],
  ["bad-pid", { ...both, [M]: marker({}, "0") }], ["bad-pid-fraction", { ...both, [M]: marker({}, "1.5") }], ["bad-version", { ...both, [M]: marker({ version: 3 }, "1") }], ["bad-mode", { ...both, [M]: marker({ mode: "x" }, "1") }], ["bad-authority", { ...both, [M]: marker({ authorityPath: 5 }, "1") }],
  ["bad-json", { ...both, [M]: "{" }], ["null-json", { ...both, [M]: "null" }], ["list-json", { ...both, [M]: "[]" }],
  ["file", { "f.json": "new", ".f.json.backup": "old", ".f.json.transaction.json": marker({ stageName: ".f.json.stage-old" }), ".f.json.stage-old": "stage" }, "f.json"],
] as [string, Json, string?][]) {
  fresh(`recover-${name}`); build(before);
  const result = await attempt(() => atomic.recoverAtomicTargetSync(join(base, target ?? "t")));
  say({ kind: "recover", name, target: target ?? "t", before, result, after: dump() });
}

// activate: each step is [what, result, tree]
const T = () => join(base, "t"), S = () => join(base, "source");
const flow = async (kind: string, name: string, before: Json, run: (step: (what: string, action: () => unknown) => Promise<Json>) => Promise<void>) => {
  fresh(`${kind}-${name}`); build(before);
  const steps: Json[] = [];
  await run(async (what, action) => {
    let kept: Json;
    const result = await attempt(async () => { kept = await action(); return typeof kept === "string" ? kept : null; });
    steps.push([what, result, dump()]);
    return kept;
  });
  say({ kind, name, before, steps });
};
const source = { "source/a": "A", "source/sub/b": "B", "source/empty": null };
const old = { "t/old": "old" };
await flow("activate", "new-finalize", source, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("finalize", () => a.finalize()); await step("finalize", () => a.finalize()); await step("rollback", () => a.rollback()); });
await flow("activate", "old-finalize", { ...source, ...old }, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("recover", () => atomic.recoverAtomicTargetSync(T())); await step("finalize", () => a.finalize()); await step("recover", () => atomic.recoverAtomicTargetSync(T())); });
await flow("activate", "old-rollback", { ...source, ...old }, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("rollback", () => a.rollback()); await step("rollback", () => a.rollback()); });
await flow("activate", "new-rollback", source, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("recover", () => atomic.recoverAtomicTargetSync(T())); await step("rollback", () => a.rollback()); });
await flow("activate", "prepare", old, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ targetPath: T(), prepare: async (staged: string) => writeFileSync(join(staged, "made"), "made") })); await step("finalize", () => a.finalize()); });
await flow("activate", "prepare-fails", { ...source, ...old }, async (step) => { await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T(), prepare: async () => { throw new Error("prepare failed"); } })); await step("activate-again", async () => { const a = await atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() }); await a.finalize(); }); });
await flow("activate", "twice", { ...source, ...old }, async (step) => { const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("activate-again", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); await step("finalize", () => a.finalize()); });
await flow("activate", "coordinated", { ...source, ...old, "authority.json": "{}" }, async (step) => {
  const a = await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T(), authorityPath: join(base, "authority.json") }));
  await step("recover", () => atomic.recoverAtomicTargetSync(T()));
  await step("commit", () => atomic.writeFileAtomically(join(base, "authority.json"), JSON.stringify({ x: [{ cacheTransactionId: a.transactionId }] })));
  await step("recover", () => atomic.recoverAtomicTargetSync(T())); await step("finalize", () => a.finalize());
});
await flow("activate", "cancelled", { ...source, ...old }, async (step) => { await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T(), signal: AbortSignal.abort() })); });
await flow("activate", "cancelled-in-prepare", { ...source, ...old }, async (step) => { const c = new AbortController(); await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T(), signal: c.signal, prepare: async () => c.abort() })); });
await flow("activate", "foreign-writer", { ...source, ...old, [M]: marker({}, "1") }, async (step) => { await step("activate", () => atomic.activateDirectoryAtomically({ sourcePath: S(), targetPath: T() })); });
await flow("activate", "replace", { ...source, ...old }, async (step) => { await step("replace", () => atomic.replaceDirectoryAtomically({ sourcePath: S(), targetPath: T() })); });
await flow("write", "new", {}, async (step) => { await step("write", () => atomic.writeFileAtomically(join(base, "deep/dir/f.json"), "one")); });
await flow("write", "over", { "f.json": "zero" }, async (step) => { await step("write", () => atomic.writeFileAtomically(join(base, "f.json"), "one")); });
await flow("write", "over-directory", { "f.json/x": "x" }, async (step) => { await step("write", () => atomic.writeFileAtomically(join(base, "f.json"), "one")); await step("recover", () => atomic.recoverAtomicTargetSync(join(base, "f.json"))); });
await flow("write", "recovers", { ".f.json.backup": "old" }, async (step) => { await step("write", () => atomic.writeFileAtomically(join(base, "f.json"), "one")); });

// official
const O = "zcode-plugins-official";
const bundled = (plugins: Json, extra: Json = {}) => ({ name: O, description: "bundled", plugins, ...extra });
const doOfficial = (step: Json) => (kind: "bundled" | "cdn", manifest: Json) => step([kind, manifest] as Json, () => (kind === "bundled" ? official.writeBundledOfficialMarketplacePartitionSync({ manifest, storageRoot: base }) : official.writeCdnOfficialMarketplacePartitionSync({ manifest, storageRoot: base })));
for (const [name, before, sequence] of [
  ["bundled", {}, [["bundled", bundled([{ name: "a", v: 1 }, { name: "b" }, { name: "" }, {}, 5])]]],
  ["cdn", {}, [["cdn", { name: O, plugins: [{ name: "c" }], owner: "x" }]]],
  ["both", {}, [["bundled", bundled([{ name: "a", v: 1 }, { name: "b" }], { only: "bundled" })], ["cdn", { name: O, description: "cdn", plugins: [{ name: "b", v: 2 }, { v: 3 }, "x"], 7: "seven" }], ["bundled", bundled([{ name: "z" }])]]],
  ["wrong-name", {}, [["bundled", { name: "other", plugins: [] }], ["cdn", {}]]],
  ["bad-partition", { [`marketplaces/${O}/bundled-marketplace.json`]: '{"version":2,"manifest":{"plugins":[{"name":"x"}]}}', [`marketplaces/${O}/cdn-marketplace.json`]: "[" }, [["bundled", bundled("none")], ["cdn", { name: O }]]],
] as [string, Json, [("bundled" | "cdn"), Json][]][])
  await flow("official", name, before, async (step) => { for (const [kind, manifest] of sequence) { await doOfficial(step)(kind, manifest); await step("roots", () => JSON.stringify(official.loadBundledOfficialPluginRootsSync(base) ?? null)); } });
await flow("official", "roots", {}, async (step) => {
  const cache = join(base, "cache", O);
  await doOfficial(step)("bundled", bundled([
    { name: "a", cachePath: join(cache, "a", "1.0") }, { name: "b", cachePath: join(cache, "b") }, { name: "c", cachePath: join(cache, "a", "1.0") }, { name: "d", cachePath: join(cache, "d", "..", "d2", "x") }, { name: "../e", cachePath: join(base, "cache", "e", "1") },
    { name: "f", cachePath: 5 }, { name: "g" }, { cachePath: join(cache, "g", "1") }, { name: "h", cachePath: join(cache, "h", "..x") }, { name: "i", cachePath: join(cache, "i", "...", "1") }, { name: "j", cachePath: `${join(cache, "j")}/./2/` },
  ]));
  await step("roots", () => JSON.stringify(official.loadBundledOfficialPluginRootsSync(base)));
});

// zip and github
interface Entry { name: string; data?: string; mode?: number; flags?: number; method?: number; size?: number }
const archiveOf = (entries: Entry[]): string => {
  const parts: Buffer[] = [], central: Buffer[] = [];
  let offset = 0;
  for (const { name, data = "", mode = name.endsWith("/") ? 0o40755 : 0o100644, flags = 0, method = 8, size } of entries) {
    const raw = Buffer.from(data), packed = method === 8 ? deflateRawSync(raw) : raw, file = Buffer.from(name);
    const local = Buffer.alloc(30); local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4); local.writeUInt16LE(flags, 6); local.writeUInt16LE(method, 8); local.writeUInt32LE(crc32(raw), 14); local.writeUInt32LE(packed.length, 18); local.writeUInt32LE(size ?? raw.length, 22); local.writeUInt16LE(file.length, 26);
    const head = Buffer.alloc(46); head.writeUInt32LE(0x02014b50, 0); head.writeUInt16LE(0x0314, 4); head.writeUInt16LE(20, 6); head.writeUInt16LE(flags, 8); head.writeUInt16LE(method, 10); head.writeUInt32LE(crc32(raw), 16); head.writeUInt32LE(packed.length, 20); head.writeUInt32LE(size ?? raw.length, 24); head.writeUInt16LE(file.length, 28); head.writeUInt32LE((mode << 16) >>> 0, 38); head.writeUInt32LE(offset, 42);
    parts.push(local, file, packed); central.push(head, file); offset += 30 + file.length + packed.length;
  }
  const directory = Buffer.concat(central), end = Buffer.alloc(22); end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(directory.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, directory, end]).toString("hex");
};
const digest = (archive: string) => new Bun.CryptoHasher("sha256").update(Buffer.from(archive, "hex")).digest("hex");
const single = archiveOf([{ name: "root/" }, { name: "root/plugin.txt", data: "hello ".repeat(40) }, { name: "root/sub/x", data: "x", method: 0 }]);
const U = "https://h.test/p.zip";
const ok = (archive: string) => ({ [U]: { status: 200, archive } });
const run = async (kind: "zip" | "github", name: string, input: Json, given: Json, call: (input: Json) => Promise<Json>) => {
  fresh(`${kind}-${name}`); process.env.TMPDIR = base;
  answers = given; requests = [];
  const result = await attempt(async () => {
    const found = await call(input);
    const tree = dump(found.path), path = found.path;
    await found.cleanup();
    return { path: path.replace(/zcode-plugin-zip-[^/]+/, "TEMP"), tree };
  });
  say({ kind, name, input, answers: given, result, requests, left: readdirSync(base).length });
};
const http = (name: string, given: Json, input: Json = {}) => run("zip", name, { url: U, ...input }, given, zip.resolveHttpZipSource);
await http("plain", ok(single)); await http("no-strip", ok(single), { stripRoot: false }); await http("path", ok(single), { path: "root/sub" }); await http("path-slash", ok(single), { path: "root/sub/" }); await http("path-missing", ok(single), { path: "root/nope" }); await http("path-file", ok(single), { path: "root/plugin.txt" });
for (const path of ["../x", "/abs", "a\\b", "C:/x", "", ".", "a//b", "a/./b", "a\0b"]) await http(`path-unsafe-${encodeURIComponent(path).replaceAll("%", "_")}`, {}, { path });
await http("sha", ok(single), { sha256: digest(single).toUpperCase() }); await http("sha-mismatch", ok(single), { sha256: "0".repeat(64) }); await http("sha-bad", {}, { sha256: "xyz" });
await run("zip", "strict", { url: U, sha256: digest(single) }, ok(single), zip.resolveZipPluginSource); await run("zip", "strict-bad", { url: U, sha256: "" }, {}, zip.resolveZipPluginSource); await run("zip", "strict-order", { url: "x", sha256: "", headers: { cookie: "1" } }, {}, zip.resolveZipPluginSource);
for (const [index, url] of ["nope", "http://h.test/x", "ftp://h.test/x", "http://127.0.0.1:9/x", "http://127.1/x", "http://127.0.0.999/x", "http://localhost/x", "http://[::1]/x", "http://LOCALHOST/x"].entries()) await http(`url-${index}`, {}, { url });
await http("header-denied", {}, { headers: { "X-A": "1", Authorization: "x" } }); await http("header-ok", ok(single), { headers: { "X-A": "1" } });
await http("redirect", { [U]: { status: 302, headers: { location: "/other.zip" } }, "https://h.test/other.zip": { status: 307, headers: { location: "https://cdn.test/x" } }, "https://cdn.test/x": { status: 200, archive: single } }, { headers: { "X-A": "1" } });
await http("redirect-none", { [U]: { status: 301 } }); await http("redirect-loop", { [U]: { status: 303, headers: { location: U } } }); await http("redirect-plain-http", { [U]: { status: 308, headers: { location: "http://h.test/x" } } });
await http("status-304", { [U]: { status: 304, statusText: "Not Modified" } }); await http("status-404", { [U]: { status: 404, statusText: "Not Found" } }); await http("no-answer", {});
const manifest = (directory: string) => ({ name: `${directory}/plugin.json`, data: "{}" });
await http("manifest-root", ok(archiveOf([manifest(".claude-plugin")]))); await http("manifest-codex", ok(archiveOf([manifest(".codex-plugin")]))); await http("manifest-below", ok(archiveOf([{ name: "r/.zcode-plugin/plugin.json", data: "{}" }])));
await http("two-roots", ok(archiveOf([{ name: "a/x", data: "1" }, { name: "b/x", data: "2" }]))); await http("two-roots-single", ok(archiveOf([{ name: "a/x", data: "1" }, { name: "b/x", data: "2" }])), { requireSingleRoot: true }); await http("one-file", ok(archiveOf([{ name: "f", data: "1" }]))); await http("empty", ok(archiveOf([]))); await http("empty-single", ok(archiveOf([])), { requireSingleRoot: true });
await http("symlink", ok(archiveOf([{ name: "r/l", data: "x", mode: 0o120777 }]))); await http("fifo", ok(archiveOf([{ name: "r/l", mode: 0o010644 }]))); await http("encrypted", ok(archiveOf([{ name: "r/e", data: "x", flags: 1 }]))); await http("mode-zero", ok(archiveOf([{ name: "r/z", data: "z", mode: 0 }]))); await http("dir-by-mode", ok(archiveOf([{ name: "r/d", mode: 0o40755 }, { name: "r/d/f", data: "f" }])));
for (const [index, name] of ["../x", "/x", "a/../b", "a\\b", "C:/x", "a//b", "./a", "a/./b"].entries()) await http(`entry-${index}`, ok(archiveOf([{ name, data: "x" }])));
await http("huge", ok(archiveOf([{ name: "r/h", data: "x", size: 52428801 }]))); await http("size-wrong", ok(archiveOf([{ name: "r/h", data: "xyz", size: 2 }]))); await http("size-short", ok(archiveOf([{ name: "r/h", data: "xyz", size: 9 }]))); await http("stored-size", ok(archiveOf([{ name: "r/h", data: "xyz", size: 9, method: 0 }]))); await http("method", ok(archiveOf([{ name: "r/h", data: "xyz", method: 12 }])));
await http("garbage", ok("00112233")); await http("nothing", ok("")); await http("file-under-file", ok(archiveOf([{ name: "r/a", data: "1" }, { name: "r/a/b", data: "2" }]))); await http("duplicate", ok(archiveOf([{ name: "r/a", data: "1" }, { name: "r/a", data: "2" }])));

const G = (pin = "HEAD") => `https://api.github.com/repos/o/r/zipball/${pin}`;
const hub = (name: string, given: Json, input: Json = {}) => run("github", name, { url: "https://github.com/o/r", ...input }, given, github.resolveGitHubArchiveSource);
const repository = (extra: Entry[] = []) => ({ [G()]: { status: 200, archive: archiveOf([{ name: "o-r-1/" }, { name: "o-r-1/a/b/plugin.txt", data: "p" }, { name: "o-r-1/top", data: "t" }, ...extra]) } });
await hub("plain", repository()); await hub("path", repository(), { path: "a/b" }); await hub("path-dot", repository(), { path: "./a" }); await hub("path-escape", repository(), { path: "../x" }); await hub("path-missing", repository(), { path: "nope" }); await hub("not-github", {}, { url: "https://h.test/o/r" });
await hub("pin", { [G("v%2F1")]: { status: 200, archive: single } }, { pin: " v/1 " }); await hub("missing", { [G()]: { status: 404, statusText: "Not Found" } }); await hub("two-roots", { [G()]: { status: 200, archive: archiveOf([{ name: "a/x" }, { name: "b/x" }]) } });
await hub("submodules", repository([{ name: "o-r-1/.gitmodules", data: "" }]), { path: "a/b" });
for (const [name, path, text] of [["root", ".gitattributes", "*.bin filter=lfs diff=lfs"], ["root-other", ".gitattributes", "*.bin filter=lfsx\n# filter=lf"], ["parent", "a/.gitattributes", "x\n* filter=lfs"], ["selected", "a/b/.gitattributes", "* filter=lfs\n"], ["below", "a/b/c/.gitattributes", "* filter=lfs -text"], ["beside", "z/.gitattributes", "* filter=lfs"]] as const)
  for (const selected of [undefined, "a/b"]) await hub(`lfs-${name}-${selected ? "path" : "whole"}`, repository([{ name: `o-r-1/${path}`, data: text }]), selected ? { path: selected } : {});

writeFileSync(`${process.cwd()}/lanes/t23/plugin_sources_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} cases`);
