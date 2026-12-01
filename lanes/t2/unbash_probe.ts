// Differential table for the unbash port (crates/zc-libs/src/bash): the original's parse() for
// every input of the case block in crates/zc-libs/src/bash/parser.rs (the Rust test reads the
// same block), each in four variants. Prints the row count and the combined digest the Rust
// test pins; --rows prints "index<TAB>digest<TAB>input" per row; --show N prints row N's tree.
//
// Line escapes of the case block: "\\" is one backslash, "\n" a line feed, "\t" a tab, "\r" a
// carriage return, "\e{HEX}" the code point HEX; any other backslash is kept as it is.
// Digest: FNV-1a 32 over the UTF-16 code units of the JSON text, 8 hex digits; the combined
// digest is FNV-1a 32 over the concatenated row digests.
// --random switches to the seeded random rows (fragments of UNBASH_FRAGMENTS, same file).
// Run: ./x js lanes/t2/unbash_probe.ts [--random] [--rows | --show N]
import { readFileSync } from "node:fs";
const U = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/node_modules/unbash/dist";
const { parse } = await import(`${U}/parser.js`);
const RUST = "/path/to/polybius-dev/Rust-Port/crates/zc-libs/src/bash/parser.rs";

// A lone surrogate (left by the original's slice(..., pos - 1) of an unterminated construct
// that ends in an astral character) cannot live in a Rust string: the port has U+FFFD there.
const fc = String.fromCharCode;
const HI = `[${fc(0xd800)}-${fc(0xdbff)}]`;
const LO = `[${fc(0xdc00)}-${fc(0xdfff)}]`;
const LONE = new RegExp(`${HI}(?!${LO})|(?<!${HI})${LO}`, "g");

function replacer(this: unknown, _key: string, value: unknown): unknown {
  if (typeof value === "string") return value.replace(LONE, fc(0xfffd));
  if (value && typeof value === "object") {
    const v = value as Record<string, unknown>;
    if (v.type === "ArithmeticCommand" && !Object.prototype.hasOwnProperty.call(v, "expression")) {
      return { type: v.type, pos: v.pos, end: v.end, body: v.body, expression: v.expression };
    }
    if (v.type === "ArithmeticFor" && !Object.prototype.hasOwnProperty.call(v, "initialize")) {
      return { type: v.type, pos: v.pos, end: v.end, body: v.body, initialize: v.initialize, test: v.test, update: v.update };
    }
  }
  return value;
}

export function decodeLine(line: string): string {
  let out = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === "\\" && i + 1 < line.length) {
      const n = line[i + 1];
      if (n === "\\") { out += "\\"; i++; continue; }
      if (n === "n") { out += "\n"; i++; continue; }
      if (n === "t") { out += "\t"; i++; continue; }
      if (n === "r") { out += "\r"; i++; continue; }
      if (n === "s") { out += " "; i++; continue; }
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
  const rows: string[] = [];
  for (const c of block("UNBASH_CASES")) {
    rows.push(c);
    rows.push("echo $(" + c + ")");
    rows.push("f() {\n" + c + "\n} 2>&1");
    rows.push("cat <<E\n" + c + "\nE");
  }
  return rows;
}

// Seeded random rows: 1 to 16 fragments of UNBASH_FRAGMENTS each, chosen by xorshift32.
export function randomInputs(count: number): string[] {
  const frags = block("UNBASH_FRAGMENTS");
  let s = 0x9e3779b9;
  const rnd = () => {
    s = (s ^ (s << 13)) >>> 0;
    s = (s ^ (s >>> 17)) >>> 0;
    s = (s ^ (s << 5)) >>> 0;
    return s;
  };
  const rows: string[] = [];
  for (let i = 0; i < count; i++) {
    const n = 1 + (rnd() % 16);
    let row = "";
    for (let j = 0; j < n; j++) row += frags[rnd() % frags.length];
    rows.push(row);
  }
  return rows;
}

function fnv(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}
const hex = (n: number) => n.toString(16).padStart(8, "0");

// --random takes an optional row count (default 4000, the count the Rust test pins).
const randomAt = process.argv.indexOf("--random");
const randomCount = randomAt >= 0 && /^\d+$/.test(process.argv[randomAt + 1] ?? "") ? Number(process.argv[randomAt + 1]) : 4000;
const rows = randomAt >= 0 ? randomInputs(randomCount) : inputs();
const showAt = process.argv.indexOf("--show");
if (showAt >= 0) {
  const n = Number(process.argv[showAt + 1]);
  console.log(JSON.stringify(rows[n]));
  console.log(JSON.stringify(parse(rows[n]), replacer));
} else {
  let all = "";
  for (let i = 0; i < rows.length; i++) {
    // A row on which the original throws (stack overflow) gets the digest "throws!!".
    let d = "throws!!";
    try {
      d = hex(fnv(JSON.stringify(parse(rows[i]), replacer)));
    } catch (error) {
      if (process.argv.includes("--throws")) console.log(`THROWS ${i} ${JSON.stringify(rows[i])} ${String(error)}`);
    }
    all += d;
    if (process.argv.includes("--rows")) console.log(`${i}\t${d}\t${JSON.stringify(rows[i])}`);
  }
  console.log(`rows ${rows.length} combined ${hex(fnv(all))}`);
}
