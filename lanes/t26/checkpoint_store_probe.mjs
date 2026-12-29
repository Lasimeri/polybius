// Rows of the original for git/repo/gitCheckpointStore.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/checkpoint_store_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/checkpoint_store_probe.mjs record
//
// NOTHING IS WRITTEN OR REMOVED FOR A CASE: a double stands in the place of the whole of
// node:fs/promises, keeps its files in a map in memory and records every call. Every other file
// function that a file of the packages could import ends the probe. A row shows the arguments of
// `rm`, never a removal. The one file that this script writes is its own record.
// The home is written as HOME, the original's data root as @ROOT@, the end of a temporary name as
// TEMP. Every path, id and object name is invented.
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const STORE = "/git/repo/gitCheckpointStore.ts";
const small = process.argv[2] === "small";

const mask = (value) => typeof value === "string"
  ? value.replaceAll(homedir(), "HOME").replaceAll("/.zcodium/", "/@ROOT@/")
    .replace(/\.json\.\d+\.[0-9a-z]+\.[0-9a-z]*\.tmp$/, ".json.TEMP")
  : value;

let calls = [];
let files = new Map();
let script = {};
const systemError = (code, syscall) => Object.assign(new Error(`${code}: invented, ${syscall}`), { code, syscall });
// One call of the double: noted at its start, held or refused where the case says so.
const enter = async (name, args) => {
  calls.push([name, ...args.map(mask)]);
  const step = script[name]?.shift();
  if (step?.hold) await step.hold;
  if (step?.fail) throw systemError(step.fail, name);
};
const double = {
  mkdir: async (path, options) => { await enter("mkdir", [path, options]); },
  writeFile: async (path, text, encoding) => { await enter("writeFile", [path, text, encoding]); files.set(path, Buffer.from(text, encoding)); },
  rename: async (from, to) => { await enter("rename", [from, to]); files.set(to, files.get(from)); files.set(from, null); },
  readFile: async (path, encoding) => {
    await enter("readFile", [path, encoding]);
    const found = script.content ?? files.get(path);
    if (!found) throw systemError("ENOENT", "open");
    return found.toString(encoding);
  },
  rm: async (path, options) => { await enter("rm", [path, options]); files.set(path, null); },
};
const refusing = (module, real) => Object.fromEntries(Object.entries(real).map(([name, value]) => [name, typeof value !== "function" ? value : () => {
  process.stderr.write(`THE PROBE ENDS: ${module} ${name} was called by a file of the packages\n`);
  process.exit(70);
}]));
globalThis.checkpointDoubles = { store: double, promises: refusing("node:fs/promises", realPromises), fs: refusing("node:fs", realFs) };
const stand = (key) => ({
  url: `data:text/javascript,${encodeURIComponent(`const d = globalThis.checkpointDoubles.${key};\n${Object.keys(globalThis.checkpointDoubles[key]).map((name) => name === "default" ? "export default d;" : `export const ${name} = d.${name};`).join("\n")}`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    const parent = context.parentURL ?? "";
    if (!parent.includes(PACKAGES)) return next(specifier, context);
    if (specifier === "node:fs/promises" || specifier === "fs/promises") return stand(parent.endsWith(STORE) ? "store" : "promises");
    if (specifier === "node:fs" || specifier === "fs") return stand("fs");
    return next(specifier, context);
  },
});
const { GitCheckpointStore } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/git/repo/gitCheckpointStore.ts");

const reset = (next = {}) => { calls = []; files = new Map(); script = next; };
const meta = (more = {}) => ({
  checkpointId: "c-1",
  workspacePath: "/work/alpha",
  repoRoot: "/work",
  workspaceInRepoPath: "alpha",
  createdAt: 1700000000000,
  refName: "refs/invented/checkpoints/a/c-1",
  commitOid: "0123456789abcdef0123456789abcdef01234567",
  scope: "workspace",
  ...more,
});
const answer = (promise) => promise.then(
  (value) => ({ value: value === undefined ? "undefined" : value }),
  (error) => ({ error: error.code ?? error.name }),
);
const rows = [{ kind: "meta", node: process.version, note: "node:fs/promises is a double in memory: no file was written or removed for a row" }];

// THE DOUBLE IS PROVEN FIRST: one save, one load and one delete must be its five functions.
reset();
{
  const store = new GitCheckpointStore({ rootDir: "/root" });
  await store.save(meta());
  const loaded = await store.load("/work/alpha", "c-1");
  await store.delete("/work/alpha", "c-1");
  const names = calls.map(([name]) => name).join(" ");
  if (names !== "mkdir writeFile rename readFile rm" || loaded?.checkpointId !== "c-1") throw new Error(`the double does not hold: ${names}`);
  if (!calls[1][1].endsWith(".json.TEMP")) throw new Error("the temporary name has another form");
}

// Where each call goes, for ids of every form and for the store's own directory.
const ids = ["c-1", "3f2b8c1e-0000-4000-8000-0123456789ab", "with blank", "a\\b", "x.json", ".hidden", "...", "\u00e9", "", ".", "..", "../x", "../../x", "a/b", "/x", "a/", "./a"];
for (const [root, id, workspace] of [
  ...ids.map((id) => ["/root", id, "/work/alpha"]),
  ["/root", "c-1", "/work/beta"], ["/root", "c-1", ""], ["/root/", "c-1", "/work/alpha"], ["relative", "c-1", "/work/alpha"], [null, "c-1", "/work/alpha"],
]) {
  reset();
  const store = new GitCheckpointStore(root === null ? undefined : { rootDir: root });
  await store.save(meta({ checkpointId: id, workspacePath: workspace }));
  await store.load(workspace, id);
  await store.delete(workspace, id);
  rows.push({ kind: "path", root, id, workspace, calls: calls.map((call) => call[0] === "writeFile" ? [call[0], call[1], "TEXT", call[3]] : call) });
}

// The text of a saved manifest.
for (const [name, value] of [
  ["plain", meta()],
  ["signs", meta({ workspacePath: "/work/\"q\"\\b\n\t\u0001/\u00e9\ud834\udd1e", workspaceInRepoPath: "" })],
  ["zero", meta({ createdAt: 0 })],
  ["negative", meta({ createdAt: -5 })],
]) {
  reset();
  await new GitCheckpointStore({ rootDir: "/root" }).save(value);
  rows.push({ kind: "text", name, meta: value, text: calls[1][2] });
}

// What a manifest on the disk is read as.
const text = (value) => JSON.stringify(value);
const without = (name) => { const value = meta(); value[name] = undefined; return value; };
const load = async (kind, name, raw, more = {}) => {
  reset({ content: typeof raw === "string" ? Buffer.from(raw, "utf-8") : Buffer.from(raw) });
  const found = await answer(new GitCheckpointStore({ rootDir: "/root" }).load("/work/alpha", "c-1"));
  const units = more.units && found.value ? { units: [...found.value[more.units]].flatMap((sign) => sign.length === 1 ? [sign.charCodeAt(0)] : [sign.charCodeAt(0), sign.charCodeAt(1)]) } : {};
  if (more.units && found.value) found.value[more.units] = "UNITS";
  rows.push({ kind, name, ...(typeof raw === "string" ? { raw } : { bytes: raw }), member: more.units ?? null, answer: found, ...units });
};
await load("load", "plain", text(meta()));
await load("load", "saved form", `${JSON.stringify(meta(), null, 2)}\n`);
await load("load", "another order", text(Object.fromEntries(Object.entries(meta()).reverse())));
await load("load", "another id and workspace", text(meta({ checkpointId: "other", workspacePath: "/elsewhere" })));
for (const name of Object.keys(meta())) {
  await load("load", `${name} absent`, text(without(name)));
  await load("load", `${name} null`, text(meta({ [name]: null })));
  await load("load", `${name} of another type`, text(meta({ [name]: name === "createdAt" ? "1700000000000" : 7 })));
  await load("load", `${name} a list`, text(meta({ [name]: [] })));
  if (name !== "createdAt" && name !== "scope") await load("load", `${name} empty`, text(meta({ [name]: "" })));
}
await load("load", "scope repo", text(meta({ scope: "repo" })));
for (const [name, raw] of [["empty", ""], ["blank", " \n"], ["null", "null"], ["list", "[]"], ["text", "\"workspace\""], ["number", "7"], ["object", "{}"], ["cut", text(meta()).slice(0, 40)], ["comma", text(meta()).replace("}", ",}")], ["two values", `${text(meta())} {}`], ["byte order mark", `\ufeff${text(meta())}`], ["blanks around", ` \r\n\t${text(meta())} \n`]]) await load("load", name, raw);
await load("load", "a member twice", text(meta()).replace("{", "{\"checkpointId\":\"first\","));
for (const number of ["0", "-0", "-5", "1e3", "1700000000000.0", "9007199254740993", "1.7e12"]) await load("load", `createdAt ${number}`, text(meta()).replace("1700000000000", number));
await load("load", "bytes that are no text", [...Buffer.from(text(meta({ repoRoot: "/w@" })), "utf-8")].map((byte) => byte === 64 ? 255 : byte), { units: "repoRoot" });
await load("load", "half of a pair", text(meta({ repoRoot: "@" })).replace("@", "\\ud834"), { units: "repoRoot" });
await load("difference", "createdAt 1.5", text(meta({ createdAt: 1.5 })));
await load("difference", "createdAt 1e21", text(meta()).replace("1700000000000", "1e21"));
await load("difference", "an unknown member", text(meta({ note: "kept" })));

// The order of calls on one key and on two, with a write that is held or refused.
const settle = () => new Promise((resolve) => setImmediate(resolve));
const play = async (name, steps, next = {}) => {
  let release;
  const hold = new Promise((resolve) => { release = resolve; });
  reset(Object.fromEntries(Object.entries(next).map(([call, list]) => [call, list.map((step) => step === "hold" ? { hold } : step ? { fail: step } : {})])));
  const store = new GitCheckpointStore({ rootDir: "/root" });
  const answers = [];
  const ended = [];
  const started = steps.map(([method, id, createdAt], index) => {
    const work = method === "save" ? store.save(meta({ checkpointId: id, createdAt })) : store[method]("/work/alpha", id);
    return answer(work).then((found) => { answers[index] = found.value?.createdAt === undefined ? found : { createdAt: found.value.createdAt }; ended.push(index); });
  });
  await settle();
  const whileHeld = { calls: calls.map(([call]) => call), ended: [...ended] };
  release();
  await Promise.all(started);
  rows.push({ kind: "order", name, steps, script: next, whileHeld, calls: calls.map(([call]) => call), answers });
};
await play("a load waits for the saves before it", [["save", "c-1", 1], ["save", "c-1", 2], ["load", "c-1"]], { writeFile: ["hold"] });
await play("a delete waits, a load behind it does too", [["save", "c-1", 1], ["delete", "c-1"], ["load", "c-1"]], { writeFile: ["hold"] });
await play("a save behind a delete", [["save", "c-1", 1], ["delete", "c-1"], ["save", "c-1", 3], ["load", "c-1"]], { writeFile: ["hold"] });
await play("two keys do not wait for each other", [["save", "c-1", 1], ["save", "c-2", 2], ["load", "c-2"]], { writeFile: ["hold"] });
await play("a refused save does not stop the next", [["save", "c-1", 1], ["save", "c-1", 2], ["load", "c-1"]], { writeFile: ["EACCES"] });
await play("a load behind a refused save", [["save", "c-1", 1], ["load", "c-1"]], { writeFile: ["EACCES"] });
await play("a refused rename", [["save", "c-1", 1], ["load", "c-1"]], { rename: ["EPERM"] });
await play("a refused directory", [["save", "c-1", 1], ["load", "c-1"]], { mkdir: ["EACCES"] });
await play("a refused delete", [["save", "c-1", 1], ["delete", "c-1"], ["load", "c-1"]], { rm: ["EACCES"] });
await play("a refused read", [["save", "c-1", 1], ["load", "c-1"], ["load", "c-1"]], { readFile: ["EACCES"] });
await play("a delete of nothing", [["delete", "c-1"], ["load", "c-1"]]);

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
if (lines.some((line) => line.includes(homedir()) || /\/media\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  for (const kind of ["path", "text", "load", "difference", "order"]) console.log(lines[rows.findIndex((row) => row.kind === kind)].slice(0, 900));
  console.log(lines[rows.findIndex((row) => row.root === null)].slice(0, 700));
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./checkpoint_store_probe.out", import.meta.url)), `${lines.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
