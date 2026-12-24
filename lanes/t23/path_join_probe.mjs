// Lane t23 run 19: what real NODE (not bun) answers for join, dirname, basename and resolve of
// node:path (POSIX). One JSON object per line: { fn, args, out }.
// `join` runs over no part, every part alone, every pair of PARTS and the triples of TRIPLE;
// `dirname` and `basename` over every part alone; `resolve` over every absolute first part, then
// over relative first parts with the working directory masked.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/path_join_probe.mjs
import fs from "node:fs";
import { posix } from "node:path";

const PARTS = [
  "", ".", "..", "/", "//", "./", "../", "/.", "/..", "a", "a/", "a//", "/a", "/a/", "//a", "a/b",
  "a//b", "/a/b", "/a/b/", "./a", "../a", "../../a", "a/..", "a/../", "a/../..", "a/../../b",
  "/a/..", "/../a", "a/.", "a/./b", "...", ".a", "a..", " ", "a b",
];
const TRIPLE = ["", ".", "..", "/", "a", "/a", "a/", "../b"];
const rows = [];
const add = (fn, args) => rows.push(JSON.stringify({ fn, args, out: posix[fn](...args) }));

add("join", []);
for (const part of PARTS) add("join", [part]);
for (const left of PARTS) for (const right of PARTS) add("join", [left, right]);
for (const first of TRIPLE)
  for (const second of TRIPLE) for (const third of TRIPLE) add("join", [first, second, third]);
for (const part of PARTS) add("dirname", [part]);
for (const part of PARTS) add("basename", [part]);
for (const base of PARTS.filter((part) => part.startsWith("/")))
  for (const part of PARTS) add("resolve", [base, part]);
// A relative first part: node puts the working directory in front. It is masked as UP0, the
// directory above it as UP1, the one above that as UP2.
const cwd = process.cwd();
const mask = (path) => {
  let directory = cwd;
  for (let level = 0; level < 3; level += 1) {
    if (path === directory || path.startsWith(`${directory}/`)) return `UP${level}${path.slice(directory.length)}`;
    directory = posix.dirname(directory);
  }
  return path;
};
for (const base of ["", ".", "..", "a", "a/", "../a", "./a"])
  for (const part of ["", ".", "..", "a", "../b", "/a", "b/", "/"])
    rows.push(JSON.stringify({ fn: "resolve", args: [base, part], out: mask(posix.resolve(base, part)) }));
if (rows.some((row) => row.includes(cwd.split("/")[1]))) throw new Error("a row holds a part of the working directory");
fs.writeFileSync("lanes/t23/path_join_probe.out", `${rows.join("\n")}\n`);
console.log(`${rows.length} rows, node ${process.version}`);
