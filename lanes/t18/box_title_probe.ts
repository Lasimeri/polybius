// Lane t18 run 29: when the original's terminal library writes a box's title into its border.
//   the box's width and height, the title, the rows of a screen of that size (parted by ;)
// Writes lanes/t18/box_title_probe.out (fields parted by tabs), read by the tests of
// crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/box_title_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
for (const title of ["", "a", "ab", " ab ", "abcdef", " one two ", "\u4e16\u754c"]) {
  for (const width of [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 20]) {
    for (const height of [1, 2, 3]) {
      const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width, height });
      renderer.root.add(new BoxRenderable(renderer, { width: "100%", height: "100%", border: true, title }));
      await renderOnce();
      const rows = captureCharFrame().split("\n").slice(0, height).map((row: string) => row.trimEnd());
      lines.push([width, height, ascii(title), ascii(rows.join(";"))].join("\t"));
      renderer.destroy();
    }
  }
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/box_title_probe.out`, `${lines.join("\n")}\n`);
console.log(`box_title_probe: ${lines.length} lines`);
process.exit(0);
