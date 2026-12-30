// Rows of the original for session/claude-native/claudeNativeSessionImportRepo.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/session_import_repo_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/session_import_repo_probe.mjs record
//
// NO SESSION, HOME OR DATA ROOT IS READ AND NOTHING IS WRITTEN FOR A CASE: doubles stand in the place
// of node:fs, node:fs/promises and node:os, over a tree in memory below /invented. Every call is
// recorded, and a file function that has no double ends the probe. The one file that this script
// writes is its own record. The original's config directory is written as @CONFIG@, the end of a
// temporary name as TEMP. Every path, id and conversation is invented.
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import * as realOs from "node:os";
import { posix } from "node:path";
import { Readable } from "node:stream";
import { fileURLToPath } from "node:url";

for (const name of Object.keys(process.env)) {
  if (/^(ZCODE|ZCODIUM)_/.test(name)) delete process.env[name];
}
await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const small = process.argv[2] === "small";

let calls = [];
let tree = new Map();
let refused = {};
let home = "/invented/a";
const failure = (code, name) => Object.assign(new Error(`${code}: invented, ${name}`), { code });
const enter = (name, ...args) => {
  calls.push([name, ...args]);
  if (refused[name]) throw failure(refused[name], name);
};
const at = (path) => tree.get(posix.normalize(path));
const need = (path, name) => at(path) ?? (() => { throw failure("ENOENT", name); })();
const promises = {
  readdir: async (path, options) => {
    enter("readdir", path);
    if (options?.withFileTypes !== true) throw new Error("readdir has other options");
    const entry = need(path, "readdir");
    if (entry.type !== "dir") throw failure("ENOTDIR", "readdir");
    return [...tree].filter(([name]) => posix.dirname(name) === posix.normalize(path)).map(([name, { type }]) => ({
      name: posix.basename(name),
      isDirectory: () => type === "dir",
      isFile: () => type === "file",
    }));
  },
  stat: async (path) => { enter("stat", path); return { mtimeMs: need(path, "stat").mtimeMs ?? 0 }; },
  mkdir: async (path, options) => { enter("mkdir", path, options); },
  copyFile: async (from, to) => { enter("copyFile", from, to); tree.set(posix.normalize(to), { ...need(from, "copyFile") }); },
  rename: async (from, to) => { enter("rename", from, to); tree.set(posix.normalize(to), need(from, "rename")); tree.delete(posix.normalize(from)); },
};
const fs = {
  createReadStream: (path, options) => {
    calls.push(["createReadStream", path]);
    const entry = at(path);
    const stream = new Readable({
      construct(done) { setImmediate(done, !entry ? failure("ENOENT", "open") : entry.closed ? failure("EACCES", "open") : null); },
      read() { this.push(Buffer.from(entry.text, "utf8")); this.push(null); },
    });
    if (options?.encoding) stream.setEncoding(options.encoding);
    return stream;
  },
};
const os = { homedir: () => home };
const refusing = (module, real, own) => Object.fromEntries(Object.entries(real).filter(([name]) => name !== "default").map(([name, value]) => [name, own[name] ?? (typeof value !== "function" ? value : () => {
  process.stderr.write(`THE PROBE ENDS: ${module} ${name} was called by a file of the packages\n`);
  process.exit(70);
})]));
globalThis.importRepoDoubles = { promises: refusing("node:fs/promises", realPromises, promises), fs: refusing("node:fs", realFs, fs), os: refusing("node:os", realOs, os) };
const stand = (key) => ({
  url: `data:text/javascript,${encodeURIComponent(`const d = globalThis.importRepoDoubles.${key};\nexport default d;\n${Object.keys(globalThis.importRepoDoubles[key]).map((name) => `export const ${name} = d.${name};`).join("\n")}`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    if (!(context.parentURL ?? "").includes(PACKAGES)) return next(specifier, context);
    const key = { "fs/promises": "promises", fs: "fs", os: "os" }[specifier.replace(/^node:/, "")];
    return key ? stand(key) : next(specifier, context);
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/";
const { claudeNativeSessionImportRepo: repo } = await import(`${SRC}session/claude-native/claudeNativeSessionImportRepo.ts`);
const { getAppConfigDir, setDataBaseDir } = await import(`${SRC}paths.ts`);
process.cwd = () => "/invented/cwd";

let config = "";
const mask = (value) => typeof value === "string"
  ? value.replaceAll(config, "@CONFIG@").replace(/\.\d+\.[0-9a-z]+\.[0-9a-z]*\.tmp$/, ".TEMP")
  : value;
const LOG = /(?:\u626b\u63cf|\u67e5\u627e|Claude \u539f\u751f)[^]*$/;
let logs = [];
const listen = (level) => (...args) => {
  const text = args.map(String).join(" ");
  logs.push([level, LOG.exec(text)?.[0] ?? "NO TEXT OF THE FILE"]);
};

const T = 1700000000000;
const user = (text = "first words", cwd = "/work/alpha", more = {}) => ({ type: "user", cwd, timestamp: "2023-11-14T22:13:20.000Z", message: { role: "user", content: text }, ...more });
const quiet = { type: "summary", summary: "no path here" };
const lines = (...records) => `${records.map((record) => typeof record === "string" ? record : JSON.stringify(record)).join("\n")}\n`;
const F = (path, text = lines(user()), mtimeMs = T, more = {}) => ({ path: path.startsWith("/") || path.startsWith("@") ? path : `/invented/a/.claude/projects/${path}`, type: "file", text, mtimeMs, ...more });
const link = (path, target) => ({ path: `/invented/a/.claude/projects/${path}`, type: "link", target: `/invented/a/.claude/projects/${target}`, mtimeMs: T });
const HOMES = { home: "/invented/a", env: "/invented/b", base: "/invented/base" };
const B = "/invented/b/.claude/projects/";
const BASE = "/invented/base/.claude/projects/";

const rows = [{ kind: "meta", node: process.version, note: "node:fs, node:fs/promises and node:os are doubles in memory: no session, home or data root was read and nothing was written for a row" }];
const run = async (kind, name, entries, params, more = {}) => {
  const homes = { ...HOMES, ...more.homes };
  home = homes.home;
  if (homes.env === null) delete process.env.HOME; else process.env.HOME = homes.env;
  setDataBaseDir(homes.base);
  config = getAppConfigDir();
  tree = new Map();
  for (const { path, ...entry } of entries) {
    const real = posix.normalize(path.replace("@CONFIG@", config));
    for (let up = posix.dirname(real), above = []; ; up = posix.dirname(up)) {
      if (!tree.has(up)) above.unshift(up);
      if (up === "/") { for (const dir of above) tree.set(dir, { type: "dir" }); break; }
    }
    tree.set(real, entry);
  }
  refused = more.refused ?? {};
  calls = [];
  logs = [];
  const kept = { log: console.log, info: console.info, warn: console.warn, error: console.error, debug: console.debug };
  for (const level of Object.keys(kept)) console[level] = listen(level);
  let answer;
  try {
    const method = kind === "scan" ? "scanImportableSessions" : kind === "find" ? "findImportableSession" : "copySessionFileToWorkspace";
    answer = { value: await repo[method](params) };
  } catch (error) {
    answer = { error: error.code ?? mask(error.message) };
  } finally {
    Object.assign(console, kept);
  }
  const row = { kind, name, homes, entries, params, answer, logs: logs.map(([level, text]) => [level, mask(text)]) };
  if (kind.startsWith("copy")) {
    row.answer = JSON.parse(JSON.stringify(answer), (_, value) => mask(value));
    row.calls = calls.map((call) => call.map(mask));
    row.files = [...tree].filter(([, { type }]) => type === "file").map(([path]) => mask(path));
  } else {
    row.opened = calls.filter(([call]) => call === "createReadStream").length;
  }
  rows.push(row);
  return row;
};

// THE DOUBLE IS PROVEN FIRST: one scan must list, ask and open its one file, and find it.
{
  const row = await run("scan", "one session", [F("-work-alpha/s-1.jsonl")], {});
  const names = new Set(calls.map(([name]) => name));
  if (row.answer.value?.length !== 1 || row.opened !== 1 || !names.has("readdir") || !names.has("stat")) throw new Error(`the double does not hold: ${JSON.stringify(row)}`);
}

const scan = (name, entries, params = {}, more = {}) => run("scan", name, entries, params, more);
await scan("no home has the directory", []);
await scan("projects is a file", [F("/invented/a/.claude/projects", "words\n"), F(`${B}w/s-1.jsonl`)]);
await scan("three homes, the newest first", [F("w/s-1.jsonl", undefined, T + 1), F(`${B}w/s-2.jsonl`, undefined, T + 3), F(`${BASE}w/s-3.jsonl`, undefined, T + 2)]);
await scan("one home three times", [F("w/s-1.jsonl")], {}, { homes: { env: "/invented/a", base: "/invented/a" } });
await scan("the home of the environment has blanks", [F(`${B}w/s-1.jsonl`)], {}, { homes: { env: "  /invented/b\t" } });
await scan("the home of the environment is blank", [F("w/s-1.jsonl")], {}, { homes: { env: "  " } });
await scan("the environment has no home", [F("w/s-1.jsonl"), F(`${B}w/s-2.jsonl`)], {}, { homes: { env: null } });
await scan("one home in two spellings", [F("w/s-1.jsonl")], {}, { homes: { env: "/invented/a/", base: "/invented/x/../a" } });
await scan("directories that are skipped", ["subagents", "worktree", "worktrees", "SubAgents", "WORKTREES", "w/subagents"].map((name, index) => F(`${name}/s-${index}.jsonl`)));
await scan("directories that are not skipped", ["subagent", "worktree-x", "w/deep/er", "dir.jsonl"].map((name, index) => F(`${name}/s-${index}.jsonl`, undefined, T + index)));
await scan("names that are no session", [F("w/s-1.JSONL"), F("w/s-2.json"), F("w/s-3.jsonl.bak"), F("w/s-4jsonl")]);
await scan("a name that is the ending alone", [F("w/.jsonl")]);
await scan("a file at the top", [F("s-1.jsonl")]);
await scan("links are not followed", [F("w/s-1.jsonl"), link("w/s-2.jsonl", "w/s-1.jsonl"), link("v", "w")]);
await scan("a time with a fraction", [F("w/s-1.jsonl", undefined, T + 123.75)]);
await scan("a time before 1970", [F("w/s-1.jsonl", undefined, -1500.5)]);
await scan("modified since, the edge", [F("w/s-1.jsonl", undefined, T - 1), F("w/s-2.jsonl", undefined, T), F("w/s-3.jsonl", undefined, T + 1)], { modifiedSince: T });
await scan("modified since 0", [F("w/s-1.jsonl", undefined, -5000)], { modifiedSince: 0 });
await scan("modified since a time before 1970", [F("w/s-1.jsonl", undefined, -5000), F("w/s-2.jsonl", undefined, -3000)], { modifiedSince: -4000 });
const three = [F("w/s-1.jsonl", undefined, T + 1), F("w/s-2.jsonl", undefined, T + 2), F("w/s-3.jsonl", undefined, T + 3)];
for (const limit of [0, -1, 2, 3, 9]) await scan(`limit ${limit}`, three, { limit });
await scan("a side chain", [F("w/s-1.jsonl", lines(user("words", "/work/alpha", { isSidechain: true })))]);
await scan("no path in the head", [F("w/s-1.jsonl", lines(quiet))]);
await scan("an empty file", [F("w/s-1.jsonl", "")]);
await scan("the sixteenth record", [F("w/s-1.jsonl", lines(...Array(15).fill(quiet), user()))]);
await scan("the seventeenth record", [F("w/s-1.jsonl", lines(...Array(16).fill(quiet), user()))]);
await scan("a broken line behind the sixteenth", [F("w/s-1.jsonl", lines(user(), ...Array(15).fill(quiet), "{broken"))]);
await scan("a broken line in the head", [F("w/s-1.jsonl", lines(user(), "{broken words")), F("w/s-2.jsonl")]);
await scan("a file that cannot be opened", [F("w/s-1.jsonl", undefined, T, { closed: true }), F("w/s-2.jsonl")]);
await scan("no time in the record", [F("w/s-1.jsonl", lines({ ...user(), timestamp: undefined }))]);
await scan("the time 0", [F("w/s-1.jsonl", lines({ ...user(), timestamp: "1970-01-01T00:00:00.000Z" }))]);
await scan("no visible text, a path", [F("w/s-1.jsonl", lines(user("")))]);
for (const [name, cwd] of [["worktrees", "/work/.claude/worktrees/x"], ["worktree", "/work/.claude/worktree"], ["any case", "/work/.CLAUDE/WorkTrees/x"], ["backslashes", "/work\\.claude\\worktrees\\x"], ["behind dots", "/work/.claude/y/../worktrees/x"]]) await scan(`a workspace in a worktree, ${name}`, [F("w/s-1.jsonl", lines(user("words", cwd)))]);
for (const [name, cwd] of [["not directly below", "/work/.claude/y/worktrees"], ["another name", "/work/.claude/worktrees-x"], ["no dot", "/work/claude/worktrees"]]) await scan(`a workspace that is no worktree, ${name}`, [F("w/s-1.jsonl", lines(user("words", cwd)))]);
const two = [F("w/s-1.jsonl"), F("w/s-2.jsonl", lines(user("words", "/work/beta")), T + 1), F("w/s-3.jsonl", lines(user("words", "/work/alpha/")), T + 2), F("w/s-4.jsonl", lines(user("words", "/invented/cwd/alpha")), T + 3)];
for (const workspacePath of ["/work/alpha", "/work/alpha/", "/work/x/../alpha", "/WORK/alpha", "alpha", "", "/work"]) await scan(`workspace ${JSON.stringify(workspacePath)}`, two, { workspacePath });

const find = (name, entries, params = {}, more = {}) => run("find", name, entries, { sessionId: "s-1", ...params }, more);
const good = F(`${B}w/s-1.jsonl`, lines(user("words of the second home")), T + 5);
await find("in the first home", [F("w/s-1.jsonl"), good]);
await find("in the second home", [F("w/s-2.jsonl"), good]);
await find("nowhere", [F("w/s-2.jsonl")]);
await find("deep", [F("w/v/u/s-1.jsonl")]);
await find("in a skipped directory alone", [F("w/subagents/s-1.jsonl"), F("Worktrees/s-1.jsonl")]);
await find("a side chain ends the search", [F("w/s-1.jsonl", lines(user("words", "/work/alpha", { isSidechain: true }))), good]);
await find("a worktree ends the search", [F("w/s-1.jsonl", lines(user("words", "/work/.claude/worktrees/x"))), good]);
await find("no path, the next home", [F("w/s-1.jsonl", lines(quiet)), good]);
await find("another workspace, the next home", [F("w/s-1.jsonl", lines(user("words", "/work/beta"))), good], { workspacePath: "/work/alpha" });
await find("a broken line, the next home", [F("w/s-1.jsonl", lines("{broken words")), good]);
await find("an id that is a path", [F("w/s-1.jsonl")], { sessionId: "w/s-1" });
await find("an empty id", [F("w/.jsonl")], { sessionId: "" });
await find("a link by that name", [F("w/s-2.jsonl"), link("w/s-1.jsonl", "w/s-2.jsonl")]);

const copy = (kind, name, sourcePath, more = {}) => run(kind, name, [...(more.bare ? [] : [F(sourcePath)]), ...(more.entries ?? [])], { workspacePath: "/work/alpha", sourcePath, ...more.params }, more);
const A = "/invented/a/.claude/projects/";
const first = await copy("copy", "one session", `${A}-work-alpha/s-1.jsonl`);
await copy("copy", "deep", `${A}w/v/s-1.jsonl`);
await copy("copy", "the second home", `${B}w/s-1.jsonl`);
await copy("copy", "an identity", `${A}w/s-1.jsonl`, { params: { workspaceIdentity: "remote:invented" } });
await copy("copy", "a directory named projects", `${A}w/projects/s-1.jsonl`);
await copy("copy", "a copy that stands", `${A}-work-alpha/s-1.jsonl`, { entries: [F(first.answer.value.outputPath, "older words\n")] });
await copy("copy-fails", "no source", `${A}w/s-1.jsonl`, { bare: true });
await copy("copy-fails", "the rename is refused", `${A}w/s-1.jsonl`, { refused: { rename: "EPERM" } });
await copy("copy-refused", "no projects in the path", "/invented/a/s-1.jsonl");
await copy("copy-refused", "outside every home", "/invented/other/projects/s-1.jsonl");
await copy("copy-refused", "the directory of a home that was not handed in", "/invented/other/.claude/projects/w/s-1.jsonl");
await copy("copy-refused", "a home whose name goes on", "/invented/ab/.claude/projects/w/s-1.jsonl");
for (const tail of ["../../s-1.jsonl", "w/../s-1.jsonl", "./s-1.jsonl", "w//s-1.jsonl", "..", "../../../../../../../../s-1.jsonl"]) await copy("copy-refused", `not plain: ${tail}`, `${A}${tail}`);
await copy("copy-refused", "dots in front of the last projects", `${A}../../../a/.claude/projects/../projects/s-1.jsonl`);
await copy("copy-refused", "nothing behind projects", A, { bare: true });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
// The mode `more` takes a second record, session_import_repo_more_probe.out: a head line that is JSON
// and no object, in front of a good record and behind it.
if (process.argv[2] === "more") {
  rows.length = 1;
  for (const odd of ["null", "7", "true", "\"words\"", "[]", "[{\"isSidechain\":true,\"cwd\":\"/work/beta\"}]"]) {
    await scan(`in front: ${odd}`, [F("w/s-1.jsonl", lines(odd, user()))]);
    await scan(`behind: ${odd}`, [F("w/s-1.jsonl", lines(user(), odd))]);
    await find(`in front: ${odd}`, [F("w/s-1.jsonl", lines(odd, user()))]);
  }
  realFs.writeFileSync(fileURLToPath(new URL("./session_import_repo_more_probe.out", import.meta.url)), `${rows.map(ascii).join("\n")}\n`, { flag: "wx" });
  for (const { kind, name, answer, logs: said } of rows.slice(1)) console.log(kind, "|", name, "|", Array.isArray(answer.value) ? answer.value.length : answer.value === null ? "null" : "found", "|", said.map(([level]) => level).join(" "));
  process.exit(0);
}
const out = rows.map(ascii);
if (out.some((line) => /\/(media|home)\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  for (const name of ["one session", "a broken line in the head", "a broken line, the next home"]) console.log(ascii({ name, answer: rows.find((row) => row.name === name).answer, logs: rows.find((row) => row.name === name).logs }).slice(0, 700));
  for (const { kind, name, answer, logs: said = [], opened, files } of rows.slice(1)) {
    const value = answer.value;
    console.log(kind, "|", name, "|", answer.error ?? (Array.isArray(value) ? value.map((one) => one.sessionId).join(" ") || "none" : value === null ? "null" : "sessionId" in value ? `${value.sessionId}${value.updatedAt}` : `${value.outputPath} ${value.createdOutputPaths.length}`).replace(LOG, "TEXT"), "|", said.map(([level]) => level).join(" "), opened ?? files.length);
  }
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./session_import_repo_probe.out", import.meta.url)), `${out.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
