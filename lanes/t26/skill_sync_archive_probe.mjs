// Rows of the original for skill-sync/skillSyncArchive.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/skill_sync_archive_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/skill_sync_archive_probe.mjs record
//
// NOTHING IS WRITTEN FOR A CASE: a double stands in the place of the whole of node:fs/promises and
// keeps its tree in a map in memory. Every other file function that a file of the packages could
// import ends the probe. node:zlib is real, it is a computation. The one file that this script
// writes is its own record. Every path, name and content is invented.
//
// A tar is written as { length, blocks }: its blocks of 512 bytes in hex without the zeros at the
// end of each, and without the empty blocks at the end of the list. A file of a tree whose mode is
// null was made with node's default: the original handed no mode over.
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import { homedir } from "node:os";
import { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";

await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const ARCHIVE = "/skill-sync/skillSyncArchive.ts";
const small = process.argv[2] === "small";

const S_IFDIR = 0o040000;
const S_IFREG = 0o100000;
const S_IFLNK = 0o120000;
const S_IFSOCK = 0o140000;
const TYPE_BITS = { directory: S_IFDIR, file: S_IFREG, link: S_IFLNK, socket: S_IFSOCK };

let calls = [];
let tree = new Map();
const systemError = (code, syscall) => Object.assign(new Error(`${code}: invented, ${syscall}`), { code, syscall });
const makeDirectories = (path) => {
  const found = tree.get(path);
  if (found) {
    if (found.type !== "directory") throw systemError("EEXIST", "mkdir");
    return;
  }
  const parent = tree.get(posix.dirname(path));
  if (parent && parent.type !== "directory") throw systemError("ENOTDIR", "mkdir");
  makeDirectories(posix.dirname(path));
  tree.set(path, { type: "directory", mode: 0o755 });
};
const need = (path, syscall) => {
  const found = tree.get(path);
  if (!found) throw systemError("ENOENT", syscall);
  return found;
};
const double = {
  lstat: async (path) => {
    calls.push(["lstat", path]);
    const found = need(path, "lstat");
    return { mode: TYPE_BITS[found.type] | found.mode, mtimeMs: found.mtimeMs, isDirectory: () => found.type === "directory", isFile: () => found.type === "file" };
  },
  mkdir: async (path, options) => { calls.push(["mkdir", path, options]); makeDirectories(path); },
  readFile: async (path) => { calls.push(["readFile", path]); return Buffer.from(need(path, "open").content, "hex"); },
  readdir: async (path, options) => {
    calls.push(["readdir", path, options]);
    return [...tree.keys()].filter((key) => key !== path && posix.dirname(key) === path).map((key) => ({ name: posix.basename(key) }));
  },
  writeFile: async (path, data, options) => {
    calls.push(["writeFile", path, data.length, options ?? null]);
    const found = tree.get(path);
    if (found?.type === "directory") throw systemError("EISDIR", "open");
    need(posix.dirname(path), "open");
    tree.set(path, { type: "file", mode: found?.mode ?? options?.mode ?? null, content: Buffer.from(data).toString("hex") });
  },
};
const refusing = (module, real) => Object.fromEntries(Object.entries(real).map(([name, value]) => [name, typeof value !== "function" ? value : () => {
  process.stderr.write(`THE PROBE ENDS: ${module} ${name} was called by a file of the packages\n`);
  process.exit(70);
}]));
globalThis.archiveDoubles = { archive: { ...refusing("node:fs/promises", realPromises), ...double }, promises: refusing("node:fs/promises", realPromises), fs: refusing("node:fs", realFs) };
const stand = (key) => ({
  url: `data:text/javascript,${encodeURIComponent(`const d = globalThis.archiveDoubles.${key};\n${Object.keys(globalThis.archiveDoubles[key]).map((name) => name === "default" ? "export default d;" : `export const ${name} = d.${name};`).join("\n")}`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    const parent = context.parentURL ?? "";
    if (!parent.includes(PACKAGES)) return next(specifier, context);
    if (specifier === "node:fs/promises" || specifier === "fs/promises") return stand(parent.endsWith(ARCHIVE) ? "archive" : "promises");
    if (specifier === "node:fs" || specifier === "fs") return stand("fs");
    return next(specifier, context);
  },
});
const { createSkillSyncArchive, extractSkillSyncArchive } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/skill-sync/skillSyncArchive.ts");

const reset = (nodes = []) => {
  calls = [];
  tree = new Map([["/", { type: "directory", mode: 0o755 }]]);
  for (const node of nodes) tree.set(node.path, { mtimeMs: 1600000000000, ...node });
};
const written = (tar) => {
  const blocks = [];
  for (let at = 0; at < tar.length; at += 512) blocks.push(tar.subarray(at, at + 512).toString("hex").replace(/(00)+$/, (zeros, _, index) => index % 2 ? "0" : ""));
  while (blocks.at(-1) === "") blocks.pop();
  return { length: tar.length, blocks };
};
const listed = () => [...tree].filter(([path]) => path !== "/").sort(([left], [right]) => (left < right ? -1 : 1))
  .map(([path, { type, mode, content }]) => (type === "file" ? { path, type, mode, content } : { path, type }));
const failure = (error) => (error.syscall ? { code: error.code } : { error: error.message, errorName: error.name,...(error.data && { data: error.data }) });

const rows = [{
  kind: "meta",
  node: process.version,
  mtimeMsOfANodeWithoutOne: 1600000000000,
  note: "node:fs/promises is a double in memory: no file was written, read or removed for a row; a mode of a directory is the double's own",
}];

// Building an archive.
const file = (path, content = "", more = {}) => ({ path, type: "file", mode: 0o644, content: Buffer.from(content).toString("hex"), ...more });
const directory = (path, more = {}) => ({ path, type: "directory", mode: 0o755, ...more });
const source = (sourcePath, archivePath) => ({ sourcePath, archivePath });
const create = async (name, { nodes = [], entries = [], kind, why }) => {
  reset(nodes);
  const row = { kind: kind ?? "create", name, ...(why && { why }), nodes, entries };
  try {
    const packed = await createSkillSyncArchive(entries);
    rows.push({ ...row, tar: written(gunzipSync(packed)) });
    return packed;
  } catch (error) {
    rows.push({ ...row, kind: "create-error", ...failure(error) });
  }
};
const one = (name, archivePath, content = "x", more = {}, options = {}) => create(name, { nodes: [file("/src", content, more)], entries: [source("/src", archivePath)], ...options });

// Unpacking one.
const field = (block, value, at) => Buffer.from(value, "latin1").copy(block, at);
const header = ({ name = "a", prefix = "", mode = "0000644", size = "00000000000", type = "0", owner = "zcode", magic = "ustar\u000000", sum = 0 }) => {
  const block = Buffer.alloc(512);
  Buffer.from(name).copy(block, 0, 0, 100);
  field(block, mode, 100);
  field(block, size, 124);
  field(block, "        ", 148);
  field(block, type, 156);
  field(block, magic, 257);
  field(block, owner, 265);
  field(block, owner, 297);
  Buffer.from(prefix).copy(block, 345, 0, 155);
  const checksum = block.reduce((total, byte) => total + byte, 0) + sum;
  field(block, `${checksum.toString(8).padStart(6, "0")}\u0000 `, 148);
  return block;
};
const item = (name, content = "", more = {}) => {
  const data = Buffer.from(content);
  return Buffer.concat([
    header({ name, size: data.length.toString(8).padStart(11, "0"), ...more }),
    data,
    Buffer.alloc((512 - (data.length % 512)) % 512),
  ]);
};
const END = Buffer.alloc(1024);
const unpack = async (name, tar, { limit, kind, gzip, nodes = [], why } = {}) => {
  reset(nodes);
  const bytes = gzip ?? gzipSync(tar);
  const row = { name, ...(why && { why }), ...(nodes.length && { nodes }), ...(gzip ? { gzip: gzip.toString("hex") } : { tar: written(tar) }), limit: limit ?? null };
  try {
    await extractSkillSyncArchive(bytes, "/target", limit === undefined ? {} : { maxExtractedBytes: limit });
    rows.push({ kind: kind ?? "extract", ...row, calls, tree: listed() });
  } catch (error) {
    rows.push({ kind: kind ?? "extract-error", ...row, ...failure(error), tree: listed() });
  }
};
const tarOf = (...parts) => Buffer.concat([...parts, END]);

// THE DOUBLE IS PROVEN FIRST: one archive of a small tree, unpacked by the original itself, must be
// the double's own calls and nothing else.
{
  const nodes = [directory("/src"), file("/src/x", "one", { mode: 0o755 })];
  const packed = await create("a tree", { nodes, entries: [source("/src", "p")] });
  const built = calls.map(([name]) => name).join(" ");
  if (built !== "lstat readdir lstat readFile") throw new Error(`the double does not hold: ${built}`);
  reset();
  await extractSkillSyncArchive(packed, "/target");
  const made = calls.map(([name]) => name).join(" ");
  if (made !== "mkdir mkdir mkdir writeFile") throw new Error(`the double does not hold: ${made}`);
  if (tree.get("/target/p/x")?.content !== "6f6e65") throw new Error("the double lost a content");
}

await create("nothing", {});
for (const length of [0, 1, 511, 512, 513]) await one(`${length} bytes`, "a", "x".repeat(length));
for (const mode of [0, 0o600, 0o755, 0o4755]) await one(`mode ${mode.toString(8)}`, "a", "x", { mode });
for (const mtimeMs of [0, 999, 1000, 1700000000123.75, -1, -1000, 8589934591999, 8589934592000]) await one(`time ${mtimeMs}`, "a", "x", { mtimeMs });
await one("signs in a content and a path", "d\u00e9/\u4e2d\ud834\udd1e", "\u00e9\u4e2d\ud834\udd1e\u0000\r\n");
await one("slashes at the end", "a/b//");
await create("one path twice", { nodes: [file("/one", "1"), file("/two", "22")], entries: [source("/one", "a"), source("/two", "a")] });
await one("a path with a line break", "a\nb");
await create("an empty directory", { nodes: [directory("/src", { mode: 0o700 })], entries: [source("/src", "p")] });
await create("a nested tree", {
  nodes: [directory("/src"), directory("/src/b"), directory("/src/b/c"), file("/src/b/c/z", "z"), file("/src/b/y", "y"), file("/src/a", "a"), file("/src/c", "c"), file("/last", "l")],
  entries: [source("/src", "p/q"), source("/last", "last")],
});
const names = ["b", "a", "B", "A", "a-b", "a_b", "ab", "aB", "1", "10", "2", "01", ".x", "x.y", "\u00e9", "e", "f", "Z", "z", "a b", "SKILL.md", "skill.json", "README.md", "index.js", "_z", "-z", "~z"];
if (JSON.stringify([...names].sort((left, right) => left.localeCompare(right))) !== JSON.stringify([...names].sort(new Intl.Collator("en").compare))) throw new Error("this run's order of names is not the English one");
await create("the order of names", { nodes: [directory("/src"), ...names.map((name) => file(`/src/${name}`))], entries: [source("/src", "p")] });
const long = (length, mark = "n") => mark.repeat(length);
for (const [name, path] of [
  ["100 bytes", long(100)],
  ["100 bytes in two parts", `${long(49)}/${long(50, "m")}`],
  ["101 bytes in two parts", `${long(50)}/${long(50, "m")}`],
  ["prefix of 155 and name of 100", `${long(155)}/${long(100, "m")}`],
  ["several parts", `${long(60)}/${long(60, "m")}/${long(60, "o")}/x`],
  ["two bytes a sign", `${"\u00e9".repeat(40)}/${"\u00e9".repeat(40)}`],
]) await one(`a long path: ${name}`, path);
for (const [name, path] of [["99 bytes", long(99)], ["100 bytes", long(100)], ["155 bytes", long(155)]]) await create(`a long directory: ${name}`, { nodes: [directory("/src")], entries: [source("/src", path)] });

for (const [name, path] of [
  ["one part of 101", long(101)],
  ["prefix of 156", `${long(156)}/x`],
  ["name of 101", `x/${long(101)}`],
  ["51 signs of two bytes", "\u00e9".repeat(51)],
]) await one(`too long: ${name}`, path);
await create("too long: a directory of 156", { nodes: [directory("/src")], entries: [source("/src", long(156))] });
for (const path of ["", "/a", "../a", "a/../b", "a//b", "./a", "a\\b", "C:a", "."]) await one(`unsafe: ${path}`, path);
await create("no source", { entries: [source("/none", "p")] });
await create("a link as the source", { nodes: [{ path: "/l", type: "link", mode: 0o777 }], entries: [source("/l", "p")] });
await create("a socket as the source", { nodes: [{ path: "/s", type: "socket", mode: 0o755 }], entries: [source("/s", "p")] });
await create("a link below a directory", { nodes: [directory("/src"), file("/src/a", "a"), { path: "/src/l", type: "link", mode: 0o777 }], entries: [source("/src", "p")] });
await create("a name with a backslash below a directory", { nodes: [directory("/src"), file("/src/a\\b", "a")], entries: [source("/src", "p")] });

await unpack("a file", tarOf(item("a", "hello\n")));
await unpack("only the end", END);
await unpack("nothing at all", Buffer.alloc(0));
await unpack("no end blocks", item("a", "x"));
await unpack("one block at the end", Buffer.concat([item("a", "x"), Buffer.alloc(512)]));
await unpack("a part of a block at the end", Buffer.concat([item("a", "x"), Buffer.alloc(100, 1)]));
await unpack("no padding behind the last file", Buffer.concat([header({ name: "a", size: "00000000003" }), Buffer.from("one")]));
await unpack("a file behind an empty block", Buffer.concat([item("a", "x"), Buffer.alloc(512), item("b", "y"), END]));
for (const length of [0, 511, 512, 513]) await unpack(`${length} bytes and a next file`, tarOf(item("a", "x".repeat(length)), item("b", "y")));
await unpack("another owner", tarOf(item("a", "x", { owner: "polybius" })));
await unpack("another magic", tarOf(item("a", "x", { magic: "ustar  \u0000" })));
await unpack("no magic", tarOf(item("a", "x", { magic: "" })));
await unpack("directories", tarOf(item("d/", "", { type: "5" }), item("d/e/f", "", { type: "5" }), item("d", "", { type: "5" })));
await unpack("a directory of mode 0 and a file in it", tarOf(item("d/", "", { type: "5", mode: "0000000" }), item("d/a", "x")));
await unpack("a directory with a size above the limit", tarOf(item("d", "content", { type: "5" }), item("a", "x")), { limit: 1 });
await unpack("the type zero", tarOf(item("a", "x", { type: "\u0000" })));
await unpack("a prefix", tarOf(item("c", "x", { prefix: "a/b" })));
await unpack("a prefix without a name", tarOf(item("", "", { prefix: "a/b", type: "5" })));
await unpack("name and prefix without NUL", tarOf(item(long(100), "x", { prefix: `${long(100, "p")}/${long(54, "q")}` })));
await unpack("a file with a slash at the end", tarOf(item("a/", "x")));
await unpack("a name that is not UTF-8", tarOf(item(Buffer.from([0x61, 0xff, 0x62, 0xe4, 0xb8]), "x")));
await unpack("one path twice", tarOf(item("a", "first", { mode: "0000755" }), item("a", "2", { mode: "0000600" })));
await unpack("one path, a slash more", tarOf(item("a", "first"), item("a/", "2")));
for (const mode of ["", "0000000", "0000600", "0000755", "0004777", "x"]) await unpack(`mode ${JSON.stringify(mode)}`, tarOf(item("a", "x", { mode })));
for (const size of ["1", "1 ", " 1", "00000000001 ", "000000000001"]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "x", { size })));
for (const size of ["", "           "]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "", { size })));
await unpack("the limit exactly", tarOf(item("a", "123"), item("b", "45")), { limit: 5 });
await unpack("an empty file and a limit of zero", tarOf(item("a")), { limit: 0 });
await unpack("one path twice counts twice", tarOf(item("a", "123"), item("a", "12")), { limit: 5 });
await unpack("empty blocks above the twin's bound", Buffer.alloc(3 + 1024 + 262144 + 1), { limit: 3 });

await unpack("one above the limit", tarOf(item("a", "123"), item("b", "456")), { limit: 5 });
await unpack("the first file above the limit", tarOf(item("a", "123")), { limit: 2 });
await unpack("one path twice above the limit", tarOf(item("a", "123"), item("a", "123")), { limit: 5 });
await unpack("a size behind the end", Buffer.concat([header({ name: "a", size: "00000000004" }), Buffer.from("one")]));
await unpack("a size behind the end and nothing there", header({ name: "a", size: "00000000004" }));
await unpack("a size far behind the end", tarOf(item("a", "x", { size: "77777777777" })));
await unpack("a directory with a size behind the end", item("d", "", { type: "5", size: "00000000001" }));
await unpack("the order: the size before the path", tarOf(item("../a", "", { size: "9" })));
await unpack("the order: the path before the type", tarOf(item("../a", "", { type: "2" })));
await unpack("the order: the type before the limit", tarOf(item("a", "123", { type: "2" })), { limit: 1 });
await unpack("the order: the limit before the data", header({ name: "a", size: "00000000004" }), { limit: 3 });
await unpack("the order: the limit before data far behind the end", tarOf(item("a", "x", { size: "77777777777" })), { limit: 3 });
for (const name of ["", "/a", "../a", "a/../b", "..", ".", "a//b", "./a", "a\\b", "C:a"]) await unpack(`unsafe: ${name}`, tarOf(item("ok", "x"), item(name, "x")));
await unpack("unsafe: a prefix that goes up", tarOf(item("a", "x", { prefix: ".." })));
await unpack("unsafe: a prefix at the root", tarOf(item("a", "x", { prefix: "/b" })));
await unpack("unsafe: a directory that goes up", tarOf(item("../d", "", { type: "5" })));
for (const type of ["1", "2", "3", "4", "6", "7", "x", "g", "L", "K", "S", "V", " ", "\u007f"]) await unpack(`type ${JSON.stringify(type)}`, tarOf(item("ok", "x"), item("a", "", { type })));
await unpack("a directory over a file", tarOf(item("a", "x"), item("a", "", { type: "5" })));
await unpack("a file over a directory", tarOf(item("a", "", { type: "5" }), item("a", "x")));
await unpack("a file below a file", tarOf(item("a", "x"), item("a/b", "y")));
for (const size of ["9", "x", ".", "-1"]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "x", { size }), item("b", "y")));

const packed = gzipSync(tarOf(item("a", "x")));
const changed = (at, value) => { const copy = Buffer.from(packed); copy[at < 0 ? copy.length + at : at] ^= value; return copy; };
for (const [name, gzip] of [
  ["no byte", Buffer.alloc(0)],
  ["cut in the middle", packed.subarray(0, packed.length >> 1)],
  ["cut by one byte", packed.subarray(0, -1)],
  ["no gzip", Buffer.from("no archive at all")],
  ["another checksum", changed(-8, 1)],
  ["another length", changed(-4, 1)],
]) {
  await unpack(`damaged: ${name}`, null, { gzip });
  await unpack(`damaged, with a limit: ${name}`, null, { gzip, limit: 1000 });
}
await unpack("behind the gzip: a second one", null, { gzip: Buffer.concat([gzipSync(item("a", "x")), gzipSync(tarOf(item("b", "y")))]) });
await unpack("behind the gzip: zeros", null, { gzip: Buffer.concat([packed, Buffer.alloc(8)]) });
await unpack("behind the gzip: other bytes", null, { gzip: Buffer.concat([packed, Buffer.from("more")]) });

// Many small files just below the limit: the row holds how the archive is made, not its bytes.
{
  const count = 600;
  reset();
  await extractSkillSyncArchive(gzipSync(tarOf(...Array.from({ length: count }, (_, index) => item(`n${index}`, "x")))), "/target", { maxExtractedBytes: count });
  rows.push({ kind: "many", name: "many small files at the limit", files: count, content: "78", limit: count, written: calls.filter(([name]) => name === "writeFile").length });
}

// What the original accepts and the port refuses.
await one("a path with NUL", "a\u0000b", "x", {}, { kind: "create-difference", why: "nul" });
await unpack("a target that stands", tarOf(item("a", "new")), { kind: "difference", why: "target", nodes: [directory("/target"), file("/target/a", "old", { mode: 0o600 }), file("/target/mine", "mine")] });
await unpack("a header with a wrong checksum", tarOf(item("a", "x", { sum: 1 })), { kind: "difference", why: "checksum" });
for (const size of ["1x", "19", "+1", "0x1", "1 1"]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "x", { size })), { kind: "difference", why: "size" });
await unpack("above 50 MiB without a limit", Buffer.alloc(50 * 1024 * 1024 + 1), { kind: "difference", why: "bound" });
await unpack("above the limit and 64 MiB", Buffer.alloc(3 + 64 * 1024 * 1024 + 1), { kind: "difference", why: "bound", limit: 3 });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
if (lines.some((line) => line.includes(homedir()) || /\/media\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  for (const name of ["a tree", "a link below a directory", "a file", "one above the limit", "a target that stands", "many small files at the limit"]) console.log(lines[rows.findIndex((row) => row.name === name)].slice(0, 1100));
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./skill_sync_archive_probe.out", import.meta.url)), `${lines.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
