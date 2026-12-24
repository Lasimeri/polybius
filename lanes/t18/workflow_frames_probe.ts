// Lane t18 run 34, part (b1): app-workflow-card.tsx of the original in the place of a tool call, drawn by
// the original's own renderer.
//   pane       `ContentPane` with the messages, the cards by tool call id and the unfolded runs
//   subagent   `SubagentView` with the same messages; it is given no cards, so the call's own rows stand
//              there: one line for each size and list of messages, not one for each card
//   tree       the element trees of components2_probe.out (label workflowCard) given back to the
//              renderer: the numbers of the cases with this tree and width
//   actors     the rows of components2_probe.out (label actorRows) again, as a card of those actors draws
//              them (the limit of the card is its own, so only the cases without a limit)
// Every screen has one stage with its colours; `fresh` as in transcript_frames.ts.
// Writes lanes/t18/workflow_frames_probe.out.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/workflow_frames_probe.ts [OUT]
import "./home_guard.ts";
import { readFileSync } from "node:fs";
import { React } from "./react_probe.ts";
import { hosts, record, stagesOf } from "./transcript_frames.ts";
type Any = any;
const { out, write } = record("workflow_frames_probe");
const recorded = (label: string): Any[] => readFileSync(`${import.meta.dir}/components2_probe.out`, "utf8").split("\n")
  .filter((line) => line.startsWith(`${label}\t`)).map((line) => JSON.parse(line.slice(line.indexOf("\t") + 1)));

const words = "one two three four five six seven eight nine ten";
const long = "a-text-without-any-place-to-break-it-in-forty-columns-or-less";
const usage = { spentTokens: 12345, nodesUsed: 3 };
const actor = (at: number, status: string, more: Any = {}) => ({ siteId: `site${at}`, ordinal: at, status, ...more });
const crew = ["completed", "running", "waiting", "completed", "running", "waiting", "running", "completed"]
  .map((status, at) => actor(at, status, at % 3 === 0 ? { name: `Actor ${at}` } : {}));
const card = (more: Any = {}) => ({ runId: "run-1", status: "running", nodesSettled: 1, nodesTotal: 3, usage, actors: [], logTail: [], ...more });
const { usage: _, ...withoutUsage } = card();
const cards: [string, Any][] = [
  ["pending", card({ status: "pending", nodesSettled: 0 })],
  ["running", card({ label: "Port the files", actors: crew.slice(0, 3), logTail: ["started", "read two files"] })],
  ["completed", card({ status: "completed", nodesSettled: 3, resultPreview: `All done: ${words} ${words} ${words} ${words} ${words}` })],
  ["errored", card({ status: "errored", logTail: ["started"], error: `It broke: ${words}, ${long}` })],
  ["stopped", card({ status: "stopped" })],
  ...["user", "model", "provider", "interrupted", "superseded"].map((stopReason): [string, Any] => [`stopped, ${stopReason}`, card({ status: "stopped", stopReason })]),
  ["everything, long", card({ label: `Port ${words}`, actors: crew.map((one, at) => at === 1 ? { ...one, name: long } : one), logTail: [long, "", "\ttab", "two\nlines", `wide \u4e16\u754c\u4e16\u754c\u4e16\u754c\u4e16\u754c ${words}`], resultPreview: `${words}\n${words}`, error: "It broke", truncated: true })],
  ["empty texts", card({ label: "", logTail: [""], resultPreview: "", error: "", truncated: false })],
  ["no usage", withoutUsage],
  ["no usage, everything", { ...withoutUsage, label: "Port the files", actors: crew.slice(0, 2), logTail: ["started"], resultPreview: "Done", error: "It broke", truncated: true }],
];
const call = (more: Any = {}) => ({ type: "tool", toolCallId: "c1", toolName: "CreateWorkflow", status: "completed", title: "CreateWorkflow", detailLines: ["name: port"], output: "launched", ...more });
const text = (value: string) => ({ type: "text", text: value });
const agent = (...parts: Any[]) => ({ role: "agent", content: "", parts });
const ask = { role: "user", content: "Start it" };
const between = [ask, agent(text("Before it"), call(), text("After it"))];
const sizes = [[121, 30], [94, 30], [40, 30], [20, 30], [9, 60], [40, 12]] as const;

const show = async (key: string, messages: Any[], byCall: [string, Any][], expanded: string[], width: number, height: number) => {
  const more = { workflowCardsByToolCallId: new Map(byCall), expandedWorkflowRunIds: new Set(expanded) };
  const [label, given, element] = hosts(messages, width, more)[0]!;
  out(label, { key, ...given, cards: Object.fromEntries(byCall), expanded, width, height, stages: await stagesOf(element, width, height, { colors: true }) });
};
for (const [key, one] of cards) for (const [width, height] of sizes) for (const expanded of [[], ["run-1"]]) {
  await show(key, between, [["c1", one]], expanded, width, height);
}
const done = card({ runId: "run-2", status: "completed", nodesSettled: 3, label: "The other" });
const patch = { filePath: "a.rs", lines: [], structuredPatch: [{ oldStart: 1, oldLines: 0, newStart: 1, newLines: 1, lines: ["+one"] }] };
const thought = { type: "thought", contentCharCount: words.length, status: "thought", text: words };
const places: [string, Any[], [string, Any][], string[]][] = [
  ["two cards, one unfolded", [ask, agent(call(), call({ toolCallId: "c2" }))], [["c1", card()], ["c2", done]], ["run-2"]],
  ["beside a call and a thought", [ask, agent(call({ toolCallId: "c0", title: "Read a.rs" }), call(), thought)], [["c1", card()]], ["run-1"]],
  ["in place of a patch", [agent(call({ resultDisplay: patch, error: "Not seen" }))], [["c1", card()]], []],
  ["another call's card", between, [["c9", card()]], ["run-1"]],
];
for (const [key, messages, byCall, expanded] of places) for (const [width, height] of [[94, 30], [40, 30]] as const) await show(key, messages, byCall, expanded, width, height);
for (const [width, height] of sizes) {
  const [label, given, element] = hosts(between, width)[1]!;
  out(label, { key: "no cards", ...given, width, height, stages: await stagesOf(element, width, height, { colors: true }) });
}

const element = (node: Any): Any => (typeof node === "string" ? node : React.createElement(node[0], node[1], ...node[2].map(element)));
const groups = new Map<string, Any>();
recorded("workflowCard").forEach(({ terminalWidth, tree }, at) => {
  const width = terminalWidth ?? 100;
  const key = `${width} ${JSON.stringify(tree)}`;
  if (!groups.has(key)) groups.set(key, { at: [], width, height: 30, tree });
  groups.get(key).at.push(at);
});
for (const { tree, ...group } of groups.values()) out("tree", { ...group, stages: await stagesOf(() => element(tree[0]), group.width, group.height, { colors: true }) });

const oldCrew = recorded("workflowCard").at(-1).card.actors;
for (const [at, { count, limit }] of recorded("actorRows").entries()) {
  if (limit !== null || count === 0) continue;
  const more = { workflowCardsByToolCallId: new Map([["c1", card({ actors: oldCrew.slice(0, count) })]]), expandedWorkflowRunIds: new Set(["run-1"]) };
  const [, , pane] = hosts([agent(call())], 60, more)[0]!;
  out("actors", { at, count, width: 60, height: 20, stages: await stagesOf(pane, 60, 20, { colors: true }) });
}

write();
process.exit(0);
