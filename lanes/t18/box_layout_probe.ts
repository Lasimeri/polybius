// Lane t18 run 27: where the original's terminal library puts the boxes of a tree.
//   layout   the screen's size, a tree, and x, y, width and height of every node on the screen, the
//            parent before its children, as painted (a node is at least one cell wide and high)
//   paint    the size, a small tree whose parts run over each other, every row painted
// A node of a tree: its kind (col, row, text), then name=value of what is set: t (the text), w, h
// (cells), grow, minW, minH, maxW, maxH, self, pad, border, gap, align, justify; then its children
// in braces.
// Writes lanes/t18/box_layout_probe.out (fields parted by tabs, lists by ;), read by the tests of
// crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/box_layout_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
/** `col pad=1 { text t=aa_bb h=2 }`: blanks of a text as _, a border as border=1. */
const plain = ({ k, c, ...more }: Any): string => [k, ...Object.entries(more).filter(([, value]) => value !== undefined).map(([name, value]) => `${name}=${name === "border" ? 1 : String(value).replaceAll(" ", "_")}`), ...(c ? ["{", ...c.map(plain), "}"] : [])].join(" ");
const kept = (value: Any) => Object.fromEntries(Object.entries(value).filter(([, one]) => one !== undefined));

const build = (renderer: Any, node: Any, all: Any[]): Any => {
  const sizes = { width: node.w, height: node.h, flexGrow: node.grow, minWidth: node.minW, minHeight: node.minH, maxWidth: node.maxW, maxHeight: node.maxH };
  if (node.k === "text") {
    const made = new TextRenderable(renderer, kept({ ...sizes, content: node.t, wrapMode: "word", alignSelf: node.self }));
    all.push(made);
    return made;
  }
  const made = new BoxRenderable(renderer, kept({ ...sizes, flexDirection: node.k === "row" ? "row" : "column", padding: node.pad, border: node.border, gap: node.gap, alignItems: node.align, justifyContent: node.justify, alignSelf: node.self }));
  all.push(made);
  for (const child of node.c ?? []) made.add(build(renderer, child, all));
  return made;
};
const draw = async (w: number, h: number, tree: Any, label: string) => {
  const { renderer, renderOnce, captureCharFrame } = await createTestRenderer({ width: w, height: h });
  const all: Any[] = [];
  const top = build(renderer, tree, all);
  top.width = "100%"; top.height = "100%";
  renderer.root.add(top);
  await renderOnce();
  const found = label === "layout" ? all.map((one) => [one.x, one.y, one.width, one.height].join(" ")) : captureCharFrame().split("\n").slice(0, h).map((row: string) => row.trimEnd());
  lines.push(`${label}\t${w} ${h}\t${plain(tree)}\t${found.join(";")}`);
  renderer.destroy();
};

const text = (t: string, more: Any = {}) => ({ k: "text", t, ...more });
const col = (c: Any[], more: Any = {}) => ({ k: "col", c, ...more });
const row = (c: Any[], more: Any = {}) => ({ k: "row", c, ...more });
const three = [text("aa bb cc dd"), text("one two"), text("x")];
const simple: Any[] = [
  [20, 6, col(three)], [6, 6, col(three)], [6, 4, col(three)], [6, 3, col(three)], [6, 2, col(three)], [6, 1, col(three)],
  [6, 9, col(three, { align: "center" })], [6, 9, col(three, { align: "flex-end" })], [6, 9, col(three, { align: "flex-start" })], [7, 9, col(three, { align: "center", justify: "center" })],
  [6, 3, col(three, { justify: "center" })], [6, 3, col(three, { justify: "flex-end" })], [6, 3, col(three, { justify: "space-between" })],
  [12, 5, col(three, { pad: 1 })], [12, 4, col(three, { pad: 1 })], [12, 3, col(three, { pad: 1 })], [12, 2, col(three, { pad: 1 })],
  [12, 5, col([col([text("logo"), text("logo")], { grow: 1, minH: 4 }), text("under")], { pad: 1 })], [12, 5, col([col([text("a")], { h: 3 }), col([text("b")], { h: 3 }), text("c")])],
  [12, 6, col([col([text("a")], { h: 3, border: true }), col([text("b")], { grow: 1, border: true })])], [20, 3, row([text("left"), col([], { grow: 1, minW: 1 }), text("right")])],
  [8, 3, row([text("left"), col([], { grow: 1, minW: 1 }), text("right")])], [20, 3, row([text("aaa bbb"), text("ccc ddd eee"), text("f")])], [9, 4, row(three)], [30, 3, row([col([text("a")], { grow: 1 }), col([text("b")], { grow: 2 })])],
];
for (const [w, h, tree] of simple) await draw(w, h, tree, "layout");
for (const [w, h, tree] of simple) if (!JSON.stringify(tree).includes("border")) await draw(w, h, tree, "paint");
await draw(10, 2, col([text("abcdefghij", { h: 1 }), text("a b", { h: 1 })]), "paint");
await draw(10, 1, col([text("abcdefghij"), text("x y z")]), "paint");

// Trees of a fixed sequence (a linear congruence, no clock and no Math.random).
let seed = 27;
const next = (bound: number) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % bound; };
const one = <T>(list: T[]) => list[next(list.length)];
const words = ["a", "bb", "ccc", "dddd", "eeeee", "ffffffff"];
const sizes = (): Any => ({
  ...(next(5) === 0 ? { h: 1 + next(5) } : {}), ...(next(6) === 0 ? { w: 1 + next(12) } : {}), ...(next(5) === 0 ? { grow: 1 + next(2) } : {}),
  ...(next(8) === 0 ? { minH: next(4) } : {}), ...(next(8) === 0 ? { minW: next(6) } : {}), ...(next(10) === 0 ? { maxH: 1 + next(4) } : {}), ...(next(10) === 0 ? { maxW: 2 + next(9) } : {}),
  ...(next(8) === 0 ? { self: one(["flex-start", "center", "flex-end", "stretch"]) } : {}),
});
/** Takes out what contradicts itself: a limit against a size or the other limit, a box smaller than
 * its padding and frame, and free space for a node whose two sizes are fixed. */
const sound = (node: Any): Any => {
  const edges = (node.pad ? 2 : 0) + (node.border ? 2 : 0);
  for (const [size, min, max] of [["w", "minW", "maxW"], ["h", "minH", "maxH"]]) {
    if (node[size] < edges) delete node[size];
    if (node[max] < Math.max(edges, node[min] ?? 0)) delete node[max];
    if (node[size] !== undefined && (node[size] < node[min] || node[size] > node[max])) { delete node[min]; delete node[max]; }
  }
  if (node.w !== undefined && node.h !== undefined) delete node.grow;
  return node;
};
const grown = (depth: number): Any => {
  if (depth === 0 || next(3) === 0) return sound(text(Array.from({ length: 1 + next(5) }, () => one(words)).join(" "), sizes()));
  return sound({
    k: next(3) === 0 ? "row" : "col", ...sizes(), ...(next(4) === 0 ? { pad: 1 } : {}), ...(next(5) === 0 ? { border: true } : {}), ...(next(6) === 0 ? { gap: 1 } : {}),
    ...(next(3) === 0 ? { align: one(["center", "flex-end", "flex-start"]) } : {}), ...(next(3) === 0 ? { justify: one(["center", "flex-end", "space-between"]) } : {}),
    c: Array.from({ length: next(5) }, () => grown(depth - 1)),
  });
};
for (let i = 0; i < 400; i++) {
  const tree = { ...grown(1 + (i % 3)), w: undefined, h: undefined, grow: undefined, minW: undefined, minH: undefined, maxW: undefined, maxH: undefined, self: undefined };
  await draw(4 + next(36), 2 + next(18), tree.k === "text" ? col([tree]) : JSON.parse(JSON.stringify(tree)), "layout");
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/box_layout_probe.out`, `${lines.join("\n")}\n`);
console.log(`box_layout_probe: ${lines.length} lines`);
process.exit(0);
