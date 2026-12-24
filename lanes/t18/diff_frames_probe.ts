// Lane t18 run 33, part (b1): app-shiki-diff-view.tsx of the original inside a tool call, drawn by the
// original's own renderer, over the scripted colour library of scripted_shiki.ts.
//   pane       `ContentPane` with the messages
//   subagent   `SubagentView` with the messages as the transcript of a running child
//   tree       the element trees of components2_probe.out (label toolPartView) that hold a diff view,
//              given back to the renderer: the numbers of the cases with this tree and width
//   script     one `ContentPane` whose messages change: for each stage its messages and how many
//              patches the library was asked for up to then
// The stages of the first three: "settled", before the library answers, and "answered". Every stage has its
// colours; `fresh` as in transcript_frames.ts.
// Writes lanes/t18/diff_frames_probe.out.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/diff_frames_probe.ts [OUT]
import "./home_guard.ts";
import { closeGate, openGate, patchesAsked } from "./scripted_shiki.ts";
import { readFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
import type { Step } from "./transcript_frames.ts";
// Not a plain import: that would run beside scripted_shiki.ts, and the original would load the real library.
const { hosts, record, stagesOf } = await import("./transcript_frames.ts");
type Any = any;
const { act } = React as Any;
const { ShikiDiffView } = await import(`${TUI}/src/app-shiki-diff-view.tsx`);
const { ContentPane } = await import(`${TUI}/src/app-transcript-components.tsx`);
const { out, write } = record("diff_frames_probe");

const answered: Step = { name: "answered", run: async () => { await act(async () => { openGate(); }); return true; } };
/** An element whose library has not been asked yet. */
const gated = (element: () => Any) => () => { closeGate(); return element(); };

const words = "one two three four five six seven eight nine ten";
const long = "a-text-without-any-place-to-break-it-in-forty-columns-or-less";
const change = [{ oldStart: 9, oldLines: 4, newStart: 9, newLines: 5, lines: [" fn a() {", "-  let b = 1;", "-  let c = 2;", "+  let b = 3;", "+  let c = 4;", "+  let d = 5;", " }", "", "no prefix"] }];
const hunks = [
  { oldStart: 1, oldLines: 1, newStart: 1, newLines: 0, lines: ["-gone"] },
  { oldStart: 9998, oldLines: 2, newStart: 9997, newLines: 3, lines: ["+", " a", "+--x", "-++y", " b", "-", "+z"] },
];
const wide = [{
  oldStart: 98, oldLines: 9, newStart: 98, newLines: 9,
  lines: [
    ` // ${words} ${words}`, `-let old = "${words}"; // ${long} ${long}`, `+let new = "${words}, ${words}";`, `+${long}${long}`,
    " \tone\ttab", "-\tgone\t", ...Array.from({ length: 12 }, (_, i) => `${" -+"[i % 3]}line ${i} of the patch`),
  ],
}];
const call = (structuredPatch: Any[], more: Any = {}, result: Any = {}) => ({
  type: "tool", toolCallId: "c1", toolName: "Edit", status: "completed", title: "Edit a.rs", detailLines: [], ...more,
  resultDisplay: { filePath: "a.rs", lines: [], structuredPatch, ...result },
});
const text = (value: string) => ({ type: "text", text: value });
const agent = (...parts: Any[]) => ({ role: "agent", content: "", parts });
const ask = { role: "user", content: "Change it" };
const states: [string, Any[]][] = [
  ["change", [ask, agent(text("Before it"), call(change), text("After it"))]],
  ["hunks, cut", [ask, agent(call(hunks, { detailLines: ["replace_all: true"], output: "done", error: "It broke" }, { title: "a.rs", truncated: true }))]],
  ["wide, cut", [ask, agent(call(wide, {}, { truncated: true }), text("After it"))]],
  ["no language", [ask, agent(call(hunks.slice(1), {}, { filePath: "a.unknown" }))]],
  ["two calls", [ask, agent(call(change), call(hunks, { toolCallId: "c2", title: "Edit b.rs" }, { filePath: "b.rs" }))]],
];
for (const [key, messages] of states) for (const [width, height] of [[160, 40], [122, 40], [121, 40], [120, 40], [40, 60], [20, 60], [121, 12], [40, 12]] as const) {
  for (const [label, given, element] of hosts(messages, width)) {
    const stages = await stagesOf(gated(element), width, height, { colors: true, steps: [answered] });
    if ((patchesAsked() === 0) !== (key === "no language")) throw new Error(`${key}: the scripted library was asked for ${patchesAsked()} patches`);
    out(label, { key, ...given, width, height, stages });
  }
}

const element = (node: Any): Any => (typeof node === "string" ? node : React.createElement(node[0] === "ShikiDiffView" ? ShikiDiffView : node[0], node[1], ...node[2].map(element)));
const recorded = readFileSync(`${import.meta.dir}/components2_probe.out`, "utf8").split("\n").filter((line) => line.startsWith("toolPartView\t"));
const groups = new Map<string, Any>();
recorded.map((line) => JSON.parse(line.slice(line.indexOf("\t") + 1))).forEach(({ terminalWidth, tree }, at) => {
  if (!JSON.stringify(tree).includes("ShikiDiffView")) return;
  const width = terminalWidth ?? 100;
  const key = `${width} ${JSON.stringify(tree)}`;
  if (!groups.has(key)) groups.set(key, { at: [], width, height: 30, tree });
  groups.get(key).at.push(at);
});
for (const { tree, ...group } of groups.values()) out("tree", { ...group, stages: await stagesOf(gated(() => element(tree[0])), group.width, group.height, { colors: true, steps: [answered] }) });

// ---- script: whose colours are kept when the messages change ----
const copyOf = (value: Any) => JSON.parse(JSON.stringify(value));
const first = [ask, agent(call(change))];
const scripts: [string, Any[][]][] = [
  ["a message after it", [first, [...first, agent(text("More"))]]],
  ["a message before it", [first, [{ role: "user", content: "Early" }, ...first]]],
  ["a part before it", [first, [ask, agent(text("Before it"), ...first[1]!.parts)]]],
  ["equal messages", [first, copyOf(first)]],
  ["another patch, and back", [first, [ask, agent(call(hunks))], first]],
  ["another file", [first, [ask, agent(call(change, {}, { filePath: "b.unknown" }))]]],
  ["another call in its place", [first, [ask, agent(call(change, { toolCallId: "c9", title: "Edit z.rs" }))]]],
];
for (const [key, all] of scripts) {
  let asks: number[] = [];
  let show: (messages: Any[]) => void = () => {};
  const Holder = () => {
    const [messages, set] = React.useState(all[0]);
    show = set as Any;
    const { props } = hosts(messages as Any[], 60)[0]![2]();
    return React.createElement(ContentPane, props);
  };
  const started = () => { closeGate(); asks = []; return React.createElement(Holder); };
  // The gate stays open after the first answer, and the original keeps its answers by language and
  // text: `asked` counts the patches that were new to it, not the views that asked.
  const steps = [answered, ...all.slice(1).map((messages, at): Step => ({
    name: `change ${at + 1}`,
    run: async () => { asks.push(patchesAsked()); await act(async () => { show(messages); }); return true; },
  }))];
  const stages = await stagesOf(started, 60, 24, { colors: true, steps });
  asks.push(patchesAsked());
  out("script", { key, width: 60, height: 24, messages: all, asked: asks, stages });
}

write();
process.exit(0);
