// Rows of the original for symlinkPointsToTarget.ts, over a small tree of real links.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/symlink_points_to_target_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/symlink_points_to_target_probe.mjs record
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/symlink_points_to_target_probe.mjs check
//
// The tree lies in a directory of its own under target/t26/probe-scratch, every link of it points
// inside it, and it is left standing: a run makes only what is missing. `check` takes the rows once
// more and compares them with the record.
//
// An `entry` row is one entry of the tree, in the order of its making. In its `path` and its `to`
// `%FE` stands for the byte 0xFE. A `case` row is one call and its answer. SCRATCH stands for the
// path of the tree.
import { existsSync, lstatSync, mkdirSync, readFileSync, readlinkSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./symlink_points_to_target_probe.out", import.meta.url));
const taken = existsSync(out);
const { symlinkPointsToTarget } = await import(new URL("../../../ref/ZCodium-build/packages/services/src/symlinkPointsToTarget.ts", import.meta.url).href);
const tree = fileURLToPath(new URL("../../../target/t26/probe-scratch/symlink-tree", import.meta.url));

const entries = [
  { entry: "directory", path: "target" },
  { entry: "directory", path: "other" },
  { entry: "directory", path: "deep/inner" },
  { entry: "directory", path: "deep/target" },
  { entry: "directory", path: "hub/target" },
  { entry: "directory", path: "bytes-%FE" },
  { entry: "directory", path: "bytes-%FF" },
  { entry: "directory", path: "mark-%FD" },
  { entry: "directory", path: "mark-%EF%BF%BD" },
  { entry: "file", path: "plain" },
  { entry: "link", path: "absolute", to: "SCRATCH/target" },
  { entry: "link", path: "relative", to: "target" },
  { entry: "link", path: "dotted", to: "./other/../target" },
  { entry: "link", path: "to-other", to: "SCRATCH/other" },
  { entry: "link", path: "to-link", to: "relative" },
  { entry: "link", path: "to-link-absolute", to: "SCRATCH/absolute" },
  { entry: "link", path: "to-file", to: "plain" },
  { entry: "link", path: "to-tree", to: "." },
  { entry: "link", path: "dangling", to: "SCRATCH/missing" },
  { entry: "link", path: "dangling-relative", to: "missing" },
  { entry: "link", path: "loop-a", to: "loop-b" },
  { entry: "link", path: "loop-b", to: "loop-a" },
  { entry: "link", path: "deep/inner/up", to: "../target" },
  { entry: "link", path: "hub/door", to: "../deep/inner" },
  { entry: "link", path: "to-bytes-fe", to: "bytes-%FE" },
  { entry: "link", path: "to-bytes-ff", to: "bytes-%FF" },
  { entry: "link", path: "via-fe", to: "to-bytes-fe" },
  { entry: "link", path: "to-mark", to: "mark-%FD" },
];

const bytes = (text) => Buffer.from(text.replaceAll("SCRATCH", tree).replace(/%([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16))), "latin1");
const lies = (path) => lstatSync(path, { throwIfNoEntry: false }) !== undefined;
for (const { path, to } of entries) {
  if (to === undefined) continue;
  const end = resolve(dirname(`${tree}/${path}`), to.replaceAll("SCRATCH", tree));
  if (end !== tree && !end.startsWith(`${tree}/`)) throw new Error(`the link ${path} leaves the tree`);
}
let made = 0;
for (const { entry, path, to } of entries) {
  const place = bytes(`SCRATCH/${path}`);
  if (lies(place)) {
    if (entry === "link" && !readlinkSync(place, { encoding: "buffer" }).equals(bytes(to))) throw new Error(`the link ${path} is another one`);
    continue;
  }
  made += 1;
  if (entry === "directory") mkdirSync(place, { recursive: true });
  else if (entry === "file") writeFileSync(place, "plain\n");
  else symlinkSync(bytes(to), place);
}

const cases = [
  ["SCRATCH/absolute", "SCRATCH/target"],
  ["SCRATCH/relative", "SCRATCH/target"],
  ["SCRATCH/dotted", "SCRATCH/target"],
  ["SCRATCH/to-other", "SCRATCH/target"],
  ["SCRATCH/to-other", "SCRATCH/other"],
  ["SCRATCH/to-link", "SCRATCH/target"],
  ["SCRATCH/to-link-absolute", "SCRATCH/target"],
  ["SCRATCH/absolute", "SCRATCH/relative"],
  ["SCRATCH/absolute", "SCRATCH/to-link"],
  ["SCRATCH/absolute", "SCRATCH/to-other"],
  ["SCRATCH/absolute", "SCRATCH/absolute"],
  ["SCRATCH/absolute", "SCRATCH/target/"],
  ["SCRATCH/absolute", "SCRATCH/other/../target/."],
  ["SCRATCH/absolute/", "SCRATCH/target"],
  ["SCRATCH/other/../relative", "SCRATCH/target"],
  ["SCRATCH/to-file", "SCRATCH/plain"],
  ["SCRATCH/to-file", "SCRATCH/target"],
  ["SCRATCH/to-tree", "SCRATCH"],
  ["SCRATCH/dangling", "SCRATCH/target"],
  ["SCRATCH/dangling", "SCRATCH/missing"],
  ["SCRATCH/dangling-relative", "SCRATCH/target"],
  ["SCRATCH/absolute", "SCRATCH/dangling"],
  ["SCRATCH/loop-a", "SCRATCH/target"],
  ["SCRATCH/loop-a", "SCRATCH/loop-b"],
  ["SCRATCH/absolute", "SCRATCH/loop-a"],
  ["SCRATCH/plain", "SCRATCH/target"],
  ["SCRATCH/plain", "SCRATCH/plain"],
  ["SCRATCH/target", "SCRATCH/target"],
  ["SCRATCH/other", "SCRATCH/target"],
  ["SCRATCH/missing", "SCRATCH/target"],
  ["SCRATCH/missing", "SCRATCH/missing"],
  ["SCRATCH/absolute", "SCRATCH/missing"],
  ["SCRATCH/plain/below", "SCRATCH/target"],
  ["SCRATCH/deep/inner/up", "SCRATCH/deep/target"],
  ["SCRATCH/hub/door/up", "SCRATCH/deep/target"],
  ["SCRATCH/hub/door/up", "SCRATCH/hub/target"],
  ["SCRATCH/to-bytes-fe", "SCRATCH/to-bytes-fe"],
  ["SCRATCH/via-fe", "SCRATCH/to-bytes-fe"],
  ["SCRATCH/via-fe", "SCRATCH/to-bytes-ff", false],
  ["SCRATCH/to-mark", "SCRATCH/mark-\ufffd", false],
  ["", "SCRATCH/target"],
  ["SCRATCH/absolute", ""],
  ["SCRATCH/absolute\0", "SCRATCH/target"],
  ["SCRATCH/absolute", "SCRATCH/target\0"],
];

const rows = [{ kind: "meta", node: process.version }];
for (const entry of entries) rows.push({ kind: "entry", ...entry });
// A third member is the port's answer where it differs by the coordinator's ruling: the port compares
// real paths by their bytes, and a link whose text is not UTF-8 answers false.
for (const [link, target, port] of cases) {
  const answer = await symlinkPointsToTarget(link.replace("SCRATCH", tree), target.replace("SCRATCH", tree));
  rows.push(port === undefined ? { kind: "case", link, target, answer } : { kind: "difference", link, target, answer, port });
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const text = `${lines.join("\n")}\n`;
const yes = rows.filter(({ answer }) => answer === true).length;
const summary = `rows ${rows.length}, entries ${entries.length} (${made} made in this run), cases ${cases.length}, true ${yes}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  const wanted = ["absolute", "to-other", "dangling", "loop-a", "hub/door/up", "via-fe"].map((name) => `"link":"SCRATCH/${name}"`);
  console.log(wanted.map((name) => lines.find((line) => line.includes(name))).join("\n"));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, text);
    console.log(summary);
  }
} else if (process.argv[2] === "check") {
  console.log(`${summary}, same as the record ${taken && readFileSync(out, "utf8") === text}`);
}
