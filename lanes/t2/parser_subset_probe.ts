// Differential table for the Bash analysis (bash_command_parser.rs): the original's
// analyzeBashCommand (unbash 4.0.1) for the case block ANALYSIS_CASES of
// crates/zc-core/src/tool/handlers/bash_command_parser.rs (read from that file, so both sides
// use one list) followed by 3000 seeded random rows built from ANALYSIS_FRAGMENTS (xorshift32,
// seed 0x2545f491, 1 to 12 fragments each).
// Prints the row count and the combined digest the Rust test pins: a row digest is FNV-1a 32
// over the UTF-16 units of JSON.stringify(analysis) ("throws!!" when the original throws); the
// combined digest is FNV-1a 32 over the concatenated row digests.
// (Replaces the simple-subset table of 2026-11-26, whose 446 rows were one plain command each.)
// Run: ./x js lanes/t2/parser_subset_probe.ts [--rows | --show N]
import { readFileSync } from "node:fs";
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const { analyzeBashCommand } = await import(`${H}/bash-command-parser.ts`);
const RUST = "/path/to/polybius-dev/Rust-Port/crates/zc-core/src/tool/handlers/bash_command_parser.rs";

function decodeLine(line: string): string {
  let out = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === "\\" && i + 1 < line.length) {
      const n = line[i + 1];
      const simple: Record<string, string> = { "\\": "\\", n: "\n", t: "\t", r: "\r", s: " " };
      if (n in simple) { out += simple[n]; i++; continue; }
      if (n === "e" && line[i + 2] === "{") {
        const close = line.indexOf("}", i + 3);
        out += String.fromCodePoint(parseInt(line.slice(i + 3, close), 16));
        i = close;
        continue;
      }
    }
    out += c;
  }
  return out;
}

function block(name: string): string[] {
  const src = readFileSync(RUST, "utf8");
  const open = `${name}: &str = r##"`;
  const start = src.indexOf(open) + open.length;
  const end = src.indexOf('"##;', start);
  return src.slice(start, end).split("\n").filter((l) => l.length > 0).map(decodeLine);
}

export function inputs(): string[] {
  const rows = block("ANALYSIS_CASES");
  const frags = block("ANALYSIS_FRAGMENTS");
  let s = 0x2545f491;
  const rnd = () => {
    s = (s ^ (s << 13)) >>> 0;
    s = (s ^ (s >>> 17)) >>> 0;
    s = (s ^ (s << 5)) >>> 0;
    return s;
  };
  for (let i = 0; i < 3000; i++) {
    const n = 1 + (rnd() % 12);
    let row = "";
    for (let j = 0; j < n; j++) row += frags[rnd() % frags.length];
    rows.push(row);
  }
  return rows;
}

function fnv(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

const rows = inputs();
const showAt = process.argv.indexOf("--show");
if (showAt >= 0) {
  const n = Number(process.argv[showAt + 1]);
  console.log(JSON.stringify(rows[n]));
  console.log(JSON.stringify(analyzeBashCommand(rows[n])));
} else {
  let all = "";
  for (let i = 0; i < rows.length; i++) {
    let d = "throws!!";
    try {
      d = fnv(JSON.stringify(analyzeBashCommand(rows[i])));
    } catch {
      // the original throws (stack overflow) for this row
    }
    all += d;
    if (process.argv.includes("--rows")) console.log(`${i}\t${d}\t${JSON.stringify(rows[i])}`);
  }
  console.log(`rows ${rows.length} combined ${fnv(all)}`);
}
