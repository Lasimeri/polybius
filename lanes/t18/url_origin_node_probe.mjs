// Lane t18: node's own `new URL(text).origin` for the 37 texts of url_origin_probe.out (the record
// of bun, which differs from node in some of them). No network: every address is only a text. One
// JSON object per line, ASCII.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/url_origin_node_probe.mjs
// The guard of home_guard.ts, written out: node reads no TypeScript import of this lane.
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("url_origin_node_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}
if (process.versions.bun) {
  console.error("url_origin_node_probe: this record is node's");
  process.exit(1);
}
const lines = readFileSync(`${here}/url_origin_probe.out`, "utf8")
  .trimEnd()
  .split("\n")
  .map((line) => JSON.parse(line).url)
  .map((url) => JSON.stringify({ kind: "origin", url, origin: new URL(url).origin }));
writeFileSync(`${here}/url_origin_node_probe.out`, `${lines.join("\n")}\n`);
console.log(`url_origin_node_probe: ${lines.length} lines`);
