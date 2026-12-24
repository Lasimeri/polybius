// Lane t18 run 27: how the original's terminal library wraps a text by words.
//   breakAfter   ranges first-last of code points after which a row may end: the whole basic plane
//                without its control characters
//                (between a and b: a letter of a wide script shows here because the script changes)
//   breakBefore  code points before which a row may end, without a break after them
//   kinds        code points of the scripts, one each; breakBetween: the pairs of them, first-second,
//                between which a row may end
//   wrap         the code points of a text, then for the widths 1 to 14 the widths of its rows in
//                columns, one list per width, parted by ;
// Writes lanes/t18/text_wrap_probe.out (fields parted by tabs, decimal numbers), read by the tests
// of crates/zc-term/src/wrap.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/text_wrap_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { TextRenderable } = await import(`${root}/index.js`);
const { renderer, renderOnce } = await createTestRenderer({ width: 130, height: 200 });
const node: Any = new TextRenderable(renderer, { content: "", wrapMode: "word", width: 10 });
renderer.root.add(node);
const lines: string[] = [];
const info = async (text: string, width: number) => {
  node.content = text;
  node.width = width;
  await renderOnce();
  return node.lineInfo;
};

const after: number[] = [];
const before: number[] = [];
const blocks = [[0x20, 0x7e], [0xa0, 0xd7ff], [0xe000, 0xfffd]];
for (const [first, last] of blocks) for (let code = first; code <= last; code++) {
  const { lineStartCols: starts } = await info(`aaaa${String.fromCodePoint(code)}bbbb`, 7);
  if (starts[1] === 4) before.push(code);
  else if (starts[1] === 5 || starts[1] === 6) after.push(code);
}
const ranges = (codes: number[]) => codes.reduce((all: number[][], code) => { const end = all.at(-1); if (end && end[1] === code - 1) end[1] = code; else all.push([code, code]); return all; }, []);
for (const [label, codes] of [["breakAfter", after], ["breakBefore", before]] as const) lines.push(`${label}\t${ranges(codes).map((range) => range.join("-")).join(" ")}`);

// Between which characters that are no marks a row may end: one that fits x, x and y, not y again.
const kinds = [0x61, 0x37, 0x5f, 0x22, 0xe9, 0x3b1, 0x416, 0x5d0, 0x2026, 0x2502, 0x2588, 0x1100, 0x3042, 0x30a2, 0x3131, 0x31f0, 0x3400, 0x4e2d, 0x5b57, 0xa960, 0xac00, 0xf900, 0xff21, 0xff71, 0xffa1];
const columns = async (text: string) => (await info(text, 100)).lineWidthCols[0];
const changes: string[] = [];
for (const x of kinds) for (const y of kinds) {
  const [a, b] = [x, y].map((code) => String.fromCodePoint(code));
  const [two, more] = [await columns(a + a), await columns(b)];
  if (x !== y && (await info(a + a + b + b + b, two + more)).lineWidthCols[0] === two) changes.push(`${x}-${y}`);
}
lines.push(`kinds\t${kinds.join(" ")}`, `breakBetween\t${changes.join(" ")}`);

const texts = [
  "", " ", "a", "one two three", "one  two   three", "  leading", "trailing   ", "abcdefghijkl", "hi abcdefghijkl", "hi abcdefghijkl mn op", "director y with words/and-one-very-long",
  "/work/a directory with words/and-one", "a-b-c-d-e-f", "a.b,c;d:e!f?g", "(one)[two]{three}", "it-/x --long-option", "Starting ZCode... Ctrl+C to exit", "one\ntwo three\n\nfour", "one two \n three", "a\tb\tcc",
  "\u4e2d\u6587\u5b57\u7b26\u4e2d\u6587", "ab\u4e2d\u6587 cd\u5b57\u7b26ef", "\u4e2d\u6587\u3002\u5b57\u7b26\uff0c\u4e2d", "\u2588\u2588\u2557 \u2588\u2588\u2554\u2550\u255d \u255a\u2550", "e\u0301e\u0301e\u0301 e\u0301e\u0301",
];
// A fixed sequence of texts (a linear congruence, no clock and no Math.random).
let seed = 27;
const next = (bound: number) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % bound; };
const letters = ["a", "b", "c", "d", "e", "f", " ", " ", "-", "/", ".", "\u4e2d"];
for (let i = 0; i < 150; i++) texts.push(Array.from({ length: 4 + next(22) }, () => letters[next(i % 3 === 0 ? letters.length : i % 3 === 1 ? 7 : 10)]).join(""));
for (const text of texts) {
  const rows: number[][] = [];
  for (let width = 1; width <= 14; width++) rows.push([...(await info(text, width)).lineWidthCols]);
  lines.push(`wrap\t${[...text].map((c) => c.codePointAt(0)).join(" ")}\t${rows.map((row) => row.join(" ")).join(";")}`);
}
renderer.destroy();
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/text_wrap_probe.out`, `${lines.join("\n")}\n`);
console.log(`text_wrap_probe: ${lines.length} lines, ${after.length} code points break after, ${before.length} before`);
process.exit(0);
