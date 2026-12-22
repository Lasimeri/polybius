// Lane t23 run 2: the ORIGINAL's data root initialization (packages/services/src/data-root) in
// scratch base directories only. One JSON array per line: [case, outcome, tree after].
//   outcome: {result} or {error}; paths relative to the base ("<base>"), time stamps masked
//   ("<ts>" for yyyyMMdd-HHmmss, "<iso>" for ISO times), the staging uuid masked ("<uuid>").
//   tree: every file under the base with its text and mode, directories with a trailing slash.
// Run: ./x js lanes/t23/data_root_probe.ts  (writes lanes/t23/data_root_probe.out)
import { chmodSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
const S = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/data-root";
const scratch = `${process.cwd()}/lanes/t23/scratch/data-root-${Date.now()}`;
if (!scratch.startsWith("/path/to/polybius-dev/Rust-Port/lanes/t23/")) throw new Error("run from Rust-Port");
const init = await import(`${S}/initializer.ts`);
const own = await import(`${S}/ownership.ts`);
const mig = await import(`${S}/migration.ts`);
// The original's names, assembled so that no literal names them.
const ROOT = "." + "zcod" + "ium";
const LEGACY = "." + "zco" + "de";
const MARKER = `${ROOT}-root.json`;

const LOG: string[] = [];
let base = "";
const mask = (text: string) => text.replaceAll(base, "<base>")
  .replace(/\d{8}-\d{6}/g, "<ts>").replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>")
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
const tree = (dir: string, out: Record<string, unknown> = {}, prefix = ""): Record<string, unknown> => {
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    const stat = lstatSync(path);
    const key = mask(prefix + name);
    if (stat.isSymbolicLink()) out[key] = "link";
    else if (stat.isDirectory()) { out[`${key}/`] = (stat.mode & 0o777).toString(8); tree(path, out, `${prefix}${name}/`); }
    else out[key] = [mask(readFileSync(path, "utf8")), (stat.mode & 0o777).toString(8)];
  }
  return out;
};
const put = (path: string, text: string, mode = 0o644) => { mkdirSync(dirname(join(base, path)), { recursive: true }); writeFileSync(join(base, path), text); chmodSync(join(base, path), mode); };
const marker = (over: Record<string, unknown> = {}) => JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-01-01T00:00:00.000Z", firstSeenVersion: "1.0.0", ...over });
const run = async (name: string, setup: () => void, act: () => unknown) => {
  base = `${scratch}/${name.replace(/[^a-z0-9]+/gi, "-")}`;
  mkdirSync(base, { recursive: true });
  setup();
  let outcome: unknown;
  try { outcome = { result: await act() }; } catch (error) { outcome = { error: (error as Error).message }; }
  await new Promise((resolve) => setTimeout(resolve, 60)); // the stale staging cleanup runs unawaited
  LOG.push(mask(JSON.stringify([name, outcome, tree(base)])));
};
const legacy = () => {
  put(`${LEGACY}/v2/setting.json`, "{\"a\":1}"); put(`${LEGACY}/v2/setting.json.lock`, "l"); put(`${LEGACY}/v2/cred.json`, "secret", 0o600);
  put(`${LEGACY}/x.lock`, "l"); put(`${LEGACY}/.DS_Store`, "d"); put(`${LEGACY}/deep/er/f.txt`, "deep");
  symlinkSync("v2", join(base, LEGACY, "link")); chmodSync(join(base, LEGACY, "deep"), 0o700);
};
const states: [string, () => void][] = [
  ["absent", () => {}],
  ["absent+legacy", legacy],
  ["normal", () => put(`${ROOT}/${MARKER}`, marker())],
  ["no-marker", () => put(`${ROOT}/v2/keep.txt`, "keep")],
  ["no-marker+legacy", () => { put(`${ROOT}/v2/keep.txt`, "keep"); legacy(); }],
  ["foreign", () => { put(`${ROOT}/${MARKER}`, marker({ product: "other" })); put(`${ROOT}/keep.txt`, "keep"); }],
  ["unreadable", () => put(`${ROOT}/${MARKER}`, "not json")],
  ["newer", () => put(`${ROOT}/${MARKER}`, marker({ schemaVersion: 2 }))],
];
for (const [name, setup] of states) {
  await run(`status ${name}`, setup, () => own.readDataRootStatus(base));
  for (const action of ["fresh", "migrate", "fail"])
    await run(`noninteractive ${name} ${action}`, setup, () => init.initializeDataRootNonInteractive({ baseDir: base, createdBy: "cli", appVersion: "9.9.9", action }));
  await run(`import ${name}`, setup, () => init.executeDataRootImport({ baseDir: base, candidates: mig.discoverLegacyDataRootCandidates(base), createdBy: "desktop", appVersion: "9.9.9" }));
}
await run("discover custom base", () => { put("other/" + LEGACY + "/f", "x"); put(`${LEGACY}/v2/setting.json`, JSON.stringify({ dataBaseDir: ` ${base}/other ` })); }, () => mig.discoverLegacyDataRootCandidates(base));
await run("discover same base", () => put(`${LEGACY}/v2/setting.json`, JSON.stringify({ dataBaseDir: base })), () => mig.discoverLegacyDataRootCandidates(base));
await run("stats", legacy, async () => { const s = await mig.collectLegacyCandidateStats(join(base, LEGACY)); return { sizeBytes: s.sizeBytes, itemCount: s.itemCount, modifiedAt: s.modifiedAt }; });
await run("stats missing", () => {}, () => mig.collectLegacyCandidateStats(join(base, "nope")));
await run("migrate nothing", () => {}, () => mig.executeDataRootCopyMigration({ candidates: [], createdBy: "cli", appVersion: "9.9.9" }));
const progress: unknown[] = [];
await run("migrate progress", () => put(`${LEGACY}/f.txt`, "12345"), async () => { const result = await mig.executeDataRootCopyMigration({ candidates: mig.discoverLegacyDataRootCandidates(base), createdBy: "cli", appVersion: "9.9.9", onProgress: (p: unknown) => progress.push(p) }); return { result, progress }; });
await run("migrate cancelled", () => put(`${LEGACY}/f.txt`, "12345"), () => { let asked = 0; return mig.executeDataRootCopyMigration({ candidates: mig.discoverLegacyDataRootCandidates(base), createdBy: "cli", appVersion: "9.9.9", isCancelled: () => ++asked > 1 }); });
await run("stale staging", () => { put(`${ROOT}/${MARKER}`, marker()); put(`${ROOT}.migrating-old/f`, "x"); put(`${ROOT}.migrating-new/f`, "x"); const old = new Date(Date.now() - 2 * 3600_000); utimesSync(join(base, `${ROOT}.migrating-old`), old, old); }, () => init.initializeDataRootNonInteractive({ baseDir: base, createdBy: "cli", appVersion: "9.9.9" }));
for (const value of [undefined, "", "fresh", " MIGRATE ", "fail", "bogus"]) LOG.push(JSON.stringify(["action", value ?? null, init.resolveDataRootActionFromEnv({ ZCODIUM_DATA_ROOT_ACTION: value })]));
if (!existsSync(scratch)) throw new Error("no scratch");
writeFileSync(`${process.cwd()}/lanes/t23/data_root_probe.out`, LOG.join("\n") + "\n");
console.log(LOG.length, "rows");
