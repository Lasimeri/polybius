// Lane t18 run 37: what the original's terminal library leaves of a blank of a text without a
// background of its own: its attributes (an underlined blank between two words of a link) and its
// colour, over nothing, over a letter, and over a blank that was painted before.
//   blank   the background of the box (or -); the text under (or -) and its attributes; the attributes
//           of the text "a b c" over it; the five cells painted, each as letter, colour, background,
//           attributes, parted by commas (colours as red green blue alpha)
// Attributes: 1 bold, 4 italic, 8 underlined, 128 struck.
// Writes lanes/t18/blank_attributes_probe.out (fields parted by tabs), read by the tests of
// crates/zc-term/src/paint.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/blank_attributes_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
const place = { position: "absolute", top: 0, left: 0, wrapMode: "none" };
const grounds: [string, number][] = [["-", 0], ["uu", 0], ["uu", 8], ["    ", 8]];
for (const background of ["-", "#101418"]) for (const [under, underAttributes] of grounds) for (const attributes of [0, 1, 4, 8, 128, 9]) {
  const { renderer, renderOnce, captureSpans } = await createTestRenderer({ width: 5, height: 1 });
  const box = new BoxRenderable(renderer, { width: "100%", height: "100%", ...(background === "-" ? {} : { backgroundColor: background }) });
  if (under !== "-") box.add(new TextRenderable(renderer, { ...place, content: under, fg: "#a1b2c3", attributes: underAttributes }));
  box.add(new TextRenderable(renderer, { ...place, content: "a b c", fg: "#ffd080", attributes }));
  renderer.root.add(box);
  await renderOnce();
  await renderOnce();
  const cells: string[] = [];
  for (const span of captureSpans().lines[0].spans) for (const letter of span.text) {
    cells.push([letter, span.fg.toInts().join(" "), span.bg.toInts().join(" "), span.attributes].join(","));
  }
  lines.push(["blank", background, under, underAttributes, attributes, ...cells].join("\t"));
  renderer.destroy();
}
writeFileSync(`${process.cwd()}/lanes/t18/blank_attributes_probe.out`, `${lines.join("\n")}\n`);
console.log(`blank_attributes_probe: ${lines.length} lines, not ASCII ${lines.filter((line) => /[^\x20-\x7e\t]/.test(line)).length}`);
process.exit(0);
