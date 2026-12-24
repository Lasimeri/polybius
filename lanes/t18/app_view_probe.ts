// Lane t18 run 23, item 2: app-view.tsx of the original, `AppView` and `ComposerInputArea`.
//   appView   the element tree: the components of other files by name with what they are given
//             (lists and states by their ids), the two components of this file expanded
//   shellMouse     a click on the shell: the calls, with and without an editor, read only or not
//   openSubagent   a subagent opened from the sidebar, docked or as an overlay
//   composerInput  what the box's two callbacks reach, read only or not
//   frame     the same view under the original's test renderer: the screen, then the calls that a
//             typed "z", Enter and a click into the transcript cause
// Writes lanes/t18/app_view_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read by
// the tests of crates/zc-tui/src/app_view.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/app_view_probe.ts [OUT]
// With OUT the record is written there instead, to be compared first (compare_records.ts).
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { writeFileSync } from "node:fs";
import { Host, React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { AppView } = await import(`${TUI}/src/app-view.tsx`);
const { createSelectionState } = await import(`${TUI}/src/app-selection-state.ts`);
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);

const properties = { inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false }, outputFormat: { supportsText: true } };
const models = ["m1", "m2"].map((modelId) => ({ ref: { providerId: "local", modelId }, label: modelId.toUpperCase(), properties }));
const efforts = [{ id: "low", label: "Low" }, { id: "high", label: "High" }];
const modes = [{ id: "plan", label: "Plan", description: "d" }, { id: "yolo", label: "Yolo", description: "d" }];
const slash = [["help", "Help"], ["model", "Model"]].map(([name, summary]) => ({ name, summary, usage: `/${name}` }));
const card = { runId: "run-1", status: "running", nodesSettled: 1, nodesTotal: 3, usage: { spentTokens: 0 }, actors: [], logTail: [] };
const layouts: Any = {
  hidden: { overlay: false, reservedWidth: 0, visible: false, wide: false },
  docked: { overlay: false, reservedWidth: 42, visible: true, wide: true },
  overlay: { overlay: true, reservedWidth: 0, visible: true, wide: false },
};
const child = { childSessionId: "sess_child", subagentType: "Explore", title: "Look around", status: "running" };
const approval = (requestId: string) => ({
  request: { requestId, sessionId: "s", turnId: "u", traceId: "t", toolCallId: "call_1", toolName: "Bash", input: { command: "echo one" }, mode: "build", ruleId: "r", reason: "Tool has side effects", riskLevel: "medium", requestedAt: new Date(0) },
  resolve() {}, selectedDecision: "allow_once",
});

/** The props of one case; every callback is a row of `trace`. */
const props = (one: Any, trace: Any[]): Any => {
  const say = (name: string) => (value: Any) => { trace.push(value === undefined ? [name] : [name, value]); };
  const subagents = one.subagents || one.readOnly
    ? { directory: { revision: 1, childSessionIds: [], running: [child], ended: { total: 0, items: [] } }, selected: one.readOnly ? child : undefined, loading: one.readOnly === true, back: say("back"), open: (item: Any) => say("open")(item.childSessionId), loadMore() {}, onEvent() {} }
    : undefined;
  return {
    ...(subagents ? { subagents } : {}), ...(one.noToggle ? {} : { toggleSidebar: () => { trace.push(["toggleSidebar"]); return true; } }),
    approvalQueue: (one.approvals ?? []).map(approval), busy: one.busy === true, contextUsage: { contextUsed: 10, contextWindow: 100 }, copy: getZCodeCopy("en-US").tui,
    copyCurrentSelection: () => { trace.push(["copy"]); return false; }, draft: one.draft ?? "", editorRef: { current: null },
    effortOptions: efforts, modelOptions: models, modeOptions: modes, slashCommands: slash,
    ...(one.effort === undefined ? {} : { effortSelection: { selectedIndex: one.effort } }), ...(one.model === undefined ? {} : { modelSelection: { selectedIndex: one.model } }),
    ...(one.mode === undefined ? {} : { modeSelection: { selectedIndex: one.mode } }), ...(one.slash === undefined ? {} : { slashSelection: { selectedIndex: one.slash } }),
    ...(one.mention ? { fileMention: { endOffset: 2, token: one.mention, triggerIndex: 0, items: [{ kind: "file", path: "src/a.rs" }], loading: false, selectedIndex: 0, truncated: false } } : {}),
    inputCursorToEndVersion: one.version ?? 0, lastEvent: "idle", loginRequired: one.login === true, liveModelText: one.live ?? "", mode: "build", model: "local/m1", messages: one.messages ?? [],
    modifiedFiles: [], networkRequests: [], ...(one.queued ? { queuedInputs: one.queued.map((text: string, i: number) => ({ id: `q${i}`, text })) } : {}),
    options: { noColor: one.noColor !== false, stdin: process.stdin, stdout: process.stdout, stderr: process.stderr, submitPrompt: async () => ({ response: "" }), ...(one.mcp ? { listMcpServers: () => new Promise(() => {}) } : {}), ...(one.filled ? { developerMode: true, version: "1.2.3", workspaceDirectory: "/w", workspaceGitBranch: "main" } : {}) },
    ...(one.filled ? { activeTurnId: "t1", cacheStats: { cachedMessages: 1, cacheReadTokens: 5 }, lastError: "It broke", traceId: "trace-1", toggleSidebarSection: () => true } : {}),
    ...(one.selection ? { selection: createSelectionState({ title: "Pick one", prompt: "Which?", emptyMessage: "None.", items: [{ id: "i1", primary: "First", command: "/first", keywords: [] }], ...(one.selection === "none" ? {} : { placement: one.selection }) }) } : {}),
    setDraftValue: say("setDraftValue"), submitValue: say("submitValue"), sidebarLayout: layouts[one.sidebar ?? "hidden"], sidebarSections: { subagents: true, apis: false, mcp: true, modifiedFiles: true, todos: true },
    status: "Ready.", statusDetails: ["one"], thoughtLevel: "high", todos: [], terminalWidth: one.terminalWidth ?? 100,
    ...(one.cards ? { workflowCardsByToolCallId: new Map([["c1", card]]), expandedWorkflowRunIds: new Set(["run-1"]) } : {}),
  };
};

// ---- the element tree ----
const short: Any = {
  approval: (v: Any) => v.request.requestId, selection: (v: Any) => v.title, state: (v: Any) => v.token, controller: (v: Any) => v.selected?.childSessionId ?? null, subagents: (v: Any) => v !== undefined,
  models: (v: Any) => v.map((m: Any) => m.ref.modelId), efforts: (v: Any) => v.map((m: Any) => m.id), modes: (v: Any) => v.map((m: Any) => m.id), commands: (v: Any) => v.map((m: Any) => m.name), inputs: (v: Any) => v.map((m: Any) => m.text),
  workflowCardsByToolCallId: (v: Any) => [...v.keys()], expandedWorkflowRunIds: (v: Any) => [...v],
};
const outline = (node: Any): Any[] => {
  if (node === null || node === undefined || typeof node === "boolean") return [];
  if (Array.isArray(node)) return node.flatMap(outline);
  if (typeof node.type === "function" && node.type.name === "ComposerInputArea") return outline(node.type(node.props));
  if (node.type === React.Fragment) return outline(node.props.children);
  const { children, copy, editorRef: _, sidebar, ...rest } = node.props;
  const shown = Object.fromEntries(Object.entries(rest).filter(([, value]) => typeof value !== "function" && value !== undefined).map(([name, value]) => [name, short[name] ? short[name](value) : value]));
  if (sidebar !== undefined) shown.sidebar = outline(sidebar);
  if (copy !== undefined && copy !== getZCodeCopy("en-US").tui) throw new Error("another copy");
  return [[typeof node.type === "function" ? node.type.name : node.type, shown, outline(children)]];
};
const talk = [{ role: "user", content: "Hi" }, { role: "agent", content: "Hello" }];
const everything = { mention: "sr", model: 1, effort: 0, mode: 1, slash: 1, login: true, queued: ["Next", "Then"] };
const cases: Any[] = [
  { label: "empty" }, { label: "messages", messages: talk }, { label: "live text", messages: talk, live: "Typing" }, { label: "live text alone", live: "Typing" }, { label: "colour", noColor: false },
  { label: "an approval", approvals: ["p1"], messages: talk }, { label: "two approvals", approvals: ["p1", "p2"] }, { label: "an approval before a selection", approvals: ["p1"], selection: "action" }, { label: "an approval before a composer selection", approvals: ["p1"], selection: "composer", ...everything },
  { label: "a selection without a place", selection: "none" }, { label: "an action selection", selection: "action", ...everything }, { label: "a composer selection", selection: "composer" }, { label: "every panel", selection: "composer", ...everything },
  { label: "login", login: true, mcp: true, sidebar: "docked" }, { label: "mention", mention: "sr" }, { label: "model", model: 0 }, { label: "effort", effort: 1 }, { label: "mode", mode: 0 }, { label: "slash", slash: 0, draft: "/" }, { label: "queued", queued: ["Next"] }, { label: "no queue", queued: [] },
  { label: "busy", busy: true, draft: "typed", version: 3 }, { label: "cards", cards: true, messages: talk },
  { label: "docked", sidebar: "docked", messages: talk, live: "Typing", draft: "typed", mcp: true }, { label: "docked and filled", sidebar: "docked", filled: true, subagents: true, busy: true }, { label: "overlay", sidebar: "overlay", terminalWidth: 80 }, { label: "narrow", terminalWidth: 30 },
  { label: "read only", readOnly: true, messages: talk }, { label: "read only, an approval", readOnly: true, approvals: ["p1"] }, { label: "read only, a selection", readOnly: true, selection: "action" }, { label: "read only, a composer selection", readOnly: true, selection: "composer" }, { label: "read only, docked", readOnly: true, sidebar: "docked", terminalWidth: 140 },
];
/** The element of one case; its props are made once, as a new reader would start a new query. */
const element = (one: Any, trace: Any[], given = props(one, trace)): Any => new Host().render(() => AppView(given));
for (const one of cases) out("appView", { case: one, tree: outline(element(one, [])) });

// ---- the callbacks ----
for (const readOnly of [false, true]) for (const editor of [false, true]) {
  const trace: Any[] = [];
  const given = props({ readOnly }, trace);
  if (editor) given.editorRef.current = { focus: () => trace.push(["focus"]) };
  element({ readOnly }, trace, given).props.onMouseUp();
  out("shellMouse", { readOnly, editor, trace });
}
for (const sidebar of ["docked", "overlay"]) for (const noToggle of [false, true]) for (const subagents of [false, true]) {
  const trace: Any[] = [];
  element({ sidebar, noToggle, subagents }, trace).props.sidebar.props.onOpenSubagent(child);
  out("openSubagent", { sidebar, noToggle, subagents, trace });
}
const deep = (node: Any, name: string): Any => {
  for (const one of [node].flat(9)) {
    if (!one || typeof one !== "object") continue;
    if (typeof one.type === "function" && one.type.name === name) return one;
    const inner = typeof one.type === "function" && one.type.name === "ComposerInputArea" ? one.type(one.props) : one.props?.children;
    const found = deep(inner, name);
    if (found) return found;
  }
  return undefined;
};
for (const readOnly of [false, true]) {
  const trace: Any[] = [];
  const box = deep(element({ readOnly }, trace), "InputPane");
  box.props.onInput("typed");
  box.props.onSubmit("sent");
  out("composerInput", { readOnly, trace });
}

// ---- the frames ----
useWebWorker();
const colors: string[] = [];
for (const label of ["messages", "live text", "an approval", "an action selection", "a composer selection", "every panel", "mention", "model", "effort", "mode", "slash", "queued", "docked", "overlay", "read only", "read only, an approval"]) {
  const one = cases.find((entry) => entry.label === label);
  const trace: Any[] = [];
  let view: Any;
  const given = props(one, trace);
  await act(async () => {
    view = await testRender(React.createElement(AppView, given), { height: 60, width: one.terminalWidth ?? 100, kittyKeyboard: true, otherModifiersMode: true });
    await view.renderOnce();
  });
  // At least three paints, and on until the highlighter owed no answer after two paints in a row.
  const settle = async () => {
    for (let i = 0, quiet = 0; i < 3 || quiet < 2; i++) {
      if (i > 600) throw new Error(`${label}: the highlighter does not answer`);
      await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
  };
  await settle();
  // `rows` is the whole screen, `screen` its rows that are not empty.
  const rows = view.captureCharFrame().split("\n").map((row: string) => row.trimEnd()).slice(0, 60);
  // One list per row: the columns, the colour of the text, of the background, the attributes.
  const painted = view.captureSpans().lines.slice(0, 60);
  colors.push(`${label}\t${JSON.stringify(painted.map((line: Any) => line.spans.map((span: Any) => [span.width, span.fg.toInts(), span.bg.toInts(), span.attributes])))}`);
  const screen = rows.filter(Boolean);
  const focused = given.editorRef.current ? given.editorRef.current.focused : null;
  const during = async (run: () => Any) => { trace.length = 0; await act(async () => { await run(); }); await settle(); return [...trace]; };
  const typed = await during(() => view.mockInput.typeText("z"));
  const entered = await during(() => view.mockInput.pressEnter());
  const clicked = await during(() => view.mockMouse.click(5, 5));
  out("frame", { case: one, screen, rows, focused, typed, entered, clicked });
  await act(async () => { view.renderer.destroy(); });
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/app_view_probe.out`,`${lines.join("\n")}\n`);
// The colours of the frames, a record of their own.
writeFileSync(`${process.cwd()}/lanes/t18/app_view_colors.out`, `${colors.join("\n")}\n`);
console.log(`app_view_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
