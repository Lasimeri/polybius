// Lane t23 run 28, step B2a2: the edges of node's JSON.parse that engine_errors_probe.out does not hold.
// - cut: a literal (true, false, null) cut at every place by every kind of character.
// - escape: a backslash before a character of every range, and the four digits of a \u cut.
// - other: a character above U+00FF, a quote or a minus sign where each other rule expects something.
// - line: what counts as the end of a line.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/engine_errors_edges_probe.mjs
// A text that is not ASCII is written as its UTF-16 units (inputUnits, textUnits). Recorded once.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const OUT = fileURLToPath(new URL("./engine_errors_edges_probe.out", import.meta.url));
if (fs.existsSync(OUT)) throw new Error("the record exists: it is recorded once");
if (process.versions.bun) throw new Error("this probe asks node");
const node = process.version;
const c = (...units) => String.fromCharCode(...units);

const cuts = ["1", "0", "-", '"', " ", "\t", "\n", "\r", ",", "]", "}", ":", "[", "{", "x", "E", ".", "/", "\\", "'", c(0), c(1), c(0x7f), c(0xe9), c(0x100), c(0xd801, 0xdc00), c(0xd801)];
const parts = ["true", "false", "null"].flatMap((word) => Array.from({ length: word.length - 1 }, (_, i) => word.slice(0, i + 1)));
const cut = [
  ...parts.flatMap((part) => cuts.map((it) => part + it)),
  ...cuts.map((it) => `[tru${it}]`), ...cuts.map((it) => `{"a":nul${it}}`),
  't"x"', '[nul"a"]', "[1,\n fals-1]", `[${"1,".repeat(12)}tru1${",2".repeat(12)}]`, `[${"1,".repeat(12)}tru ${",2".repeat(12)}]`, "true1", 'null"a"', "false-", "true true",
];

const after = [1, 9, 0xa, 0xd, 0x1f, 0x20, 0x27, 0x2d, 0x30, 0x41, 0x55, 0x5b, 0x7e, 0x7f, 0x80, 0xe9, 0xff, 0x100, 0x3b1, 0x2028, 0x4e2d, 0xd7ff, 0xe000, 0xfeff, 0xffff].map((unit) => c(unit));
after.push(c(0xd801, 0xdc00), c(0xd801), c(0xdc00));
const escape = [
  ...after.map((it) => `"\\${it}"`), ...after.map((it) => `"\\${it}`), ...after.map((it) => `{"a":"some text \\${it} and more of it"}`),
  ...["", "1", "12", "12a"].flatMap((digits) => ["", '"', "g", " ", "\n", "-", "\\", c(1), c(0xe9), c(0x100), c(0xff11), c(0xd801, 0xdc00)].map((it) => `"\\u${digits}${it}`)),
];

const strange = ['"', "-", "1", "\\", c(1), c(0xe9), c(0x100), c(0x2028), c(0xd801, 0xdc00), c(0xdc00)];
const other = ["", "-", "1.", "1e", "1e+", "0", "1", "[", "[1", "[1,", "{", '{"a"', '{"a":', '{"a":1', '{"a":1,', '"a"', "[] ", "Infinity", "NaN", "undefined"]
  .flatMap((start) => strange.map((it) => start + it));

const ends = ["\n", "\r", "\r\n", "\n\r", "\r\r", "\n\n", "\r\n\r\n", "\r\r\n"];
const line = [
  ...ends.map((it) => `${it}{x`), ...ends.map((it) => `[1${it},${it} 2 x]`), ...ends.map((it) => `[1 x${it}]`), ...ends.map((it) => `"a${it}"`), ...ends.map((it) => `1.${it}`),
  ...[0x2028, 0x2029, 0x85, 0xb, 0xc].map((unit) => `["${c(unit)}" x]`), `["${c(0x2028)}",\n"${c(0x2029)}" x]`,
];

const ascii = (text) => /^[\x00-\x7e]*$/.test(text);
const told = (name, text) => (ascii(text) ? { [name]: text } : { [`${name}Units`]: Array.from({ length: text.length }, (_, i) => text.charCodeAt(i)) });
const rows = [];
const seen = new Set();
for (const [kind, inputs] of Object.entries({ cut, escape, other, line })) {
  for (const input of inputs) {
    if (seen.has(input)) continue;
    seen.add(input);
    let outcome;
    try {
      outcome = told("value", JSON.stringify(JSON.parse(input)));
    } catch (error) {
      if (error.name !== "SyntaxError") throw error;
      outcome = told("text", error.message);
    }
    rows.push({ kind, ...told("input", input), ...outcome, node });
  }
}
fs.writeFileSync(OUT, rows.map((row) => `${JSON.stringify(row)}\n`).join(""));
const count = (kind) => `${kind} ${rows.filter((row) => row.kind === kind).length}`;
console.log(`${rows.length} rows under node ${node}: ${["cut", "escape", "other", "line"].map(count).join(", ")}`);
