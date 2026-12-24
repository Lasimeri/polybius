// Lane t23 run 10: the ORIGINAL's bootstrap/src/lib/plugin-storage-lock.ts and
// bootstrap/src/app/{official-plugin-cache-fs, official-plugin-seed-lock,
// official-plugin-definitions, official-plugin-runtime, plugin-runtime-features}.ts.
// One JSON object per line, `kind` first:
//   definitions  the table (the author link is left out of the record: a vendor address)
//   ids          the ids that are on by default, the ids and path lists other files name
//   hosts        resolveOfficialPluginHostMcpServerNames(id)
//   retry        retryOfficialPluginCacheFs over a list of failures, on a clock of its own
//   write        writeTextFileAtomicallyWithRetry: the file, or the error and what is left
//   lock         withOfficialPluginSeedLock over a prepared lock directory
//   manifest     writeOfficialPluginRuntimeManifest: the file afterwards, or the error
//   server       createBundledMcpRuntimeConfig
//   features     resolvePluginRuntimeFeatures
//   queue        withPluginStorageLock: the order of what the operations did
// SCRATCH = the case's directory, EXEC = process.execPath, OWNPID / DEADPID = process ids.
// The record is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: ./x js lanes/t23/plugin_seed_leaves_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const cache = await import(`${SRC}/app/official-plugin-cache-fs.ts`);
const seedLock = await import(`${SRC}/app/official-plugin-seed-lock.ts`);
const definitions = await import(`${SRC}/app/official-plugin-definitions.ts`);
const runtime = await import(`${SRC}/app/official-plugin-runtime.ts`);
const features = await import(`${SRC}/app/plugin-runtime-features.ts`);
const { withPluginStorageLock } = await import(`${SRC}/lib/plugin-storage-lock.ts`);
const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugin-seed-leaves-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const DEAD = 2147483646;
const LOG: string[] = [];
let place = SCRATCH;
const say = (row: Json) =>
  LOG.push(JSON.stringify(row).replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const caseRoot = (name: string) => { place = join(SCRATCH, name); fs.mkdirSync(place, { recursive: true }); return place; };
const put = (path: string, text: string) => { fs.mkdirSync(dirname(path), { recursive: true }); fs.writeFileSync(path, text); };
const names = (directory: string) => fs.readdirSync(directory).sort();
const failure = (error: Json) => ({ message: String(error?.message), ...(error?.code !== undefined ? { code: error.code } : {}) });

for (const definition of definitions.OFFICIAL_PLUGIN_DEFINITIONS) {
  const copy = structuredClone(definition);
  if (copy.listing?.author) delete copy.listing.author.url;
  say({ kind: "definitions", definition: copy });
}
say({
  kind: "ids", enabled: [...definitions.DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS],
  names: [definitions.OFFICIAL_BROWSER_USE_PLUGIN_NAME, definitions.OFFICIAL_BROWSER_USE_PLUGIN_ID, definitions.OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME, definitions.OFFICIAL_NODE_REPL_HOST_PLUGIN_ID, definitions.OFFICIAL_CUA_PLUGIN_NAME, definitions.OFFICIAL_CUA_PLUGIN_ID],
  paths: [definitions.OFFICIAL_NODE_REPL_HOST_REQUIRED_SEED_PATHS, definitions.OFFICIAL_OFFICE_VIEWER_RUNTIME_PATHS, definitions.OFFICIAL_BROWSER_USE_REQUIRED_SEED_PATHS, definitions.OFFICIAL_CUA_REQUIRED_SEED_PATHS, definitions.OFFICIAL_ZCODE_GUIDE_REQUIRED_SEED_PATHS],
});
for (const id of ["browser-use@zcode-plugins-official", "computer-use@zcode-plugins-official", "pdf@zcode-plugins-official", "browser-use", "browser-use@other", ""])
  say({ kind: "hosts", id, names: definitions.resolveOfficialPluginHostMcpServerNames(id) });

const retries: Array<[string[], number | undefined]> = [
  [[], undefined], [["EBUSY"], undefined], [["EACCES", "EEXIST"], undefined], [["ENOTEMPTY", "EPERM", "EBUSY"], undefined], [["EPERM", "EPERM", "EPERM", "EPERM"], undefined], [["ENOENT"], undefined], [["EBUSY", "ENOENT"], undefined], [["plain"], undefined],
  [["EBUSY"], 24], [["EBUSY"], 25], [["EBUSY", "EBUSY"], 74], [["EBUSY", "EBUSY"], 75], [["EBUSY"], 0],
];
for (const [failures, durationMs] of retries) {
  let now = 1000;
  const slept: number[] = [];
  const budget = cache.createOfficialPluginCacheRetryBudget({ durationMs, now: () => now, sleep: (ms: number) => { slept.push(ms); now += ms; } });
  let calls = 0;
  const row: Json = { kind: "retry", failures, durationMs: durationMs ?? null, deadlineAt: budget.deadlineAt };
  try {
    row.value = cache.retryOfficialPluginCacheFs(() => {
      const code = failures[calls++];
      if (code === undefined) return "done";
      throw code === "plain" ? new Error("plain") : Object.assign(new Error(`failed ${code}`), { code });
    }, { budget });
  } catch (error) {
    row.error = failure(error);
    row.attempts = cache.getOfficialPluginCacheRetryAttempts(error);
    row.transient = cache.isTransientOfficialPluginCacheFsError(error);
  }
  say({ ...row, calls, slept });
}

const writes: Record<string, (root: string) => void> = {
  "write-new": (root) => fs.mkdirSync(join(root, "d")), "write-over": (root) => put(join(root, "d/f.json"), "old and longer"), "write-no-directory": () => {}, "write-onto-directory": (root) => put(join(root, "d/f.json/x"), "x"), "write-below-file": (root) => put(join(root, "d"), "a file"),
};
for (const [name, prepare] of Object.entries(writes)) {
  const root = caseRoot(name);
  prepare(root);
  const row: Json = { kind: "write", case: name };
  let now = 0;
  const budget = { deadlineAt: 1500, now: () => now, sleep: (ms: number) => { now += ms; } };
  try { cache.writeTextFileAtomicallyWithRetry(join(root, "d/f.json"), "new\n", budget); } catch (error) {
    row.error = { ...failure(error), message: failure(error).message.replace(/\.tmp-[0-9a-f-]+/g, ".tmp-RANDOM") };
    row.attempts = cache.getOfficialPluginCacheRetryAttempts(error);
  }
  const directory = fs.existsSync(join(root, "d")) && fs.statSync(join(root, "d")).isDirectory();
  say({ ...row, waited: now, left: directory ? names(join(root, "d")) : null, text: directory && fs.existsSync(join(root, "d/f.json")) && fs.statSync(join(root, "d/f.json")).isFile() ? fs.readFileSync(join(root, "d/f.json"), "utf8") : null });
}

// owner: the text of owner.json, null = none; age: seconds the lock directory is old.
const locks: Record<string, { lock?: boolean; file?: boolean; owner?: string | null; age?: number; timeoutMs?: number; fails?: boolean; parent?: string }> = {
  "lock-free": {}, "lock-fails": { fails: true }, "lock-no-wait": { timeoutMs: 0 }, "lock-parent-file": { parent: "file" },
  "lock-held": { lock: true, owner: '{"pid":OWNPID}' }, "lock-held-old": { lock: true, owner: '{"pid":OWNPID}', age: 3600 }, "lock-dead": { lock: true, owner: '{"pid":DEADPID}' }, "lock-dead-no-wait": { lock: true, owner: '{"pid":DEADPID}', timeoutMs: 0 },
  "lock-no-owner": { lock: true }, "lock-no-owner-old": { lock: true, age: 61 }, "lock-no-owner-young": { lock: true, age: 50 }, "lock-bad-json-old": { lock: true, owner: "{ nope", age: 61 }, "lock-bad-json": { lock: true, owner: "{ nope" },
  "lock-text-pid-old": { lock: true, owner: '{"pid":"5"}', age: 61 }, "lock-zero-pid-old": { lock: true, owner: '{"pid":0}', age: 61 }, "lock-fraction-pid-old": { lock: true, owner: '{"pid":1.5}', age: 61 }, "lock-list-owner-old": { lock: true, owner: "[]", age: 61 }, "lock-null-owner": { lock: true, owner: "null", age: 61 },
  "lock-is-file": { file: true, age: 61 }, "lock-is-young-file": { file: true },
};
for (const [name, spec] of Object.entries(locks)) {
  const root = caseRoot(name);
  const target = join(root, "cache/one/1.0.0");
  const lock = `${target}.seed-lock`;
  if (spec.parent) put(join(root, "cache"), "a file");
  const owner = spec.owner?.replace("OWNPID", String(process.pid)).replace("DEADPID", String(DEAD));
  if (spec.lock) fs.mkdirSync(lock, { recursive: true });
  if (owner !== undefined) put(join(lock, "owner.json"), owner);
  if (spec.file) put(lock, "a file");
  if (spec.age) { const at = Date.now() / 1000 - spec.age; fs.utimesSync(lock, at, at); }
  const row: Json = { kind: "lock", case: name, ...spec, timeoutMs: spec.timeoutMs ?? 60 };
  let during: Json = null;
  try {
    row.value = seedLock.withOfficialPluginSeedLock(target, () => {
      const text = fs.readFileSync(join(lock, "owner.json"), "utf8");
      const written = JSON.parse(text);
      during = { names: names(lock), keys: Object.keys(written), own: written.pid === process.pid, iso: /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(written.createdAt) };
      if (spec.fails) throw new Error("the action failed");
      return "done";
    }, { retryDelayMs: 5, timeoutMs: row.timeoutMs });
  } catch (error) {
    row.error = failure(error);
    row.timedOut = seedLock.isOfficialPluginSeedLockTimeoutError(error);
  }
  say({ ...row, during, left: fs.existsSync(join(root, "cache/one")) ? names(join(root, "cache/one")) : null });
}

const entry = process.argv[1];
const manifests: Record<string, { manifest: Json; source?: Json; entry?: string | null; text?: boolean }> = {
  "manifest-none": { manifest: { name: "x" } }, "manifest-null-servers": { manifest: { mcpServers: null } }, "manifest-list-servers": { manifest: { mcpServers: [] } }, "manifest-empty": { manifest: { mcpServers: {} } }, "manifest-list": { manifest: [1] }, "manifest-null": { manifest: null }, "manifest-bad": { manifest: "{ nope", text: true },
  "manifest-cached": { manifest: { name: "x", mcpServers: { a: { command: "node", args: ["old"], env: { A: "1", ELECTRON_RUN_AS_NODE: "0", ZCODE_PLUGIN_ID: "forged" } }, b: { type: "stdio", env: [1] }, c: { type: "http", url: "http://h.test" }, 5: {} }, version: "1" } },
  "manifest-source": { manifest: { name: "old", mcpServers: { a: {} } }, source: { name: "x", mcpServers: { a: { args: ["${ZCODE_PLUGIN_ROOT}/dist/server.mjs", "--root=${ZCODE_PLUGIN_ROOT}:${ZCODE_PLUGIN_ROOT}", "${OTHER}"] }, h: { type: "sse" }, n: { type: null } } } },
  "manifest-source-no-args": { manifest: {}, source: { mcpServers: { a: {} } } }, "manifest-source-empty-args": { manifest: {}, source: { mcpServers: { a: { args: [] } } } }, "manifest-source-bad-args": { manifest: {}, source: { mcpServers: { a: { args: ["x", 5] } } } },
  "manifest-bad-server": { manifest: { mcpServers: { a: 5 } } }, "manifest-source-none": { manifest: { mcpServers: { a: {} } }, source: {} }, "manifest-no-entry": { manifest: { mcpServers: { a: {} } }, entry: null }, "manifest-no-entry-bad": { manifest: { mcpServers: 5 }, entry: null }, "manifest-relative-entry": { manifest: { mcpServers: { a: {} } }, entry: "cli/../main.js" },
};
for (const [name, spec] of Object.entries(manifests)) {
  const root = caseRoot(name);
  const path = join(root, ".zcode-plugin/plugin.json");
  const before = spec.text ? spec.manifest : JSON.stringify(spec.manifest);
  put(path, before);
  const here = process.cwd();
  process.chdir(root);
  process.argv[1] = (spec.entry === undefined ? "/fixture/main.js" : spec.entry) as string;
  const row: Json = { kind: "manifest", case: name, before, source: spec.source === undefined ? null : JSON.stringify(spec.source), entry: spec.entry === undefined ? "/fixture/main.js" : spec.entry, execArgv: process.execArgv };
  const write = () => runtime.writeOfficialPluginRuntimeManifest({ pluginName: "demo", rootPath: root, ...(row.source === null ? {} : { sourceManifestContents: row.source }) });
  try { write(); } catch (error) { row.error = failure(error); }
  row.after = fs.readFileSync(path, "utf8");
  if (!row.error) { const inode = fs.statSync(path).ino; write(); row.secondWriteTouches = fs.statSync(path).ino !== inode; }
  row.server = [runtime.createBundledMcpRuntimeConfig({ cwd: "/work", rootPath: root }) ?? null, runtime.createBundledMcpRuntimeConfig({ cwd: "/work", rootPath: root, env: { B: "2", ELECTRON_RUN_AS_NODE: "0" }, relativeServerPath: ["a", "..", "b.js"], timeoutMs: 5 }) ?? null];
  process.chdir(here);
  say({ ...row, left: names(join(root, ".zcode-plugin")) });
}
{
  const root = caseRoot("manifest-missing");
  const row: Json = { kind: "manifest-missing" };
  try { runtime.writeOfficialPluginRuntimeManifest({ pluginName: "demo", rootPath: root }); } catch (error) { row.error = failure(error); }
  say(row);
}
process.argv[1] = entry;

const plugin = (id: string, enabled: boolean) => ({ id, enabled, rootPath: `/roots/${id}` });
const BROWSER = "browser-use@zcode-plugins-official", CUA = "computer-use@zcode-plugins-official";
for (const plugins of [[], [plugin(BROWSER, true)], [plugin(BROWSER, false)], [plugin(CUA, true)], [plugin(CUA, true), plugin(BROWSER, true)], [plugin("browser-use@inline", true)], [plugin(BROWSER, false), plugin(BROWSER, true)]])
  say({ kind: "features", plugins, value: features.resolvePluginRuntimeFeatures({ plugins } as Json) });

const events: string[] = [];
const operation = (root: string, name: string, ms: number, fails = false) =>
  withPluginStorageLock(root, async () => {
    events.push(`start ${name}`);
    await new Promise((resolve) => setTimeout(resolve, ms));
    events.push(`end ${name}`);
    if (fails) throw new Error(`${name} failed`);
    return name;
  }).then((value: string) => `value ${value}`, (error: Error) => `error ${error.message}`);
const results = await Promise.all([operation("a", "a1", 40), operation("a", "a2", 1, true), operation("a", "a3", 1), operation("b", "b1", 5)]);
say({ kind: "queue", events, results });

fs.writeFileSync(`${process.cwd()}/lanes/t23/plugin_seed_leaves_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
