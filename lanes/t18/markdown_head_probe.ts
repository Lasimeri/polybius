// Lane t18 run 37, stage (a): a table without a row under its head in an agent's message, by what
// stands behind it. The original shows its source by a code element; how many of the line breaks behind
// the delimiter row belong to it decides what the parser sees and how many rows it takes.
//   pane   `ContentPane` with the message, as in markdown_frames_probe.ts: stages "settled" (the
//          worker's answers held back) and "answered"; `given` = [kind, what the element was given]
//          for each block
// Writes lanes/t18/markdown_head_probe.out, read by the tests of crates/zc-tui/src/app_markdown.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_head_probe.ts [OUT]
import "./home_guard.ts";
import { TreeSitterClient } from "./highlighter.ts";
import { React } from "./react_probe.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { act } = React as Any;
const { out, write } = record("markdown_head_probe");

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

const head = "| a | b |\n|---|---|";
const texts: [string, string][] = [
  ["no break", head],
  ["one break", `${head}\n`],
  ["two breaks", `${head}\n\n`],
  ["three breaks", `${head}\n\n\n`],
  ["a text behind", `${head}\n\nAfter`],
  ["a text behind three breaks", `${head}\n\n\nAfter`],
  ["a heading behind", `Before\n\n${head}\n# After`],
  ["a rule behind", `Before\n${head}\n\n---\n`],
];
for (const [key, value] of texts) for (const width of [40, 12]) {
  const messages = [{ role: "agent", content: "", parts: [{ type: "text", text: value }] }];
  for (const [host, given, element] of hosts(messages, width)) {
    if (host !== "pane") continue;
    let blocks: Any[] = [];
    let left = -1;
    const stages = await stagesOf(() => { closeGate(); return element(); }, width, 16, { colors: true, steps: [
      { name: "answered", run: async () => { await act(async () => { open(); }); return true; } },
      { name: "read", run: async (view: Any) => {
        left = held;
        blocks = elements(view.renderer.root).flatMap((one) => one._blockStates.map(({ token, renderable }: Any) => [token.type, renderable.content]));
        return false;
      } },
    ] });
    if (left !== 0) throw new Error(`${key}: ${left} questions without an answer`);
    out(host, { key, ...given, width, height: 16, given: blocks, stages });
  }
}
write();
process.exit(0);
