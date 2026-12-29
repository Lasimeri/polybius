// Rows of the original for session/claude-native/persistImportedClaudeTask.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/persist_imported_task_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/persist_imported_task_probe.mjs record
//
// NOTHING IS WRITTEN OR RENAMED FOR A CASE: a double stands in the place of the mkdir, writeFile and
// rename of the original, keeps its files in a map in memory and records every call. Every other
// file function that a file of the packages could import ends the probe. The one file that this
// script writes is its own record.
// The home is written as HOME, the original's data root as @ROOT@, the end of a temporary name as
// TEMP. Every path, id and text is invented.
import { createHash } from "node:crypto";
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

for (const name of Object.keys(process.env)) {
  if (/^(ZCODE|ZCODIUM)_/.test(name)) delete process.env[name];
}
await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const SUBJECT = "/session/claude-native/persistImportedClaudeTask.ts";
const small = process.argv[2] === "small";

const mask = (value) => typeof value === "string"
  ? value.replaceAll(homedir(), "HOME").replaceAll("/.zcodium/", "/@ROOT@/")
    .replace(/\.json\.\d+\.[0-9a-z]+\.[0-9a-z]*\.tmp$/, ".json.TEMP")
  : value;

let calls = [];
let files = new Map();
let refused = {};
const enter = (name, args) => {
  calls.push([name, ...args.map(mask)]);
  if (refused[name]) throw Object.assign(new Error(`${refused[name]}: invented, ${name}`), { code: refused[name] });
};
const double = {
  mkdir: async (path, options) => { enter("mkdir", [path, options]); },
  writeFile: async (path, text, encoding) => { enter("writeFile", [path, text, encoding]); files.set(path, text); },
  rename: async (from, to) => { enter("rename", [from, to]); files.set(to, files.get(from)); files.delete(from); },
};
const refusing = (module, real) => Object.fromEntries(Object.entries(real).map(([name, value]) => [name, typeof value !== "function" ? value : () => {
  process.stderr.write(`THE PROBE ENDS: ${module} ${name} was called by a file of the packages\n`);
  process.exit(70);
}]));
globalThis.importedTaskDoubles = { subject: double, promises: refusing("node:fs/promises", realPromises), fs: refusing("node:fs", realFs) };
const stand = (key) => ({
  url: `data:text/javascript,${encodeURIComponent(`const d = globalThis.importedTaskDoubles.${key};\n${Object.keys(globalThis.importedTaskDoubles[key]).map((name) => name === "default" ? "export default d;" : `export const ${name} = d.${name};`).join("\n")}`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    const parent = context.parentURL ?? "";
    if (!parent.includes(PACKAGES)) return next(specifier, context);
    if (specifier === "node:fs/promises" || specifier === "fs/promises") return stand(parent.endsWith(SUBJECT) ? "subject" : "promises");
    if (specifier === "node:fs" || specifier === "fs") return stand("fs");
    return next(specifier, context);
  },
});
const { buildSearchableTextFromMessages, writeImportedClaudeTaskSnapshot } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/session/claude-native/persistImportedClaudeTask.ts");

const reset = (next = {}) => { calls = []; files = new Map(); refused = next; };
const message = (content, more = {}) => ({ role: "user", content, timestamp: 1700000000000, ...more });
const file = (meta = {}, more = {}) => ({
  meta: { taskId: "t-1", traceId: "trace-1", title: "invented title", workspacePath: "/work/alpha", createdAt: 1700000000000, updatedAt: 1700000001000, migrationSource: "claudeCode", ...meta },
  messages: [message("first words")],
  ...more,
});
const write = async (sessionFile) => {
  try {
    await writeImportedClaudeTaskSnapshot({ sessionFile });
    return "written";
  } catch (error) {
    return error.code ?? error.name;
  }
};
const rows = [{ kind: "meta", node: process.version, note: "mkdir, writeFile and rename are doubles in memory: no file was written or renamed for a row" }];

// THE DOUBLE IS PROVEN FIRST: one write must be its three functions and leave one file.
reset();
{
  const answer = await write(file());
  const names = calls.map(([name]) => name).join(" ");
  if (answer !== "written" || names !== "mkdir writeFile rename" || files.size !== 1) throw new Error(`the double does not hold: ${answer}, ${names}`);
  if (!calls[1][1].endsWith(".json.TEMP") || !calls[2][2].startsWith("HOME/@ROOT@/")) throw new Error("a path has another form");
}

// The search text. A message is a list of [piece, times]; an answer is its length, the digest of its
// UTF-16LE bytes without the last unit, and the last unit.
const sizes = [199998, 199999, 200000, 200001];
const search = [
  [], [[]], [[["one", 1]]], [[["one", 1]], [["two", 1]]],
  [[["  one\t\n", 1]], [["\r\n two ", 1]]],
  [[["\ufeffone\u00a0", 1]], [["\u2028two\u3000", 1]]],
  [[["\u0085one\u0085", 1]], [["\u200btwo\u200b", 1]], [["\u180ethree\u180e", 1]]],
  [[[" \t\n", 1]], [["one", 1]], [["\ufeff", 1]], [["two", 1]]],
  [[["one\n\ntwo", 1]], [["three", 1]]],
  ...sizes.map((size) => [[["a", size]]]),
  ...sizes.map((size) => [[["a", size]], [["bc", 1]], [["d", 1]]]),
  [[["a", 100000]], [["b", 99999]], [["c", 1]]],
  [[["a", 100000]], [["b", 99998]], [["c", 1]]],
  [[["\u00e9", 200001]]],
  [[["\ud834\udd1e", 100000]], [["c", 1]]],
  [[["\ud834\udd1e", 100001]]],
  [[["a", 1], ["\ud834\udd1e", 100000]]],
  [[["a", 199997]], [["\ud834\udd1e", 2]]],
  [[["a", 199998]], [["\ud834\udd1e", 1]]],
  [[[" ", 5], ["a", 200000], [" ", 5]], [["b", 1]]],
];
for (const messages of search) {
  const text = buildSearchableTextFromMessages(messages.map((pieces) => message(pieces.map(([piece, times]) => piece.repeat(times)).join(""))));
  const last = text.length ? text.charCodeAt(text.length - 1) : null;
  rows.push({
    kind: last >= 0xd800 && last <= 0xdbff ? "search-difference" : "search",
    messages,
    length: text.length,
    head: createHash("sha256").update(Buffer.from(text.slice(0, -1), "utf16le")).digest("hex"),
    last,
  });
}

// What is written, and where.
const texts = "\u00e9 \u2028 \u0001 \" \\ / \ud834\udd1e\ttab\nline";
for (const [name, input] of [
  ["plain", file()],
  ["an identity", file({ workspaceIdentity: "remote:invented" })],
  ["an identity with blanks", file({ workspaceIdentity: " remote:invented " })],
  ["a blank identity", file({ workspaceIdentity: "  " })],
  ["a path with blanks", file({ workspacePath: " /work/alpha " })],
  ["a mode", file({ mode: "plan" })],
  ["an unknown mode", file({ mode: "no-such-mode" })],
  ["unknown members", file({ unknown: 1 }, { unknown: { a: 1 }, messages: [message("words", { unknown: true })] })],
  ["another order of members", { messages: [{ timestamp: 1, content: "words", role: "assistant" }], meta: Object.fromEntries(Object.entries(file().meta).reverse()) }],
  ["no message", file({}, { messages: [] })],
  ["texts of every kind", file({ title: texts }, { messages: [message(texts), message("", { role: "assistant" })] })],
  ["an older provider name", file({ provider: "claude" })],
  ["empty lists", file({}, { fileChanges: [], turnCheckpoints: [] })],
  ["a time that is not whole", file({ createdAt: 1.5 })],
  ["no messages member", { meta: file().meta }],
  ["no id", file({ taskId: undefined })],
  ["a content that is no text", file({}, { messages: [message(7)] })],
]) {
  reset();
  const answer = await write(input);
  rows.push({ kind: "write", name, input, answer, calls });
}

// Two writes to one place: what stood is overwritten without a look.
reset();
{
  const first = file();
  const second = file({ title: "second title" });
  const answers = [await write(first), await write(second)];
  rows.push({ kind: "overwrite", first, second, answers, calls: calls.map(([call]) => call), files: [...files].map(([path, text]) => [mask(path), text]) });
}

// Where an id leads.
for (const id of ["t-1", "3f2b8c1e-0000-4000-8000-0123456789ab", "with blank", " t-1 ", "a\\b", "x.json", ".hidden", "...", "\u00e9", "", " ", ".", "..", " .. ", "../x", "../../x", "a/b", "/x", "a/", "./a", "a\u0000b"]) {
  reset();
  const answer = await write(file({ taskId: id }));
  rows.push({ kind: "id", id, answer, calls: calls.map((call) => call[0] === "writeFile" ? call.slice(0, 2) : call) });
}

// Each call refused.
for (const [call, code] of [["mkdir", "EACCES"], ["writeFile", "ENOSPC"], ["rename", "EPERM"]]) {
  reset({ [call]: code });
  const answer = await write(file());
  rows.push({ kind: "fail", call, code, answer, calls: calls.map(([name]) => name), files: [...files.keys()].map(mask) });
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
if (lines.some((line) => line.includes(homedir()) || /\/media\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  for (const kind of ["search", "search-difference", "write", "overwrite", "id", "fail"]) console.log(lines[rows.findIndex((row) => row.kind === kind)]?.slice(0, 1100));
  for (const row of rows) if (row.kind === "id" || row.kind === "write") console.log(row.kind, JSON.stringify(row.id ?? row.name), row.answer, row.calls.length);
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./persist_imported_task_probe.out", import.meta.url)), `${lines.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
