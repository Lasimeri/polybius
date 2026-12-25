// Rows of node's own `node:path` (posix) for crates/zc-libs/src/posix_path.rs.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/posix_path_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/posix_path_probe.mjs record
//
// `small` prints one case of each kind and writes nothing; `record` writes posix_path_probe.out.
// A row holds no path of the machine: `process.cwd` answers an invented directory, which the
// row names; the row `meta` says that node asks it at every call.
import { existsSync, writeFileSync } from "node:fs";
import { posix } from "node:path";

const rows = [];
const realCwd = process.cwd();
const asksRealCwd = posix.resolve("a") === `${realCwd}/a`;
let cwd = "/w/d";
process.cwd = () => cwd;
rows.push({
  kind: "meta",
  node: process.version,
  resolve_of_a_is_under_the_real_directory: asksRealCwd,
  resolve_of_a_after_the_change: posix.resolve("a"),
});

const path = (text) =>
  rows.push({
    kind: "path",
    path: text,
    normalize: posix.normalize(text),
    dirname: posix.dirname(text),
    basename: posix.basename(text),
    extname: posix.extname(text),
    is_absolute: posix.isAbsolute(text),
  });
const basename = (text, ext) =>
  rows.push({ kind: "basename", path: text, ext, answer: posix.basename(text, ext) });
const join = (...parts) => rows.push({ kind: "join", parts, answer: posix.join(...parts) });
const resolve = (directory, ...parts) => {
  cwd = directory;
  rows.push({ kind: "resolve", cwd, parts, answer: posix.resolve(...parts) });
};
const relative = (directory, from, to) => {
  cwd = directory;
  rows.push({ kind: "relative", cwd, from, to, answer: posix.relative(from, to) });
};

// Every text of up to `longest` characters over the alphabet, the empty one first.
const texts = (longest) => {
  const all = [""];
  let last = [""];
  for (let length = 1; length <= longest; length += 1) {
    last = last.flatMap((head) => ["/", ".", "a"].map((unit) => head + unit));
    all.push(...last);
  }
  return all;
};

const small = process.argv[2] === "small";
if (small) {
  path("/a//b.c/");
  basename("a", "a");
  join("a", "..", "b/");
  resolve("/w/d", "x", "../y");
  relative("/w/d", "x", "/w/z");
} else {
  for (const text of texts(5)) path(text);
  for (const text of [
    "a/b/", "a//b", "/a//b//c", "//a", "///a", "//a//", "/..", "/../..", "../a", "../../a/..",
    "a/../../b", "file.tar.gz", "/d/file.tar.gz/", ".hidden", ".hidden.txt", "/d/.hidden",
    "name.", "name..", "..name", "a.b/c", "a b/c d.e f", "C:\\x\\y.z", "\u00e9t\u00e9/\u4e2d.\u6587",
    "/\u00e9/../\u4e2d/", "a\nb/c.d", "...", "a/...", "/a/b/../../../c/./d/",
  ]) path(text);

  const short = texts(2);
  for (const left of short) {
    for (const right of short) {
      join(left, right);
      resolve("/w/d", left, right);
      relative("/w/d", left, right);
      basename(left, right);
    }
  }
  for (const [text, ext] of [
    ["file.html", ".html"], ["/d/file.html", ".html"], ["/d/file.html/", ".html"],
    ["/d/file.html//", "file.html"], ["file.html", "file.html"], ["/file.html", "file.html"],
    ["file.html", "html"], ["file.html", ".txt"], ["file.html", ""], [".html", ".html"],
    ["/d/.html", ".html"], ["s", ".js"], ["d/s", ".js"], ["d/s/", ".js"], ["d/s//", ".js"],
    ["/s/", ".js"], ["s/", ".js"], ["///", ".js"], ["//", ".js"], ["a/b", "/b"], ["a/b", "a/b"],
    ["x/a/b", "a/b"], ["x/a/b/", "a/b"], ["b", "a/b"], ["file.js.js", ".js"],
    ["\u4e2d.\u6587", ".\u6587"], ["\u4e2d.\u6587", "\u4e2d.\u6587"], ["d/\u6587/", ".\u6587"],
    ["\u6587/", "a\u6587"], ["\u6587/", "ab\u6587"], ["file.\u00e9", ".\u00e8"],
  ]) basename(text, ext);

  join();
  for (const parts of [
    ["a"], ["a/"], ["", "", ""], ["", "a", ""], ["a", "", "b"], ["/", "a"], ["a", "/b"],
    ["a", "/", "b"], ["a/b", "..", "c"], ["a", "../..", "c"], ["/a", "../..", "c"],
    ["a", "b", "c/"], ["a", ".", "./"], ["..", "..", "a"], ["\u00e9", "../\u4e2d"],
    ["/a/", "/b/", "/c/"], ["//a", "b"],
  ]) join(...parts);

  for (const directory of ["/w/d", "/"]) {
    resolve(directory);
    for (const parts of [
      [""], ["."], [".."], ["../../.."], ["/"], ["//"], ["///"], ["a"], ["a/"], ["a//b"], ["/a/"],
      ["/a//b/../c"], ["a", "b"], ["/a", "b"], ["a", "/b"], ["/a", "../b"], ["/a", "../../b"],
      ["/a", ""], ["", "/a"], ["a", "b", "c"], ["/a", "b", "c"], ["a", "/b", "c"],
      ["a", "b", "/c"], ["/a", "..", ".."], ["/a", "", "b"], ["", "", ""], ["\u00e9", "\u4e2d/.."],
    ]) resolve(directory, ...parts);
    for (const [from, to] of [
      ["/a/b/c", "/a/b/d"], ["/a/b/c", "/a/b/c/d"], ["/a/b/c/d", "/a/b"], ["/a/b", "/a/bc"],
      ["/a/bc", "/a/b"], ["/", "/a"], ["/a", "/"], ["/a", "/a/"], ["/a/", "/a"], ["/a//b", "/a/b"],
      ["", ""], ["", "a"], ["a", ""], ["a", "b"], ["a/b", "a/c"], ["a", "/a"], ["/a", "a"],
      ["/w/d", ""], ["", "/w/d"], ["/w", "x"], ["x", "/w"], ["../x", "y"], ["../../..", "y"],
      ["/w/d/e", "e"], ["/\u00e9", "/\u4e2d/x"], ["/a/../b", "/b/c"], ["/x/y", "/z/w/v"],
    ]) relative(directory, from, to);
  }
}

// ASCII only: a character above U+007E is written as the escape of its UTF-16 units.
const line = (row) =>
  JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) =>
    `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);

if (small) {
  for (const row of rows) console.log(line(row));
} else {
  const record = new URL("./posix_path_probe.out", import.meta.url);
  if (existsSync(record)) throw new Error("the record stands and is not rewritten");
  writeFileSync(record, `${rows.map(line).join("\n")}\n`);
  const holdsThePath = rows.some((row) => line(row).includes(realCwd));
  console.log(`rows ${rows.length}, a path of the machine in a row: ${holdsThePath}`);
}
