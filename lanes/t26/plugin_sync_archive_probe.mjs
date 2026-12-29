// Rows of the original for plugin-sync/pluginSyncArchive.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_sync_archive_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/plugin_sync_archive_probe.mjs record
//
// NOTHING IS WRITTEN FOR A CASE: a double stands in the place of the whole of node:fs/promises and
// keeps its tree in a map in memory. Every other file function that a file of the packages could
// import ends the probe. node:zlib is real, it is a computation. The one file that this script
// writes is its own record. Every path, name and content is invented.
//
// A SIZE WITH A MINUS SIGN IS HANDED TO THE ORIGINAL BY NO CASE: it appears to loop without end
// there (read, not probed), and `header` refuses to build one.
//
// A tar is written as { length, blocks }: its blocks of 512 bytes in hex without the zeros at the
// end of each, and without the empty blocks at the end of the list.
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import { homedir } from "node:os";
import { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";

await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const ARCHIVE = "/plugin-sync/pluginSyncArchive.ts";
const small = process.argv[2] === "small";
const NOW = 1700000000999;
Date.now = () => NOW;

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
  chmod: async (path, mode) => { calls.push(["chmod", path, mode]); need(path, "chmod").mode = mode; },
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
    calls.push(["writeFile", path, data.length, options]);
    const found = tree.get(path);
    if (found?.type === "directory") throw systemError("EISDIR", "open");
    need(posix.dirname(path), "open");
    tree.set(path, { type: "file", mode: found?.mode ?? options.mode, content: Buffer.from(data).toString("hex") });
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
const { createPluginSyncArchive, extractPluginSyncArchive, PLUGIN_SYNC_METADATA_ARCHIVE_PATH } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/plugin-sync/pluginSyncArchive.ts");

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
const failure = (error) => (error.syscall ? { code: error.code } : { error: error.message });

const rows = [{
  kind: "meta",
  node: process.version,
  now: NOW,
  mtimeMsOfANodeWithoutOne: 1600000000000,
  metadataPath: PLUGIN_SYNC_METADATA_ARCHIVE_PATH,
  note: "node:fs/promises is a double in memory: no file was written or read for a row; a mode of a directory is the double's own",
}];

// Building an archive.
const file = (path, content = "", more = {}) => ({ path, type: "file", mode: 0o644, content: Buffer.from(content).toString("hex"), ...more });
const directory = (path, more = {}) => ({ path, type: "directory", mode: 0o755, ...more });
const text = (archivePath, content = "", more = {}) => ({ content, archivePath, ...more });
const source = (sourcePath, archivePath) => ({ sourcePath, archivePath });
const NONE = { plugins: [] };
const create = async (name, { nodes = [], entries = [], metadata = NONE }) => {
  reset(nodes);
  const row = { kind: "create", name, nodes, entries, metadata };
  try {
    const packed = await createPluginSyncArchive({ entries, metadata });
    rows.push({ ...row, tar: written(gunzipSync(packed)) });
    return packed;
  } catch (error) {
    rows.push({ ...row, kind: "create-error", ...failure(error) });
  }
};

// Unpacking one.
const field = (block, value, at) => Buffer.from(value, "latin1").copy(block, at);
const header = ({ name = "a", prefix = "", mode = "0000644", size = "00000000000", type = "0", owner = "zcode", magic = "ustar\u000000", sum = 0 }) => {
  if (size.includes("-")) throw new Error("no case hands over a negative size");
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
    await extractPluginSyncArchive(bytes, "/target", limit === undefined ? {} : { maxExtractedBytes: limit });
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
  await extractPluginSyncArchive(packed, "/target");
  const made = calls.map(([name]) => name).join(" ");
  if (made !== "mkdir mkdir mkdir writeFile chmod mkdir writeFile chmod") throw new Error(`the double does not hold: ${made}`);
  if (tree.get("/target/p/x")?.mode !== 0o755) throw new Error("the double lost a mode");
}

await create("nothing", {});
await create("a text", { entries: [text("a.txt", "hello\n")] });
for (const length of [0, 1, 511, 512, 513]) await create(`${length} bytes`, { entries: [text("a", "x".repeat(length))] });
for (const mode of [0, 0o600, 0o755, 0o4755, 0o100644]) await create(`mode ${mode.toString(8)}`, { entries: [text("a", "x", { mode })] });
for (const mtimeMs of [0, 999, 1000, 1700000000123.75, -1, -1000, 8589934591999]) await create(`time ${mtimeMs}`, { entries: [text("a", "x", { mtimeMs })] });
await create("signs in a content and a path", { entries: [text("d\u00e9/\u4e2d\ud834\udd1e", "\u00e9\u4e2d\ud834\udd1e\u0000\r\n")] });
await create("slashes at the end", { entries: [text("a/b//", "x")] });
await create("one path twice", { entries: [text("a", "1"), text("a", "22")] });
await create("the metadata path as an entry", { entries: [text(".zcode-plugin-sync.json", "x")] });
await create("a path with NUL", { entries: [text("a\u0000b", "x")] });
await create("a path with a line break", { entries: [text("a\nb", "x")] });
await create("metadata", {
  metadata: {
    plugins: [
      { name: "One \"q\" \\ \u0001 \u00e9 \u2028", pluginId: "one@m", directoryName: "one", enabled: true },
      { name: "", pluginId: "two@m", directoryName: "two", enabled: false },
      { name: "Three", pluginId: "three@m", directoryName: "three" },
    ],
    marketplaceSources: [{ marketplaceId: "m", directoryName: "m-dir" }],
  },
});
await create("metadata with an empty list", { metadata: { plugins: [], marketplaceSources: [] } });
await create("a source file", { nodes: [file("/src/x", "one", { mode: 0o600, mtimeMs: 1600000000999.5 })], entries: [source("/src/x", "p/y")] });
await create("an empty directory", { nodes: [directory("/src", { mode: 0o700 })], entries: [source("/src", "p")] });
await create("a nested tree", {
  nodes: [directory("/src"), directory("/src/b"), directory("/src/b/c"), file("/src/b/c/z", "z"), file("/src/b/y", "y"), file("/src/a", "a"), file("/src/c", "c")],
  entries: [source("/src", "p/q"), text("last", "l")],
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
]) await create(`a long path: ${name}`, { entries: [text(path, "x")] });
for (const [name, path] of [["99 bytes", long(99)], ["100 bytes", long(100)], ["155 bytes", long(155)]]) await create(`a long directory: ${name}`, { nodes: [directory("/src")], entries: [source("/src", path)] });

for (const [name, path] of [
  ["one part of 101", long(101)],
  ["prefix of 156", `${long(156)}/x`],
  ["name of 101", `x/${long(101)}`],
  ["51 signs of two bytes", "\u00e9".repeat(51)],
]) await create(`too long: ${name}`, { entries: [text(path, "x")] });
await create("too long: a directory of 156", { nodes: [directory("/src")], entries: [source("/src", long(156))] });
for (const path of ["", "/a", "../a", "a/../b", "a//b", "./a", "a\\b", "C:a", "."]) await create(`unsafe: ${path}`, { entries: [text(path, "x")] });
await create("a time that needs twelve digits", { entries: [text("a", "x", { mtimeMs: 8589934592000 })] });
await create("no source", { entries: [source("/src/none", "p")] });
await create("a link as the source", { nodes: [{ path: "/src/l", type: "link", mode: 0o777 }], entries: [source("/src/l", "p")] });
await create("a socket as the source", { nodes: [{ path: "/src/s", type: "socket", mode: 0o755 }], entries: [source("/src/s", "p")] });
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
for (const mode of ["0000000", "0000555", "0000300"]) await unpack(`a directory of mode ${mode} and a file in it`, tarOf(item("d/", "", { type: "5", mode }), item("d/a", "x")));
await unpack("a directory with a size", tarOf(item("d", "content", { type: "5" }), item("a", "x")), { limit: 1 });
await unpack("the type zero", tarOf(item("a", "x", { type: "\u0000" })));
await unpack("a prefix", tarOf(item("c", "x", { prefix: "a/b" })));
await unpack("a prefix without a name", tarOf(item("", "", { prefix: "a/b", type: "5" })));
await unpack("name and prefix without NUL", tarOf(item(long(100), "x", { prefix: `${long(100, "p")}/${long(54, "q")}` })));
await unpack("a file with a slash at the end", tarOf(item("a/", "x")));
await unpack("a name that is not UTF-8", tarOf(item(Buffer.from([0x61, 0xff, 0x62, 0xe4, 0xb8]), "x")));
await unpack("one path twice", tarOf(item("a", "first", { mode: "0000755" }), item("a", "2", { mode: "0000600" })));
await unpack("one path, a slash more", tarOf(item("a", "first"), item("a/", "2")));
for (const mode of ["", "0", "0000001", "0000600", "0000777", "0004755", "0100755", "0001000", "755 ", " 755", "75x", "9", "x", "-755", "+755", "00000755", "77777777"]) await unpack(`mode ${JSON.stringify(mode)}`, tarOf(item("a", "x", { mode })));
for (const size of ["1", "1 ", " 1", "00000000001 ", "000000000001"]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "x", { size })));
for (const size of ["", "           "]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "", { size })));
await unpack("the limit exactly", tarOf(item("a", "123"), item("b", "45")), { limit: 5 });
await unpack("an empty file and a limit of zero", tarOf(item("a")), { limit: 0 });
await unpack("one path twice counts twice", tarOf(item("a", "123"), item("a", "12")), { limit: 5 });
await unpack("the unpacked size at its bound", Buffer.alloc(3 + 1024 + 262144), { limit: 3 });

await unpack("one above the limit", tarOf(item("a", "123"), item("b", "456")), { limit: 5 });
await unpack("the first file above the limit", tarOf(item("a", "123")), { limit: 2 });
await unpack("one path twice above the limit", tarOf(item("a", "123"), item("a", "123")), { limit: 5 });
await unpack("the unpacked size above its bound", Buffer.alloc(3 + 1024 + 262144 + 1), { limit: 3 });
await unpack("a size behind the end", Buffer.concat([header({ name: "a", size: "00000000004" }), Buffer.from("one")]));
await unpack("a size far behind the end", tarOf(item("a", "x", { size: "77777777777" })));
await unpack("a directory with a size behind the end", item("d", "", { type: "5", size: "00000000001" }));
for (const name of ["", "/a", "../a", "a/../b", "..", ".", "a//b", "./a", "a\\b", "C:a"]) await unpack(`unsafe: ${name}`, tarOf(item("ok", "x"), item(name, "x")));
await unpack("unsafe: a prefix that goes up", tarOf(item("a", "x", { prefix: ".." })));
await unpack("unsafe: a prefix at the root", tarOf(item("a", "x", { prefix: "/b" })));
await unpack("unsafe: a directory that goes up", tarOf(item("../d", "", { type: "5" })));
await unpack("unsafe before its type", tarOf(item("../a", "", { type: "2" })));
for (const type of ["1", "2", "3", "4", "6", "7", "x", "g", "L", "K", "S", "V", " ", "\u007f"]) await unpack(`type ${JSON.stringify(type)}`, tarOf(item("ok", "x"), item("a", "", { type })));
await unpack("a directory over a file", tarOf(item("a", "x"), item("a", "", { type: "5" })));
await unpack("a file over a directory", tarOf(item("a", "", { type: "5" }), item("a", "x")));
await unpack("a file below a file", tarOf(item("a", "x"), item("a/b", "y")));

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

// What the original accepts and the port refuses.
await unpack("a target that stands", tarOf(item("a", "new")), { kind: "difference", why: "target", nodes: [directory("/target"), file("/target/a", "old", { mode: 0o600 }), file("/target/mine", "mine")] });
await unpack("a header with a wrong checksum", tarOf(item("a", "x", { sum: 1 })), { kind: "difference", why: "checksum" });
for (const size of ["1x", "19", "+1", "0x1", "1 1"]) await unpack(`size ${JSON.stringify(size)}`, tarOf(item("a", "x", { size })), { kind: "difference", why: "size" });
for (const size of ["9", "x", "."]) await unpack(`size ${JSON.stringify(size)}, no number`, tarOf(item("a", "x", { size }), item("b", "y")), { kind: "difference", why: "size" });
await unpack("a size that is no number, with a limit", tarOf(item("a", "x", { size: "9" })), { kind: "difference", why: "size", limit: 0 });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
if (lines.some((line) => line.includes(homedir()) || /\/media\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  for (const name of ["a tree", "a link below a directory", "a file", "one above the limit", "a target that stands"]) console.log(lines[rows.findIndex((row) => row.name === name)].slice(0, 1100));
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./plugin_sync_archive_probe.out", import.meta.url)), `${lines.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
