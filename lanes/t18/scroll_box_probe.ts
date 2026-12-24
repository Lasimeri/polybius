// Lane t18 run 28: where the original's terminal library puts a scroll box and what is in it, and
// what it paints. The scroll box sticks to its end and shows the arrows of its bar, as the
// transcript's does.
//   scroll   the screen's size, a tree, x, y, width and height of every node (the parent before its
//            children; of a scroll box: itself, then its content, then what is in it), the viewport,
//            the bar (- when it is not shown), and every row painted (escaped UTF-16 above U+007E)
//   up       the same tree after scrolling to the top: the bar and the rows
// The notation of a tree is that of box_layout_probe.ts, and of a node besides: a kind scroll, cpad
// (the padding of a scroll box's content), mb (marginBottom), px (paddingLeft and paddingRight).
// Writes lanes/t18/scroll_box_probe.out (fields parted by tabs, lists by ;), read by the tests of
// crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/scroll_box_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable, ScrollBoxRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
const plain = ({ k, c, ...more }: Any): string => [k, ...Object.entries(more).filter(([, value]) => value !== undefined).map(([name, value]) => `${name}=${name === "border" ? 1 : String(value).replaceAll(" ", "_")}`), ...(c ? ["{", ...c.map(plain), "}"] : [])].join(" ");
const kept = (value: Any) => Object.fromEntries(Object.entries(value).filter(([, one]) => one !== undefined));
const ascii = (value: string) => value.replace(/[^\x20-\x7e]/g, (one) => `\\u${one.charCodeAt(0).toString(16).padStart(4, "0")}`);

const build = (renderer: Any, node: Any, all: Any[], boxes: Any[]): Any => {
  const sizes = { width: node.w, height: node.h, flexGrow: node.grow, minHeight: node.minH, marginBottom: node.mb };
  if (node.k === "text") {
    const made = new TextRenderable(renderer, kept({ ...sizes, content: node.t, wrapMode: "word" }));
    all.push(made);
    return made;
  }
  const made = node.k === "scroll"
    ? new ScrollBoxRenderable(renderer, kept({ ...sizes, border: false, stickyScroll: true, stickyStart: "bottom", viewportCulling: true, contentOptions: { flexDirection: "column", padding: node.cpad ?? 0 }, scrollbarOptions: { showArrows: true } }))
    : new BoxRenderable(renderer, kept({ ...sizes, flexDirection: node.k === "row" ? "row" : "column", padding: node.pad, paddingLeft: node.px, paddingRight: node.px, border: node.border }));
  all.push(made);
  if (node.k === "scroll") { all.push(made.content); boxes.push(made); }
  for (const child of node.c ?? []) made.add(build(renderer, child, all, boxes));
  return made;
};
const rect = (one: Any) => [one.x, one.y, one.width, one.height].join(" ");
const draw = async (w: number, h: number, tree: Any) => {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width: w, height: h });
  const all: Any[] = [];
  const boxes: Any[] = [];
  const top = build(renderer, tree, all, boxes);
  top.width = "100%"; top.height = "100%";
  renderer.root.add(top);
  // The bar appears after the first paint and takes a column then.
  const settle = async () => { for (let i = 0; i < 4; i++) await renderOnce(); };
  const rows = () => captureCharFrame().split("\n").slice(0, h).map((row: string) => ascii(row.trimEnd())).join(";");
  await settle();
  const bar = () => boxes[0].verticalScrollBar.visible ? rect(boxes[0].verticalScrollBar) : "-";
  lines.push(["scroll", `${w} ${h}`, plain(tree), all.map(rect).join(";"), rect(boxes[0].viewport), bar(), rows()].join("\t"));
  if (bar() !== "-") {
    boxes[0].scrollTo(0);
    await settle();
    lines.push(["up", `${w} ${h}`, plain(tree), bar(), rows()].join("\t"));
  }
  renderer.destroy();
};

const text = (t: string, more: Any = {}) => ({ k: "text", t, ...more });
const col = (c: Any[], more: Any = {}) => ({ k: "col", c, ...more });
const scroll = (c: Any[], more: Any = {}) => ({ k: "scroll", grow: 1, minH: 8, mb: 1, cpad: 1, ...more, c });
const message = (t: string, more: Any = {}) => col([text(t)], { minH: 2, mb: 1, px: 1, ...more });
const long = "aa bbb cccc ddddd eeeeee fffffff gggggggg";
const list = (count: number) => Array.from({ length: count }, (_, i) => text(`l${i}`));

await draw(20, 14, col([scroll([])]));
await draw(20, 14, col([scroll([text("a")]), text("end")], { pad: 1 }));
await draw(20, 14, col([scroll([message("Hi"), message("Hello")]), col([text("in")], { h: 3, border: true }), text("end", { h: 1 })], { pad: 1 }));
await draw(20, 14, col([scroll([message(long), message(long)]), col([text("in")], { h: 3, border: true }), text("end", { h: 1 })], { pad: 1 }));
for (const count of [5, 6, 7, 8, 9, 12, 20, 60]) await draw(16, 10, col([scroll(list(count), { mb: undefined })]));
for (const height of [8, 9, 10, 11, 12, 13]) await draw(16, height, col([scroll(list(12)), col([text("in")], { h: 3 })]));
for (const width of [3, 4, 6, 10, 41, 42, 43, 44]) await draw(width, 12, col([scroll([text(long)], { mb: undefined })]));

// Trees of a fixed sequence (a linear congruence, no clock and no Math.random).
let seed = 28;
const next = (bound: number) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % bound; };
const words = ["a", "bb", "ccc", "dddd", "eeeee", "ffffffff"];
const said = () => Array.from({ length: 1 + next(9) }, () => words[next(words.length)]).join(" ");
for (let i = 0; i < 160; i++) {
  const inside = Array.from({ length: next(8) }, () => next(3) === 0 ? text(said()) : message(said(), next(3) === 0 ? { pad: 1, px: undefined } : {}));
  const parts: Any[] = [scroll(inside, { minH: next(3) === 0 ? 2 + next(4) : 8, mb: next(3) === 0 ? undefined : 1, cpad: next(3) === 0 ? undefined : 1 })];
  if (next(2) === 0) parts.push(col([text("in")], { h: 3, border: next(2) === 0 ? true : undefined }));
  if (next(2) === 0) parts.push(text("end", { h: 1 }));
  await draw(12 + next(30), 13 + next(14), col(parts, next(2) === 0 ? { pad: 1 } : {}));
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/scroll_box_probe.out`, `${lines.join("\n")}\n`);
const bars = lines.filter((line) => line.startsWith("up")).length;
console.log(`scroll_box_probe: ${lines.length} lines, ${bars} with a bar, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
