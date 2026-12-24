// Lane t18 run 38, step b2: two ends of a text in an agent's message. A heading in the last line
// without a line break behind it (as every heading is while it grows), and the lines right behind a
// table, which are rows of it until the original's lexer sees the start of another block.
//   pane   `ContentPane` with the message, as in markdown_head_probe.ts: stages "settled" (the
//          worker's answers held back) and "answered"; `given` = the kind of each block,
//          `asked` = [text, highlights as [start, end, group]] for each question to the worker
// Writes lanes/t18/markdown_tail_probe.out, read by the tests of crates/zc-tui/src/app_markdown.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_tail_probe.ts [OUT]
import "./home_guard.ts";
import { TreeSitterClient } from "./highlighter.ts";
import { React } from "./react_probe.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { act } = React as Any;
const { out, write } = record("markdown_tail_probe");

let asked: Any[] = [];
let held = 0;
let open: () => void = () => {};
let gate: Promise<void> = Promise.resolve();
const ask = TreeSitterClient.prototype.highlightOnce;
TreeSitterClient.prototype.highlightOnce = async function (content: string, filetype: string) {
  held += 1;
  try {
    const answer = await ask.call(this, content, filetype);
    asked.push([content, (answer.highlights ?? []).map((one: Any) => one.slice(0, 3))]);
    await gate;
    return answer;
  } finally {
    held -= 1;
  }
};
const closeGate = () => { gate = new Promise((done) => { open = done; }); };
const elements = (node: Any): Any[] => (node._blockStates ? [node] : node.getChildren().flatMap(elements));

const table = "| a | b |\n|---|---|\n| 1 | 2 |\n";
const texts: string[] = [
  "# x", "## x y", "###### x", "# x *y* `z`", "# x #", "#", "# ", "# x\n", "a\n\n# x", "a\n# x", "# a\n# x",
  "# a\n\nb\n\n## x", "- a\n\n# x", "x\n===", "x\n---",
  `${table}2. x`, `${table}2. x\n| 3 | 4 |\n\nE`, `${table}2) x | y\nz`, `${table}10. x\n# E`, `${table}2. x\n1. y`,
  `${table}|`, `${table}|\n| 3 | 4 |`, `${table} |\n\nE`, `${table}2. x\n- y`, `${table}2. x\n> y`,
  `${table}2. *x* [l]\n\n[l]: http://127.0.0.1/a`, `${table}2. x\n\n2. y`,
];
for (const text of texts) {
  const messages = [{ role: "agent", content: "", parts: [{ type: "text", text }] }];
  for (const [host, given, element] of hosts(messages, 40)) {
    if (host !== "pane") continue;
    let blocks: string[] = [];
    let left = -1;
    asked = [];
    const stages = await stagesOf(() => { closeGate(); return element(); }, 40, 16, { colors: true, steps: [
      { name: "answered", run: async () => { await act(async () => { open(); }); return true; } },
      { name: "read", run: async (view: Any) => {
        left = held;
        blocks = elements(view.renderer.root).flatMap((one) => one._blockStates.map(({ token }: Any) => token.type));
        return false;
      } },
    ] });
    if (left !== 0) throw new Error(`${JSON.stringify(text)}: ${left} questions without an answer`);
    out(host, { key: text, ...given, width: 40, height: 16, given: blocks, asked, stages });
  }
}
write();
process.exit(0);
