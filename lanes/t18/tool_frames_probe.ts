// Lane t18 run 33, part (a): app-tool-components.tsx of the original without a diff view, drawn by the
// original's own renderer.
//   pane       `ContentPane` with the messages
//   subagent   `SubagentView` with the messages as the transcript of a running child
//   tree       the element trees of components2_probe.out (label toolPartView) that hold no diff view,
//              given back to the renderer: the numbers of the cases with this tree and width
// Each line of a host: the state's key, the messages, the size, the stages (one). At one width and in
// every tree the colours stand beside the rows; `fresh` as in transcript_frames.ts.
// Writes lanes/t18/tool_frames_probe.out, read by the tests of crates/zc-tui/src/app_tool_components.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/tool_frames_probe.ts [OUT]
import "./home_guard.ts";
import { readFileSync } from "node:fs";
import { React } from "./react_probe.ts";
import { draw, hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { out, write } = record("tool_frames_probe");

const words = "one two three four five six seven eight nine ten";
const long = "a-text-without-any-place-to-break-it-in-forty-columns-or-less";
const call = (more: Any = {}) => ({ type: "tool", toolCallId: "c1", toolName: "Edit", status: "completed", detailLines: [], ...more });
const text = (value: string) => ({ type: "text", text: value });
const thought = { type: "thought", contentCharCount: words.length, status: "thought", text: words };
const agent = (...parts: Any[]) => ({ role: "agent", content: "", parts });
const ask = { role: "user", content: "Find the words" };
const shown = [
  { text: "@@ -1 +1 @@", tone: "meta" }, { text: `-gone ${words}`, tone: "deletion" }, { text: "+here", tone: "addition" },
  { text: "+", tone: "addition" }, { text: ` same ${long}`, tone: "context" }, { text: "", tone: "context" }, { text: `+${long}`, tone: "addition" },
];
const output = Array.from({ length: 10 }, (_, i) => (i === 1 ? "" : `line ${i} of an output, ${words}`)).join("\r\n");
const states: [string, Any[]][] = [
  ["titled", [agent(call({ title: "Read src/main.rs" }))]],
  ["empty title", [ask, agent(call({ title: "" }), text("After it"))]],
  ...["pending", "running", "completed", "failed"].map((status): [string, Any[]] => [`untitled ${status}`, [ask, agent(call({ status }))]]),
  ["details", [ask, agent(call({ title: `Edit ${words}`, detailLines: ["replace_all: true", `old: ${words}`, long, ""] }))]],
  ["output", [ask, agent(text("Before it"), call({ title: "Bash", output }))]],
  ["short output", [ask, agent(call({ title: "Bash", output: " one\n\ttwo\n" }), text("After it"))]],
  ["empty output", [ask, agent(call({ title: "Bash", output: "", error: "" }), text("After it"))]],
  ["error", [ask, agent(call({ title: "Bash", status: "failed", output: "one", error: `It broke: ${words}\nand ${long}` }))]],
  ["result", [ask, agent(call({ title: "Edit", resultDisplay: { title: `src/${words}`, lines: shown } }), text("After it"))]],
  ["result without title", [ask, agent(call({ title: "Edit", detailLines: ["limit: 3"], resultDisplay: { title: "", lines: shown.slice(0, 3), structuredPatch: [], truncated: true }, output: "done", error: "It broke" }))]],
  ["between", [ask, agent(text("Before it"), call({ title: "Read a.rs", detailLines: ["limit: 3"] }), text(words))]],
  ["two", [ask, agent(call({ title: "Read a.rs" }), call({ toolCallId: "c2", title: "Read b.rs", output: "two" }), text("After it"))]],
  ["beside a thought", [ask, agent(call({ title: "Read a.rs" }), thought, call({ toolCallId: "c2", title: "Read b.rs" }))]],
  ["user", [{ role: "user", content: "", parts: [text("Mine"), call({ title: "Read a.rs" })] }, agent(text("Answer"))]],
  ["system", [{ role: "system", content: "", parts: [call({ title: "Read a.rs" }), text("Note")] }]],
];
for (const [key, messages] of states) for (const [width, height] of [[94, 40], [40, 60], [20, 60], [9, 60], [94, 12], [40, 12], [20, 12]] as const) {
  for (const [label, given, element] of hosts(messages, width)) {
    const stages = await stagesOf(element, width, height, { colors: width === 40 && height === 60 });
    // The content fits without the scroll bar, and with it (a column less) it does not: the bar stays
    // as it was. `shrunk` holds the rows of a screen that was twice as high before, without a bar.
    const shrunk = key === "details" && width === 9 ? { shrunk: (await draw(element(), width, height, { startHeight: 2 * height }))[0].rows } : {};
    out(label, { key, ...given, width, height, stages, ...shrunk });
  }
}

const element = (node: Any): Any => (typeof node === "string" ? node : React.createElement(node[0], node[1], ...node[2].map(element)));
const groups = new Map<string, Any>();
const recorded = readFileSync(`${import.meta.dir}/components2_probe.out`, "utf8").split("\n").filter((line) => line.startsWith("toolPartView\t"));
recorded.map((line) => JSON.parse(line.slice(line.indexOf("\t") + 1))).forEach(({ terminalWidth, tree }, at) => {
  if (JSON.stringify(tree).includes("ShikiDiffView")) return;
  const width = terminalWidth ?? 100;
  const key = `${width} ${JSON.stringify(tree)}`;
  if (!groups.has(key)) groups.set(key, { at: [], width, height: 30, tree });
  groups.get(key).at.push(at);
});
for (const { tree, ...group } of groups.values()) out("tree", { ...group, stages: await stagesOf(() => element(tree[0]), group.width, group.height, { colors: true }) });

write();
process.exit(0);
