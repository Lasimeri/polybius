// Four rows of the original that try to make commands/commandFileParser.ts answer null: its line 106
// (an empty name) and its line 153 (an error inside the parser).
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/command_file_null_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/command_file_null_probe.mjs record
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const { CommandFileParser } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/commands/commandFileParser.ts");

const rows = [
  { name: "empty-path", content: "x", path: "" },
  { name: "extension-alone", content: "x", path: "dir/.md" },
  { name: "broken-head", content: "---\ndescription\n: x\n  - [\n---", path: "a.md" },
  { name: "content-is-no-text", content: null, path: "a.md" },
].map((row) => ({ kind: "null", ...row, answer: CommandFileParser.parseCommandFile(row.content, row.path) }));

const out = new URL("./command_file_null_probe.out", import.meta.url);
const text = `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`;
if (process.argv[2] === "small") {
  console.log(text);
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, text);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
