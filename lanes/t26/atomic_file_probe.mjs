// Rows of the original for fs/atomicFileUtils.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/atomic_file_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/atomic_file_probe.mjs record
//
// The file functions, the lock and the timer that the original imports are recorders. Each notes its
// call and THE TREE AS IT STANDS BEFORE THE CALL, which is what a process killed there leaves behind,
// and fails where the case plans it; else the real function runs, over a small tree of the case's own.
// The timer only notes its pause. The clock stands still. The probe itself deletes nothing: a label
// that was used is refused.
// The scratch directory is written as SCRATCH, the temporary file of the write as TEMP.
//
// VOID: the rows `fault-mkdir`, `fault-writeFile` and `fault-rename` of atomic_file_probe.out. Their
// rule named its operation in a member that the original does not read, so it struck the first
// operation whose path matched. The label `more` took them again: atomic_file_more_probe.out.
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/atomic_file_probe.mjs more
import { chmodSync, existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, readlinkSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import * as real from "node:fs/promises";
import { registerHooks } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const label = process.argv[2];
if (!["small", "record", "more"].includes(label)) throw new Error("small, record or more");
const SCRATCH = `/path/to/polybius-dev/target/t26/probe-scratch/atomic-file-${label}`;
if (existsSync(SCRATCH)) throw new Error("this label was used");
mkdirSync(SCRATCH, { recursive: true });
process.umask(0o022);
const NOW = Date.now();
Date.now = () => NOW;

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const TEMP_FORM = new RegExp(`([^/' ]+)\\.${process.pid}\\.${NOW}\\.[0-9a-z]+\\.tmp`, "g");
const mask = (text) => text.replaceAll(SCRATCH, "SCRATCH").replaceAll(TEMP_FORM, "$1.TEMP");
const rows = [{ kind: "meta", node: process.version }];

let state;
const tree = (dir) => Object.fromEntries((existsSync(dir) ? readdirSync(dir) : []).sort().map((name) => {
  const path = join(dir, name);
  const info = lstatSync(path);
  if (info.isSymbolicLink()) return [mask(name), { link: mask(readlinkSync(path)) }];
  if (info.isDirectory()) return [mask(name), { dir: name.endsWith(".lock") ? "lock" : tree(path) }];
  return [mask(name), { mode: (info.mode & 0o777).toString(8), text: readFileSync(path, "utf8") }];
}));
const failure = (code, syscall) => Object.assign(new Error(`${code}: planted, ${syscall}`), { code, syscall });
const note = (call, args) => {
  state.calls.push({ call, args: args.map((it) => (typeof it === "string" ? mask(it) : it)), before: tree(state.root) });
  const plan = state.fail[call];
  return Array.isArray(plan) ? plan.shift() : plan;
};
const recorder = (name) => async (...args) => {
  const code = note(name, args);
  if (code === "HALF") {
    await real.writeFile(args[0], args[1].slice(0, 3), args[2]);
    throw failure("ENOSPC", name);
  }
  if (code) throw failure(code, name);
  return real[name](...args);
};
globalThis.filesDouble = Object.fromEntries(["mkdir", "writeFile", "rename", "rm", "readdir", "stat"].map((name) => [name, recorder(name)]));
globalThis.sleepDouble = async (ms) => { note("sleep", [ms]); };
const { acquireFileLock } = await import(`${PACKAGES}/shared/src/node/atomicFileLock.ts`);
globalThis.lockDouble = async (...args) => {
  const code = note("lock", args);
  if (code) throw failure(code, "lock");
  const release = await acquireFileLock(...args);
  return async () => {
    const refused = note("release", []);
    await release();
    if (refused) throw failure(refused, "release");
  };
};
const DOUBLES = {
  "node:fs/promises": "export const { mkdir, writeFile, rename, rm, readdir, stat } = globalThis.filesDouble;",
  "node:timers/promises": "export const setTimeout = globalThis.sleepDouble;",
  "@zcode/shared/node": "export const acquireFileLock = globalThis.lockDouble;",
};
registerHooks({
  resolve: (specifier, context, next) => DOUBLES[specifier] && context.parentURL?.endsWith("/atomicFileUtils.ts")
    ? { url: `data:text/javascript,${encodeURIComponent(DOUBLES[specifier])}`, format: "module", shortCircuit: true }
    : next(specifier, context),
});
const original = await import(`${PACKAGES}/services/src/fs/atomicFileUtils.ts`);
const faults = await import(`${PACKAGES}/services/src/fs/fsFaultInjection.ts`);

const answerOf = async (work) => {
  try {
    const value = await work();
    return { value: value ?? null };
  } catch (error) {
    return { error: { code: error.code ?? null, message: mask(error.message), injected: faults.isInjectedFsFaultError(error) } };
  }
};
// setup: a list of [kind, name, text or link target, mode, age in ms].
const begin = (name, setup, fail) => {
  const root = join(SCRATCH, name);
  mkdirSync(root);
  for (const [kind, entry, text, mode, age] of setup) {
    const path = join(root, entry);
    if (kind === "link") symlinkSync(join(root, text), path);
    else if (kind === "dir") mkdirSync(path);
    else writeFileSync(path, text);
    if (mode !== undefined && mode !== null) chmodSync(path, mode);
    if (age !== undefined) utimesSync(path, (NOW - age) / 1000, (NOW - age) / 1000);
  }
  state = { root, calls: [], fail: structuredClone(fail) };
  return root;
};
const only = {
  small: new Set(["fresh", "half-written", "lock-defaults"]),
  more: new Set(["fault-mkdir", "fault-writeFile", "fault-rename"]),
}[label] ?? null;
const OLD = [["file", "a.json", "old"]];

const write = async (name, { setup = OLD, fail = {}, options, hooks = {}, fault, target = "a.json", content = "new text", json } = {}) => {
  if (only && !only.has(name)) return;
  const root = begin(name, setup, fail);
  const before = tree(root);
  const given = options || Object.keys(hooks).length ? { ...options } : undefined;
  if (hooks.beforeRename) given.beforeRename = async () => {
    note("beforeRename", []);
    if (hooks.beforeRename === "throws") throw failure("EHOOK", "beforeRename");
    if (hooks.beforeRename === "changes") writeFileSync(join(root, "a.json"), "of another program");
  };
  if (hooks.runRename) given.runRename = async (renameFile) => {
    note("runRename", []);
    if (hooks.runRename === "throws-before") throw failure("EHOOK", "runRename");
    if (hooks.runRename !== "never") await renameFile();
    if (hooks.runRename === "twice") await renameFile();
    if (hooks.runRename === "throws-after") throw failure("EHOOK", "runRename");
  };
  if (fault) faults.setFsFaultInjectorForTests(faults.createFsFaultInjector([{ id: "planted", ...fault }]));
  const path = join(root, target);
  const answer = await answerOf(() => json ? original.atomicWriteJson(path, json, given) : original.atomicWriteText(path, content, given));
  faults.setFsFaultInjectorForTests(null);
  rows.push({ kind: "write", name, target, content, json: json ?? null, before, fail, options: options ?? null, hooks, fault: fault ?? null, calls: state.calls, answer, after: tree(root) });
};

// The order of the calls, and a failure at each step.
await write("fresh", { setup: [], target: "deep/er/a.json" });
await write("over-an-old-file");
await write("without-the-lock", { options: { useFileLock: false } });
await write("lock-numbers", { options: { lockRetryDelaysMs: [1, 2], lockOwnerlessGraceMs: 3, lockMaxWaitMs: 4000 } });
await write("mkdir-refused", { fail: { mkdir: "EACCES" } });
await write("lock-refused", { fail: { lock: "ZCODE_FILE_LOCK_TIMEOUT" } });
await write("readdir-refused", { fail: { readdir: "EACCES" } });
await write("write-refused", { fail: { writeFile: "ENOSPC" } });
await write("half-written", { fail: { writeFile: "HALF" } });
await write("half-written-and-kept", { fail: { writeFile: "HALF", rm: "EACCES" } });
await write("rename-refused", { fail: { rename: "EXDEV" } });
await write("release-refused", { fail: { release: "EACCES" } });
await write("rename-and-release-refused", { fail: { rename: "EXDEV", release: "EACCES" } });
// The pauses of the rename.
await write("rename-late-eperm", { fail: { rename: ["EPERM"] } });
await write("rename-late-ebusy", { fail: { rename: ["EBUSY", "EBUSY"] } });
await write("rename-late-eacces", { fail: { rename: ["EACCES", "EACCES", "EACCES"] } });
await write("rename-late-then-other", { fail: { rename: ["EPERM", "ENOENT"] } });
await write("rename-never", { fail: { rename: "EPERM" } });
await write("rename-no-pauses", { fail: { rename: "EPERM" }, options: { renameRetryDelaysMs: [] } });
await write("rename-own-pauses", { fail: { rename: "EBUSY" }, options: { renameRetryDelaysMs: [7, 0] } });
// The hooks.
for (const how of ["runs", "throws", "changes"]) await write(`before-rename-${how}`, { hooks: { beforeRename: how } });
for (const how of ["once", "never", "twice", "throws-before", "throws-after"]) await write(`run-rename-${how}`, { hooks: { runRename: how } });
await write("both-hooks", { hooks: { beforeRename: "runs", runRename: "once" } });
// The injected faults.
for (const operation of ["mkdir", "writeFile", "rename"]) await write(`fault-${operation}`, { fault: { operations: [operation], code: "EPERM", maxMatches: 0 } });
// Links, modes, a target that is a directory.
await write("target-is-a-link", { setup: [["file", "real.json", "old"], ["link", "a.json", "real.json"]] });
await write("target-is-a-dangling-link", { setup: [["link", "a.json", "gone.json"]] });
await write("target-is-private", { setup: [["file", "a.json", "old", 0o600]] });
await write("target-is-read-only", { setup: [["file", "a.json", "old", 0o444]] });
await write("target-is-a-directory", { setup: [["dir", "a.json"]] });
// The sweep of old temporary files.
const sweep = [
  ["file", "a.json", "old"],
  ["file", "a.json.1.2.x.tmp", "at the limit", null, 60_000],
  ["file", "a.json.12.345.0123456789ab.tmp", "of a dead writer", null, 60_000],
  ["file", "a.json.12.346.0123456789ab.tmp", "of a young writer", null, 59_000],
  ["file", "a.json.mine.tmp", "of the user", null, 90_000],
  ["file", "a.json.young.tmp", "young", null, 59_000],
  ["file", "a.json.later.tmp", "of the future", null, -90_000],
  ["file", "a.json.tmp", "short name", null, 90_000],
  ["file", "a.json.old.bak", "other end", null, 90_000],
  ["file", "b.json.1.2.x.tmp", "other target", null, 90_000],
  ["link", "a.json.dangling.tmp", "gone"],
  ["dir", "a.json.dir.tmp", null, null, 90_000],
];
await write("sweep", { setup: sweep });
await write("sweep-limit-zero", { setup: sweep, options: { tempFileStaleMs: 0 } });
await write("sweep-stat-refused", { setup: sweep, fail: { stat: "EACCES" } });
await write("sweep-rm-refused", { setup: sweep, fail: { rm: "EACCES" } });
// Texts.
await write("empty-text", { content: "" });
await write("json-nested", { json: { b: [1, { c: null }], a: "x\n\u00e9", 2: true, 1: {}, d: [], e: 1.5 } });
await write("json-empty", { json: {} });

const locked = async (name, options, how, fail = {}) => {
  if (only && !only.has(name)) return;
  const root = begin(name, OLD, fail);
  const answer = await answerOf(() => original.withAtomicFileLock(join(root, "a.json"), async () => {
    note("task", []);
    if (how === "throws") throw failure("ETASK", "task");
    return "done";
  }, options));
  rows.push({ kind: "lock", name, options: options ?? null, how, fail, calls: state.calls, answer, after: tree(root) });
};
await locked("lock-defaults", undefined, "answers");
await locked("lock-own-numbers", { lockRetryDelaysMs: [9], lockOwnerlessGraceMs: 8, lockMaxWaitMs: 700 }, "answers");
await locked("lock-task-throws", undefined, "throws");
await locked("lock-not-taken", undefined, "answers", { lock: "ZCODE_FILE_LOCK_TIMEOUT" });
await locked("lock-task-throws-release-refused", undefined, "throws", { release: "EACCES" });

const ascii = (text) => text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const names = { record: "./atomic_file_probe.out", more: "./atomic_file_more_probe.out" };
const out = names[label] ? fileURLToPath(new URL(names[label], import.meta.url)) : `${SCRATCH}.out`;
if (existsSync(out)) throw new Error("the record stands");
const text = ascii(rows.map((row) => JSON.stringify(row)).join("\n")) + "\n";
if (/home|1TB/.test(text)) throw new Error("a fact of this machine");
writeFileSync(out, text);
console.log(`${label}: ${rows.length} rows, ${rows.reduce((sum, row) => sum + (row.calls?.length ?? 0), 0)} calls`);
