// Lane t18 run 30, part (d): the original's terminal library and `flexShrink: 0` on a node without a
// size of its own: it does not grow and gives up nothing when space is short.
//   layout   as in box_layout_probe.ts: the screen's size, a tree, and x, y, width and height of
//            every node on the screen, the parent before its children
// The notation of a tree is that of box_layout_probe.ts, with `shrink=0`, which stands only on nodes
// without w, h and grow.
// Writes lanes/t18/flex_none_probe.out (fields parted by tabs, lists by ;), read by the tests of
// crates/zc-term/src/layout.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/flex_none_probe.ts [OUT]
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const root = `${TUI}/../../../../node_modules/@mbears/opentui-core`;
const { createTestRenderer } = await import(`${root}/testing.js`);
const { BoxRenderable, TextRenderable } = await import(`${root}/index.js`);
const lines: string[] = [];
const kept = (value: Any) => Object.fromEntries(Object.entries(value).filter(([, one]) => one !== undefined));
/** `col pad=1 { text t=aa_bb shrink=0 }`: blanks of a text as _. */
const plain = ({ k, c, ...more }: Any): string => [k, ...Object.entries(kept(more)).map(([name, value]) => `${name}=${String(value).replaceAll(" ", "_")}`), ...(c?.length ? ["{", ...c.map(plain), "}"] : [])].join(" ");

const build = (renderer: Any, node: Any, all: Any[]): Any => {
  const sizes = { width: node.w, height: node.h, flexGrow: node.grow, flexShrink: node.shrink, minWidth: node.minW, minHeight: node.minH };
  const made = node.k === "text"
    ? new TextRenderable(renderer, kept({ ...sizes, content: node.t, wrapMode: "word" }))
    : new BoxRenderable(renderer, kept({ ...sizes, flexDirection: node.k === "row" ? "row" : "column", padding: node.pad, gap: node.gap }));
  all.push(made);
  for (const child of node.c ?? []) made.add(build(renderer, child, all));
  return made;
};
const draw = async (w: number, h: number, tree: Any) => {
  const { renderer, renderOnce } = await createTestRenderer({ width: w, height: h });
  const all: Any[] = [];
  const top = build(renderer, tree, all);
  top.width = "100%"; top.height = "100%";
  renderer.root.add(top);
  await renderOnce();
  lines.push(`layout\t${w} ${h}\t${plain(tree)}\t${all.map((one) => [one.x, one.y, one.width, one.height].join(" ")).join(";")}`);
  renderer.destroy();
};

const text = (t: string, more: Any = {}) => ({ k: "text", t, ...more });
const col = (c: Any[], more: Any = {}) => ({ k: "col", ...more, c });
const row = (c: Any[], more: Any = {}) => ({ k: "row", ...more, c });
const keeps = { shrink: 0 };
// The notice over a pane, and sections over a footer, on screens from high to too low.
for (const h of [12, 8, 6, 4, 3]) {
  await draw(12, h, col([text("back", { h: 1 }), text("one two three four", keeps), col([text("a"), text("b")], { grow: 1, minH: 4 })]));
  await draw(12, h, col([text("back", { h: 1 }), text("one two three four"), col([text("a"), text("b")], { grow: 1, minH: 4 })]));
  await draw(12, h, col([col([text("a"), text("b")], keeps), col([text("c d e f g h i"), text("d")], keeps), col([], { grow: 1 }), row([text("x", keeps), text("y")], keeps)], { pad: 1 }));
}
for (const w of [20, 10, 6]) await draw(w, 4, row([text("aaa bbb ccc", keeps), text("ddd eee fff"), text("ggg", keeps)]));

// Trees of a fixed sequence (a linear congruence, no clock and no Math.random).
let seed = 30;
const next = (bound: number) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % bound; };
const words = ["a", "bb", "ccc", "dddd", "eeeee"];
const sizes = (): Any => {
  if (next(2) === 0) return { shrink: 0, ...(next(6) === 0 ? { minH: next(4) } : {}) };
  return [{ h: 1 + next(4) }, { w: 3 + next(8) }, { grow: 1 }, {}, {}][next(5)];
};
const grown = (depth: number): Any => {
  if (depth === 0 || next(4) === 0) return text(Array.from({ length: 1 + next(5) }, () => words[next(words.length)]).join(" "), sizes());
  const more = { ...sizes(), ...(next(5) === 0 ? { pad: 1 } : {}), ...(next(6) === 0 ? { gap: 1 } : {}) };
  // A box is never smaller than its padding.
  if (more.pad && more.h < 3) delete more.h;
  return (next(3) === 0 ? row : col)(Array.from({ length: 1 + next(4) }, () => grown(depth - 1)), more);
};
for (let i = 0; i < 200; i++) {
  const tree = col(Array.from({ length: 2 + next(3) }, () => grown(1 + (i % 2))), next(4) === 0 ? { pad: 1 } : {});
  await draw(8 + next(24), 3 + next(10), tree);
}
writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/flex_none_probe.out`, `${lines.join("\n")}\n`);
console.log(`flex_none_probe: ${lines.length} lines, ${lines.filter((line) => line.includes("shrink=0")).length} with shrink=0`);
process.exit(0);
