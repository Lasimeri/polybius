// Rows of the original for zcode-agent/modelTrajectoryFileTail.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/model_trajectory_tail_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/model_trajectory_tail_probe.mjs record
//
// NO FILE IS OPENED FOR A CASE: `open` of node:fs/promises, `homedir` of node:os and
// `getDataBaseDir` of #src/paths.js are doubles, whole modules; any other import of the original
// but node:path ends the probe. The double of a file is a recipe: every byte is "a" but for the
// pieces in `put` ([offset, bytes in hex]); `size` is what stat says, `holds` how many bytes there
// are, `piece` the most that one read gives. The one file that this script writes is its record.
// A row holds the length of the text in UTF-16 units and the SHA-256 of its UTF-8 form. The
// original's data root is written as @ROOT@. Every path and text is invented.
import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { registerHooks } from "node:module";

await import("../t23/node_ts_hooks.mjs");
const TAIL = "/services/src/zcode-agent/modelTrajectoryFileTail.ts";
const LIMIT = 32 * 1024 * 1024;
const small = process.argv[2] === "small";
if (!small && process.argv[2] !== "record") throw new Error("small or record");

let calls = [];
let script = {};
let home = "/invented/home";
let base = "/invented/base";
const systemError = (code, syscall) => Object.assign(new Error(`${code}: invented, ${syscall}`), { code, syscall });
const fill = (buffer, offset, length, position) => {
  buffer.fill(0x61, offset, offset + length);
  for (const [at, hex] of script.put ?? []) {
    const bytes = Buffer.from(hex, "hex");
    for (let i = 0; i < bytes.length; i += 1) {
      const place = at + i - position;
      if (place >= 0 && place < length) buffer[offset + place] = bytes[i];
    }
  }
};
const open = async (path, flags) => {
  calls.push(["open", path, flags]);
  if (script.fails === "open") throw systemError(script.code, "open");
  let reads = 0;
  return {
    stat: async () => {
      calls.push(["stat"]);
      if (script.fails === "stat") throw systemError(script.code, "fstat");
      return { size: script.size };
    },
    read: async (buffer, offset, length, position) => {
      calls.push(["read", offset, length, position]);
      reads += 1;
      if (script.fails === "read" && reads === script.at) throw systemError(script.code, "read");
      const left = Math.max(0, (script.holds ?? script.size) - position);
      const bytesRead = Math.min(length, left, script.piece ?? length);
      fill(buffer, offset, bytesRead, position);
      return { bytesRead, buffer };
    },
    close: async () => {
      calls.push(["close"]);
      if (script.fails === "close") throw systemError(script.code, "close");
    },
  };
};
globalThis.tailDoubles = { open, homedir: () => home, getDataBaseDir: () => base };
const stand = (name) => ({
  url: `data:text/javascript,${encodeURIComponent(`export const ${name} = globalThis.tailDoubles.${name};`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    if (!(context.parentURL ?? "").endsWith(TAIL)) return next(specifier, context);
    if (specifier === "node:fs/promises") return stand("open");
    if (specifier === "node:os") return stand("homedir");
    if (specifier === "#src/paths.js") return stand("getDataBaseDir");
    if (specifier === "node:path") return next(specifier, context);
    process.stderr.write("THE PROBE ENDS: the original imports a module that has no double\n");
    process.exit(70);
  },
});
const original = await import(`/path/to/polybius-dev/ref/ZCodium-build/packages${TAIL}`);

const PATH = "/invented/model-io.jsonl";
const run = async (next) => {
  calls = [];
  script = next;
  try {
    const tail = await original.readTrajectoryFileTail(PATH);
    return {
      bytesRead: tail.bytesRead,
      truncated: tail.truncated,
      units: tail.text.length,
      sha256: createHash("sha256").update(tail.text, "utf8").digest("hex"),
    };
  } catch (error) {
    return { error: error.code ?? error.name };
  }
};
const steps = () => {
  const reads = calls.filter(([name]) => name === "read");
  return {
    order: calls.map(([name]) => name).filter((name, at, all) => name !== all[at - 1]).join(" "),
    reads: reads.length,
    firstRead: reads[0]?.slice(1) ?? null,
  };
};

// THE DOUBLES ARE PROVEN FIRST.
{
  const got = await run({ size: 3 });
  const seen = JSON.stringify(calls);
  if (seen !== JSON.stringify([["open", PATH, "r"], ["stat"], ["read", 0, 3, 0], ["close"]])) throw new Error("the double of the file does not hold");
  if (got.units !== 3) throw new Error("the double gives no bytes");
  const dirs = original.resolveModelIODirs();
  if (dirs.length !== 4 || !dirs[0].startsWith(home) || !dirs[2].startsWith(base)) throw new Error("the doubles of the directories do not hold");
}

const rows = [{ kind: "meta", node: process.version, limit: LIMIT, note: "open, homedir and getDataBaseDir are doubles: no file was opened for a row" }];

const roots = [
  ["/invented/home", "/invented/base"],
  ["/invented/home", "/invented/home"],
  ["/invented/home", "/invented/home/"],
  ["/invented/home/", "/invented/home"],
  ["/invented/home", "/invented/x/../home"],
  ["/invented//home", "/invented/./home"],
  ["/invented/home", ""],
  ["/invented/home", "relative/base"],
  ["/invented/home", "../base"],
  ["/", "/"],
  ["/invented/home", "/invented/with blank"],
  ["/invented/home", "/invented/\u00e9"],
  ["/invented/home", "/invented/Home"],
];
for (const [nextHome, nextBase] of small ? roots.slice(0, 1) : roots) {
  home = nextHome;
  base = nextBase;
  rows.push({ kind: "dirs", home, base, dirs: original.resolveModelIODirs().map((dir) => dir.replaceAll(".zcodium", "@ROOT@")) });
}

const letters = (count) => "b".repeat(count);
const segments = [
  "session-1", "", "-", "---", "_", "a b", "--a b/c__d--", ".", "..", "../x", "/", "a/b", "a\\b", "a.b", "a--b", "a - b",
  "\u00e9", "a\u00e9b", "\ud834\udd1e", "a\ud834\udd1eb", "\u212a", "a\nb", "a\u0000b", " a ", "A-Z_09",
  "3f2b8c1e-0000-4000-8000-0123456789ab", letters(79), letters(80), letters(81), letters(200),
  `---${letters(80)}`, `///${letters(90)}---`, `${letters(79)}/c`, `${letters(79)}--c`, `${letters(78)}/${letters(5)}`, `${letters(80)}---`,
  `${"\u00e9".repeat(100)}x`, "a:b*c?d",
];
for (const value of small ? segments.slice(0, 1) : segments) {
  rows.push({ kind: "segment", value, segment: original.sanitizeSessionSegment(value) });
}

const NL = "0a";
const EURO = "e282ac";
const tails = [
  ["plain", { size: 3 }],
  ["empty", { size: 0 }],
  ["one line", { size: 4, put: [[3, NL]] }],
  ["three lines", { size: 12, put: [[3, NL], [7, NL], [11, NL]] }],
  ["a mark of order in front", { size: 6, put: [[0, "efbbbf"]] }],
  ["a byte that no text has", { size: 5, put: [[2, "ff"]] }],
  ["a sign cut at the end", { size: 5, put: [[3, "e282"]] }],
  ["half a pair", { size: 6, put: [[1, "eda080"]] }],
  ["a longer form", { size: 5, put: [[1, "c080"]] }],
  ["a sign of four bytes", { size: 6, put: [[1, "f09d849e"]] }],
  ["a sign broken by a line break", { size: 6, put: [[1, "e282"], [3, NL]] }],
  ["zero bytes and a return", { size: 6, put: [[1, "00"], [2, "0d0a"]] }],
  ["pieces of three", { size: 10, piece: 3, put: [[4, EURO]] }],
  ["pieces of one", { size: 5, piece: 1, put: [[1, EURO]] }],
  ["holds less than it says", { size: 10, holds: 4 }],
  ["holds nothing", { size: 10, holds: 0 }],
  ["holds more than it says", { size: 4, holds: 10 }],
  ["at the limit", { size: LIMIT, put: [[5, NL]] }],
  ["one above, a break in the window", { size: LIMIT + 1, put: [[0, NL], [100, NL]] }],
  ["one above, the break in front alone", { size: LIMIT + 1, put: [[0, NL]] }],
  ["one above, the window begins with a break", { size: LIMIT + 1, put: [[1, NL], [9, NL]] }],
  ["one above, no break", { size: LIMIT + 1 }],
  ["one above, the break last", { size: LIMIT + 1, put: [[LIMIT, NL]] }],
  ["begins inside a sign, then a break", { size: LIMIT + 1, put: [[0, EURO], [3, NL], [20, EURO]] }],
  ["begins inside a sign, a break later", { size: LIMIT + 2, put: [[0, EURO], [50, NL]] }],
  ["begins inside a sign, no break", { size: LIMIT + 1, put: [[0, EURO]] }],
  ["above, in pieces", { size: LIMIT + 4096, piece: 1000003, put: [[4100, NL], [2000006, EURO], [LIMIT, "ff"]] }],
  ["above, the break behind a piece", { size: LIMIT + 10, piece: 1048576, put: [[1048586, NL]] }],
  ["above, holds less, a break", { size: LIMIT + 10, holds: 40, put: [[20, NL]] }],
  ["above, holds less, no break", { size: LIMIT + 10, holds: 40 }],
  ["above, ends in front of the window", { size: LIMIT + 10, holds: 5 }],
];
for (const [name, recipe] of small ? tails.slice(0, 1) : tails) {
  const answer = await run(recipe);
  rows.push({ kind: "tail", name, ...recipe, answer, ...steps() });
}

const failures = [
  ["open", { fails: "open", code: "ENOENT", size: 3 }],
  ["open", { fails: "open", code: "EACCES", size: 3 }],
  ["stat", { fails: "stat", code: "EIO", size: 3 }],
  ["the first read", { fails: "read", at: 1, code: "EISDIR", size: 3 }],
  ["a later read", { fails: "read", at: 2, code: "EIO", size: 9, piece: 4 }],
  ["close", { fails: "close", code: "EIO", size: 3 }],
];
for (const [name, recipe] of small ? failures.slice(0, 1) : failures) {
  const answer = await run(recipe);
  rows.push({ kind: "failure", name, ...recipe, answer, ...steps() });
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const text = `${rows.map(ascii).join("\n")}\n`;
if (/1TB|\/home\/|\/media\/|\.zcodium/i.test(text.replace(/\/invented\/home/gi, ""))) throw new Error("a row names a place of this machine or the original's root");
if (small) {
  process.stdout.write(text);
} else {
  writeFileSync(new URL("./model_trajectory_tail_probe.out", import.meta.url), text, { flag: "wx" });
  const counts = {};
  for (const { kind } of rows) counts[kind] = (counts[kind] ?? 0) + 1;
  process.stdout.write(`${rows.length} rows ${JSON.stringify(counts)}\n`);
}
