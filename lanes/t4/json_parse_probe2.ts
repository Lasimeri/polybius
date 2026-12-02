// Lane t4, part 2: more JSON.parse error texts of this engine (bun/JSC), for the lexer tokens
// json_parse_probe.ts did not reach (JSONP punctuation, identifiers, exponents, deep nesting,
// characters outside the BMP). No file is read or written except the printout.
// Printout: lanes/t4/scratch/jsonp-out/<stamp>-2.txt; stdout: the count and the printout path.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/json_parse_probe2.ts
import { appendFileSync, mkdirSync } from "node:fs";
import { scratch } from "./guard.ts";

const stamp = `${Date.now()}`;
const outDir = `${scratch}/jsonp-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}-2.txt`;
const ascii = (s: string) =>
  [...s].map((c) => (c.codePointAt(0)! > 0x7e || c.codePointAt(0)! < 0x20 ? `\\u{${c.codePointAt(0)!.toString(16)}}` : c)).join("");
const deep = (n: number) => `${"[".repeat(n)}${"]".repeat(n)}`;
const cases: string[] = [
  "(", ")", "=", ";", "$a", "_a", "a1", "[1e]", "[1.e5]", "[-]", "1.5e", "[01]", "{\"a\"=1}",
  "[1;]", "{\"a\":1;}", "[(]", "{\"a\":)}", String.fromCodePoint(0x1f600), "[\"a\"," + String.fromCodePoint(0x1f600) + "]",
  "[1E+5,2e-3,-0.0e-0]", "1.5e+", "[1e5.5]", "[.]", "{.}", "{\"a\":.5}", "-.5", "[--1]", "[1-]",
  "[\"\\u0041\\u004a\"]", "[\"\\ud83d\\ude00\"]", "[\"\\b\\f\\n\\r\\t\\/\\\\\\\"\"]", "[\"\\'\"]",
  "[\"\\a\"]", "\"\\u", "\"\\u00", "\"\\u00e", "\"\\u00e9", "\"\\u00e9\"", "[\"\\u00e9", "nul",
  "n", "t", "f", "true", "false", "null", "[true,false,null]", "{\"\":1}", "\"\u007f\"",
  "{\"a\":1}\n", "[1]\t", "{\"a\":{\"b\":{\"c\":[1,{\"d\":2,}]}}}", "[1,{]", "[1,{\"a\"]",
  deep(5000), deep(200000), `${"[".repeat(200000)}`,
];
let lines = 0;
cases.forEach((text, index) => {
  lines += 1;
  let result: string;
  try {
    const v = JSON.parse(text);
    const s = JSON.stringify(v);
    result = `OK ${s.length > 60 ? `${s.slice(0, 60)}...(${s.length})` : s}`;
  } catch (error) {
    result = `${(error as Error).name}: ${(error as Error).message}`;
  }
  const label = text.length > 40 ? `${text.slice(0, 20)}...(${text.length})` : text;
  appendFileSync(outFile, `E${index}\t${ascii(label)}\t${ascii(result)}\n`);
});
console.log(`E ${cases.length}\tlines ${lines}\tprintout\tlanes/t4/scratch/jsonp-out/${stamp}-2.txt`);
