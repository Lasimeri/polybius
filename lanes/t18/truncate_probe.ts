// Lane t18 run 30, part (e1): how the original's terminal library cuts a text with `truncate` that
// is wider than its box: `height: 1`, `wrapMode: "none"`, as every row of the sidebar has it.
//   cut   the width of the text's box, the text, the row painted (its end without blanks)
// Writes lanes/t18/truncate_probe.out (fields parted by tabs, non-ASCII as \u escapes), read by the
// tests of crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/truncate_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { TextRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const texts = [
  "abcdefghijklmnop", "abcdefghijklmno", "abcdefg", "abcd", "abc", "a", "one two three four", "/w/some/path/to/a/file.rs",
  // Two columns each, alone and mixed with letters: a cut can fall into the middle of one.
  "\u4e16\u754c\u4e16\u754c\u4e16\u754c\u4e16\u754c", "a\u4e16b\u754cc\u4e16d\u754ce\u4e16f", "abcdefg\u4e16\u754c\u4e16\u754c",
];
for (const text of texts) for (let width = 1; width <= 18; width++) {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width: 20, height: 2 });
  renderer.root.add(new TextRenderable(renderer, { content: text, width, height: 1, flexShrink: 0, truncate: true, wrapMode: "none" }));
  await renderOnce();
  await renderOnce();
  lines.push(ascii(`${width}\u0000${text}\u0000${captureCharFrame().split("\n")[0].trimEnd()}`).replaceAll("\\u0000", "\t"));
  renderer.destroy();
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/truncate_probe.out`, `${lines.join("\n")}\n`);
console.log(`truncate_probe: ${lines.length} lines`);
process.exit(0);
