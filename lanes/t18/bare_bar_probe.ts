// Lane t18 run 31: the bar of a scroll box that has no arrows, as the original's terminal library
// paints it: boxes of a fixed height over a list of lines, scrolled to several places.
//   fields (parted by tabs): the box's height, the number of lines in it, the rows hidden above it,
//   every row painted (parted by ;, escaped UTF-16 above U+007E)
// The screen is 8 columns wide and one row higher than the box.
// Writes lanes/t18/bare_bar_probe.out, read by the tests of crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/bare_bar_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable, ScrollBoxRenderable } = await import(`${root}/index.js`);
const ascii = (value: string) => value.replace(/[^\x20-\x7e]/g, (one) => `\\u${one.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines: string[] = [];
for (const high of [1, 2, 3, 4, 5, 6, 8, 11]) for (const count of new Set([high, high + 1, high + 3, high * 2, high * 3 + 1, 40])) {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width: 8, height: high + 1 });
  const top = new BoxRenderable(renderer, { width: "100%", height: "100%", flexDirection: "column" });
  const box = new ScrollBoxRenderable(renderer, { height: high, scrollX: false, contentOptions: { flexDirection: "column" } });
  for (let i = 0; i < count; i++) box.add(new TextRenderable(renderer, { content: `l${i}`, height: 1 }));
  top.add(box);
  renderer.root.add(top);
  // The bar appears after the first paint and takes a column then.
  const settle = async () => { for (let i = 0; i < 4; i++) await renderOnce(); };
  await settle();
  // The thumb's length hangs on what the box showed before it was settled. The slider's own setter
  // is given the viewport once more, now that the content has its height: without a past.
  box.verticalScrollBar.slider.viewPortSize = high;
  const most = count - high;
  for (const offset of new Set([0, 1, Math.floor(most / 2), most - 1, most].filter((one) => one >= 0 && one <= most))) {
    box.scrollTo(offset);
    await settle();
    const rows = captureCharFrame().split("\n").slice(0, high + 1).map((row: string) => ascii(row.trimEnd()));
    lines.push([high, count, offset, rows.join(";")].join("\t"));
  }
  renderer.destroy();
}
writeFileSync(`${process.cwd()}/lanes/t18/bare_bar_probe.out`, `${lines.join("\n")}\n`);
console.log(`bare_bar_probe: ${lines.length} lines, ${lines.filter((line) => /\\u25(88|80|84)/.test(line)).length} with a thumb`);
process.exit(0);
