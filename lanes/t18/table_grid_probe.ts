// Lane t18 run 37, stage (b): the text table of the original's terminal library alone, with the options
// its Markdown element gives it (a full grid, widths "full" and "proportional", wrapped by words, no
// padding), at widths from 1 on.
//   grid   the screen's width; the cells (rows parted by ;, cells by |); x, y, width and height of the
//          table; the row on which the text under it stands; every row painted (parted by ;)
// Writes lanes/t18/table_grid_probe.out (fields parted by tabs, non-ASCII as \u escapes), read by the
// tests of crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/table_grid_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable, TextTableRenderable, RGBA } = await import(`${root}/index.js`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e\t]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const words = "one two three four five";
const tables = [
  "a", "a;b", "a|b;c|d", "a|b|c;1|2|3;4|5|6", `name|text;x|${words}`, `${words}|b;c|${words} six seven`, "abcdefghijklmnop|b;c|d",
  `a|bb|ccc|dddd;${words}|one|a-long-word-here|z`, "a|b|c|d|e|f|g|h;one two|one two|one two|one two|one two|one two|one two|one two",
  " | ; | ", " |b;a| ", "\u4e16\u754c\u4e16\u754c|a;b|\u4e16\u754c \u4e16", "aaa|bbb|ccc;ddd|eee|fff", "ab|ab|ab|ab|ab", `one, two/three|x-y-z;${words}, ${words}|w`,
];
for (const table of tables) for (const width of [...Array.from({ length: 30 }, (_, at) => at + 1), 40, 41, 47, 60]) {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width, height: 60 });
  const box = new BoxRenderable(renderer, { width: "100%", flexDirection: "column" });
  const content = table.split(";").map((row) => row.split("|").map((cell) => [{ __isChunk: true, text: cell, fg: RGBA.fromHex("#ffffff"), attributes: 0 }]));
  const grid = new TextTableRenderable(renderer, {
    content, width: "100%", columnWidthMode: "full", columnFitter: "proportional", wrapMode: "word", cellPadding: 0,
    columnGap: 0, border: true, outerBorder: true, showBorders: true, borderStyle: "single", borderColor: "#888888",
  });
  const under = new TextRenderable(renderer, { content: "E" });
  box.add(grid);
  box.add(under);
  renderer.root.add(box);
  await renderOnce();
  await renderOnce();
  const rows = captureCharFrame().split("\n").map((row: string) => row.trimEnd()).join("\n").trimEnd().split("\n");
  if (rows.some((row: string) => row.includes(";"))) throw new Error("a row holds the mark between rows");
  lines.push(ascii(["grid", width, table, [grid.x, grid.y, grid.width, grid.height].join(" "), under.y, rows.join(";")].join("\t")));
  renderer.destroy();
}
writeFileSync(`${process.cwd()}/lanes/t18/table_grid_probe.out`, `${lines.join("\n")}\n`);
console.log(`table_grid_probe: ${lines.length} lines`);
process.exit(0);
