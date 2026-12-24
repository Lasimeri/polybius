// Lane t18 run 31: a box laid over a whole screen in a colour that lets through what is under it, as
// the original's terminal library places and paints it. Fields parted by tabs:
//   stack   the screen's size; the height of the child (a number or 100%); x, y, width and height of
//           the row, of the column in it (padding 1, at least 24 wide), of the box over the row
//           (absolute, all four edges 0, its child at its right end) and of that child (42 wide,
//           padding 1, opaque, keeps its size); every row painted (parted by ;)
//   shade   the colour of the box over it (red green blue alpha); the colours of the text and of the
//           background under it; the same two after the paint, of a letter and of a blank
// Writes lanes/t18/overlay_probe.out, read by the tests of crates/zc-term/src.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/overlay_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable, RGBA } = await import(`${root}/index.js`);
const lines: string[] = [];
const over = { position: "absolute", top: 0, right: 0, bottom: 0, left: 0, zIndex: 10, alignItems: "flex-end" };
const rect = (one: Any) => [one.x, one.y, one.width, one.height].join(" ");
const ints = (color: Any) => color.toInts().join(" ");

for (const width of [10, 24, 30, 41, 42, 43, 60, 80]) for (const height of [1, 2, 4, 9]) for (const childHeight of ["100%", 3]) {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width, height });
  const row = new BoxRenderable(renderer, { width: "100%", height: "100%", flexDirection: "row", backgroundColor: "#101010" });
  const main = new BoxRenderable(renderer, { flexDirection: "column", flexGrow: 1, height: "100%", minWidth: 24, padding: 1 });
  for (let i = 0; i < 6; i++) main.add(new TextRenderable(renderer, { content: `u${i} ${"under ".repeat(12)}`, height: 1, wrapMode: "none", fg: "#ffffff" }));
  const above = new BoxRenderable(renderer, { ...over, backgroundColor: RGBA.fromInts(0, 0, 0, 70) });
  const child = new BoxRenderable(renderer, { width: 42, height: childHeight, padding: 1, flexDirection: "column", flexShrink: 0, backgroundColor: "#202020" });
  child.add(new TextRenderable(renderer, { content: "side bar", height: 1, fg: "#ffffff" }));
  above.add(child);
  row.add(main);
  row.add(above);
  renderer.root.add(row);
  await renderOnce();
  await renderOnce();
  const rows = captureCharFrame().split("\n").slice(0, height).map((one: string) => one.trimEnd());
  lines.push(["stack", `${width} ${height}`, childHeight, [row, main, above, child].map(rect).join(";"), rows.join(";")].join("\t"));
  renderer.destroy();
}

const shades = [0, 1, 20, 69, 70, 71, 128, 200, 203, 204, 205, 206, 230, 254, 255].map((alpha) => [0, 0, 0, alpha]);
for (const alpha of [30, 70, 180, 240]) shades.push([200, 100, 50, alpha], [255, 255, 255, alpha]);
const under = [["#ffffff", "#000000"], ["#e6e6e6", "#101418"], ["#7f8081", "#fefdfc"], ["#010203", "#335577"], ["#a1b2c3", "#0d0e0f"]];
for (const shade of shades) for (const [fg, bg] of under) {
  const { renderer, renderOnce, captureSpans } = await createTestRenderer({ width: 3, height: 1 });
  const box = new BoxRenderable(renderer, { width: "100%", height: "100%", backgroundColor: bg });
  box.add(new TextRenderable(renderer, { content: "a", fg }));
  box.add(new BoxRenderable(renderer, { ...over, backgroundColor: RGBA.fromInts(...(shade as [number, number, number, number])) }));
  renderer.root.add(box);
  await renderOnce();
  await renderOnce();
  const spans = captureSpans().lines[0].spans;
  const letter = spans.find((span: Any) => span.text.includes("a")) ?? spans[0];
  const blank = spans[spans.length - 1];
  const hex = (value: string) => ints(RGBA.fromHex(value));
  lines.push(["shade", shade.join(" "), hex(fg), hex(bg), JSON.stringify(letter.text), ints(letter.fg), ints(letter.bg), JSON.stringify(blank.text), ints(blank.fg), ints(blank.bg)].join("\t"));
  renderer.destroy();
}
writeFileSync(`${process.cwd()}/lanes/t18/overlay_probe.out`, `${lines.join("\n")}\n`);
console.log(`overlay_probe: ${lines.length} lines, ${lines.filter((line) => line.startsWith("stack")).length} of them stacks, not ASCII ${lines.filter((line) => /[^\x20-\x7e\t]/.test(line)).length}`);
process.exit(0);
