// Lane t18 run 29, item 1: the panels over the input box, each alone in a column over the whole
// screen, drawn by the original's own test renderer.
//   tree    the element trees of components_probe.out and components2_probe.out (label effortPanel,
//           mentionPanel, modelPanel, modePanel, slashPanel, loginPanel), given back to the
//           renderer: the label, the numbers of the cases with this tree and width, the size, the rows
//   panel   QueuedInputPanel, ApprovalPanel (with QuestionPanel) and SelectionPanel: the name, the
//           case, the size, the rows
// The screen is four columns wider than the content (12 at least; 80 without a width) and three
// rows higher than the box.
// Writes lanes/t18/panel_frames_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of the panels in crates/zc-tui/src.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/panel_frames_probe.ts [OUT]
import "./home_guard.ts";
import { readFileSync, writeFileSync } from "node:fs";
import { React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { QueuedInputPanel } = await import(`${TUI}/src/app-queued-inputs.tsx`);
const { ApprovalPanel } = await import(`${TUI}/src/app-approval-panel.tsx`);
const { SelectionPanel } = await import(`${TUI}/src/app-selection-panel.tsx`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);

const draw = async (element: Any, width: number, height: number): Promise<string[]> => {
  const screen = React.createElement("box", { style: { flexDirection: "column", height: "100%", width: "100%" } }, element);
  let view: Any;
  await act(async () => { view = await testRender(screen, { width, height }); await view.renderOnce(); });
  await act(async () => { await view.renderOnce(); });
  const rows = view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, height);
  await act(async () => { view.renderer.destroy(); });
  return rows;
};
const columns = (contentWidth: Any) => (typeof contentWidth === "number" ? Math.max(12, Math.floor(contentWidth)) : 80) + 4;

// ---- tree ----
const element = (node: Any): Any => (typeof node === "string" ? node : React.createElement(node[0], node[1], ...node[2].map(element)));
const recorded = ["components_probe.out", "components2_probe.out"].flatMap((name) => readFileSync(`${import.meta.dir}/${name}`, "utf8").split("\n"));
for (const label of ["effortPanel", "mentionPanel", "modelPanel", "modePanel", "slashPanel", "loginPanel"]) {
  const cases = recorded.filter((line) => line.startsWith(`${label}\t`)).map((line) => JSON.parse(line.slice(label.length + 1)));
  const groups = new Map<string, Any>();
  cases.forEach((one, at) => {
    if (one.tree.length === 0) return;
    const width = columns(one.contentWidth);
    const key = `${width} ${JSON.stringify(one.tree)}`;
    if (!groups.has(key)) groups.set(key, { label, at: [], width, height: one.tree[0][1].style.height + 3, tree: one.tree[0] });
    groups.get(key).at.push(at);
  });
  for (const { tree, ...group } of groups.values()) out("tree", { ...group, rows: await draw(element(tree), group.width, group.height) });
}

// ---- panel ----
const panel = async (name: string, component: Any, props: Any, contentWidth: number | undefined, height: number) => {
  const width = columns(contentWidth);
  out("panel", { name, props, contentWidth: contentWidth ?? null, width, height, rows: await draw(React.createElement(component, { ...props, contentWidth }), width, height) });
};
const words = "one two three four five six seven eight nine ten";
const long = "a-text-without-any-place-to-break-it-in-forty-columns-or-less";
for (const contentWidth of [undefined, 40, 12, 5]) {
  for (const texts of [["Next"], [words, long], ["a", "b", "c"], ["a", "", words, "d", "e"]]) {
    const inputs = texts.map((text, index) => ({ id: `q${index}`, text }));
    await panel("queue", QueuedInputPanel, { inputs }, contentWidth, 10);
  }
}

const request = (toolName: string, input: Any, rules: Any[] | undefined, more: Any = {}) => ({
  requestId: "r", sessionId: "s", turnId: "u", traceId: "t", toolCallId: "call_1", toolName, input, mode: "build", ruleId: "r", reason: "Tool has side effects", riskLevel: "medium",
  requestedAt: "1970-01-01T00:00:00.000Z", ...(rules ? { suggestedPermissionUpdates: [{ type: "addRules", behavior: "allow", rules }] } : {}), ...more,
});
const requests = [
  request("Bash", { command: "git status" }, [{ toolName: "Bash", ruleContent: "git status:*" }]),
  request("Bash", { command: `echo ${words} ${long}` }, [{ toolName: "Bash", ruleContent: `echo ${words} ${long}` }]),
  request("Write", { file_path: "/w/a.txt", content: "x" }, undefined, { reason: `${words} ${words}` }),
];
for (const contentWidth of [undefined, 40, 14]) {
  for (const [index, one] of requests.entries()) {
    await panel("approval", ApprovalPanel, { approval: { request: one, selectedDecision: ["allow_once", "allow_project", "deny"][index] } }, contentWidth, 34);
  }
}

const questions = [
  { question: "Which database should we use?", header: "Database", multiSelect: false, options: [{ label: "SQLite", description: "One file, no server" }, { label: "Postgres", description: "A server" }] },
  { question: "Which features do you want?", header: "Features", multiSelect: true, options: [{ label: "Search", description: "Full text" }, { label: "Export", description: "CSV files" }, { label: "Import", description: words }] },
];
const asked = { annotations: {}, answers: {}, currentQuestionIndex: 0, editingOther: false, input: { questions }, multiSelections: {}, otherBuffer: "", otherText: {}, reviewing: false, selectedOptionIndex: 0 };
const states = [
  asked,
  { ...asked, currentQuestionIndex: 1, selectedOptionIndex: 1, multiSelections: { [questions[1]!.question]: ["Search", "Other"] }, otherText: { [questions[1]!.question]: "Audit log" } },
  { ...asked, editingOther: true, otherBuffer: "typed" },
  { ...asked, reviewing: true, answers: { [questions[0]!.question]: "SQLite" } },
  { ...asked, currentQuestionIndex: 2 },
];
for (const contentWidth of [undefined, 40, 20]) {
  for (const questionState of states) await panel("question", ApprovalPanel, { approval: { questionState, request: requests[0], selectedDecision: "deny" } }, contentWidth, 13);
}

const item = (id: string, more: Any = {}) => ({ command: `/${id}`, id, primary: id, ...more });
const list = { emptyMessage: "No session was found.", filter: "", items: [] as Any[], prompt: "Choose one.", selectedIndex: 0, title: "Pick" };
const items = [
  item("alpha", { secondary: "first", meta: "root" }), item("beta", { disabledReason: "not here" }), item("gamma", { secondary: words, meta: "2026" }),
  item("delta"), item(long, { secondary: "last" }), item("zeta"), item("eta"),
];
const selections = [
  list,
  { ...list, items: items.slice(0, 1) },
  { ...list, items, selectedIndex: 2 },
  { ...list, items, selectedIndex: 6, filterable: false, help: "Enter takes it" },
  { ...list, items, filter: "ta", help: `Type to filter, ${words}` },
  { ...list, items, input: { command: "/key", itemId: "alpha", primary: "The key", secondary: words, help: "Enter saves", placeholder: "paste it", value: "" } },
  { ...list, items, input: { command: "/key", itemId: "alpha", primary: "The key", mask: true, value: "secret" } },
  { ...list, items, input: { command: "/key", itemId: "alpha", primary: "The name", value: `${words} ${long}` } },
  { ...list, items, pending: { command: "/go", itemId: "alpha", primary: "Waiting", secondary: `${words} ${words}`, help: "Esc cancels" } },
  { ...list, items, pending: { command: "/go", itemId: "alpha", primary: "Waiting" } },
];
for (const contentWidth of [undefined, 40, 14]) {
  for (const selection of selections) await panel("selection", SelectionPanel, { selection }, contentWidth, 14);
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/panel_frames_probe.out`, `${lines.join("\n")}\n`);
console.log(`panel_frames_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
