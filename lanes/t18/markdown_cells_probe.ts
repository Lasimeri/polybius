// Lane t18 run 37, stage (b): what the cells of a Markdown table hold in an agent's message. The cells do
// not come from the worker: the original draws them from the lexer's own inline tokens.
//   pane   `ContentPane` with the message, as in markdown_frames_probe.ts: stages "settled" (the
//          worker's answers held back) and "answered"; `text` = the source; `tables` = for each table with
//          rows its cells, each a list of [text, colour, attributes]
// The first texts put one piece of source into a cell of the head and into one under it, the others
// are whole tables of different shapes.
// Writes lanes/t18/markdown_cells_probe.out, read by the tests of crates/zc-term/src/markdown_spans.rs and
// crates/zc-tui/src/app_markdown.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_cells_probe.ts [OUT]
import "./home_guard.ts";
import { TreeSitterClient } from "./highlighter.ts";
import { React } from "./react_probe.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { act } = React as Any;
const { out, write } = record("markdown_cells_probe");

let held = 0;
let open: () => void = () => {};
let gate: Promise<void> = Promise.resolve();
const ask = TreeSitterClient.prototype.highlightOnce;
TreeSitterClient.prototype.highlightOnce = async function (content: string, filetype: string) {
  held += 1;
  try {
    const answer = await ask.call(this, content, filetype);
    await gate;
    return answer;
  } finally {
    held -= 1;
  }
};
const closeGate = () => { gate = new Promise((done) => { open = done; }); };
const elements = (node: Any): Any[] => (node._blockStates ? [node] : node.getChildren().flatMap(elements));

const site = "https://example.com";
const pieces = [
  "plain words", "a *b* c", "a **b** c", "***both***", "*a **b** c*", "**a *b* c**", "_a_ __b__ a_b_c", "a*b*c",
  "~~a~~ ~b~", "~~**a** b~~", "~~~a~~~", "`a` b", "`` a`b ``", "` a `", "`a \\| b`", "*`a`*", "**`a` b**",
  `[p](${site})`, `[p](${site} "T")`, "[p]()", "[](x)", `[**p** q](${site})`, `[\`p\` q](${site})`, `*[p](${site})*`, `[p](<a b>)`,
  `<${site}>`, "<a@example.com>", `${site}/a?b=c&d`, "www.example.com.", "a@example.com", `(${site}/a)`,
  `![alt](${site}/i.png)`, "![](x.png)", `[![alt](i.png)](${site})`, "![a *b*](x.png)",
  "[ref]", "[t][ref]", "[ref][]", "[none]", "[t][none]", "![ref]",
  "\\*a\\* \\_b\\_ \\\\ \\a", "a \\| b", "a\\", "&lt;a&gt; &amp; &copy; &#65; x&nbsp;y",
  "a<br>b <b>c</b>", "<!-- c --> d", "a < b > c", "**a", "*a **b*", "a ` b", "[p", "[p](x", "~~a",
  "", "a  b", "a\tb", "1. a", "# a", "- a", "\u4e16 *\u4e16\u754c* a", "\\", "a \"b\" 'c' -- ...",
];
const shapes: [string, string][] = [
  ["no outer lines", "a | b\n--|--\n1 | 2"],
  ["one column", "| a |\n|---|\n| 1 |\n| 2 |"],
  ["one column without an end", "| a\n|---\n| 1"],
  ["tight", "|a|b|\n|-|-|\n|1|2|"],
  ["indented", "  | a | b |\n  |---|---|\n  | 1 | 2 |"],
  ["blank cells", "| | b |\n|---|---|\n| | |\n|||"],
  ["too few and too many", "| a | b |\n|---|---|\n| 1 |\n| 1 | 2 | 3 |"],
  ["escaped line at the end", "| a | b |\n|---|---|\n| 1 | 2 \\|"],
  ["lines in code", "| a | b |\n|---|---|\n| `1 | 2` | 3 |"],
  ["a list behind", "| a | b |\n|---|---|\n| 1 | 2 |\n- x"],
  ["a heading behind", "| a | b |\n|---|---|\n| 1 | 2 |\n# x"],
  ["a quote behind", "| a | b |\n|---|---|\n| 1 | 2 |\n> x"],
  ["code behind", "| a | b |\n|---|---|\n| 1 | 2 |\n```\nx\n```"],
  ["HTML behind", "| a | b |\n|---|---|\n| 1 | 2 |\n<div>x</div>"],
  ["a number behind", "| a | b |\n|---|---|\n| 1 | 2 |\n2. x"],
  ["two tables", "| a |\n|---|\n| 1 |\n\n| b |\n|---|\n| 2 |"],
  ["blanks at the ends", "| a | b |  \n|---|---|  \n| 1 | 2 |  "],
  ["wide delimiters", "| a | b |\n| :-------- | --------: |\n| 1 | 2 |"],
  ["carriage returns", "| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n"],
];
const texts: [string, string][] = [
  ...pieces.map((piece): [string, string] => [`piece ${piece}`, `${piece.includes("ref") ? `[ref]: ${site}/r "T"\n\n` : ""}| ${piece} | b |\n|---|---|\n| ${piece} | 2 |`]),
  ...shapes,
];
for (const [key, value] of texts) {
  const messages = [{ role: "agent", content: "", parts: [{ type: "text", text: value }] }];
  for (const [host, given, element] of hosts(messages, 70)) {
    if (host !== "pane") continue;
    let tables: Any[] = [];
    let left = -1;
    const stages = await stagesOf(() => { closeGate(); return element(); }, 70, 20, { colors: true, steps: [
      { name: "answered", run: async () => { await act(async () => { open(); }); return true; } },
      { name: "read", run: async (view: Any) => {
        left = held;
        tables = elements(view.renderer.root).flatMap((one) => one._blockStates.filter((state: Any) => state.tableContentCache)
          .map((state: Any) => state.tableContentCache.content.map((row: Any[]) => row.map((cell) => cell.map((chunk: Any) => [chunk.text, chunk.fg?.toInts(), chunk.attributes])))));
        return false;
      } },
    ] });
    if (left !== 0) throw new Error(`${key}: ${left} questions without an answer`);
    out(host, { key, ...given, width: 70, height: 20, text: value, tables, stages });
  }
}
write();
process.exit(0);
