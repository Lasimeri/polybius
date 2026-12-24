// Lane t18 run 20, item 2: rows for the original's components and hooks that had none, first part.
// Every row carries its input, so that the Rust test replays it.
// Writes lanes/t18/components2_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read
// by the tests of crates/zc-tui/src/app_{theme_sync,startup,workflow_controller,
// model_suggestion_panel,mode_suggestion_panel,input_status,input_pane}.rs, and since run 21 by
// those of app_{shiki_highlighter,shiki_diff_view,workflow_card,components,transcript_components,
// keyboard}.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/components2_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { Host, React, TUI, expand } from "./react_probe.ts";
type Any = any;
const src = (name: string): Promise<Any> => import(`${TUI}/src/${name}`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
const tree = (nodes: Any[]): Any[] => nodes.map((node) => (typeof node === "string" ? node : [node.type, Object.fromEntries(Object.entries(node.props).filter(([name, value]) => name !== "key" && typeof value !== "function")), tree(node.children)]));
const draw = (type: Any, props: Any) => tree(expand(React.createElement(type, props)) as Any[]);
const widths = [undefined, 60, 40.7, 14, 8, 0, -3, Number.POSITIVE_INFINITY];
const width = (value: number | undefined) => (value === undefined ? null : Number.isFinite(value) ? value : "Infinity");

// ---- app-theme-sync.ts ----
const theme = await src("theme/index.ts");
const { useTuiThemeSync } = await src("app-theme-sync.ts");
type Look = { theme?: string; subscribes?: boolean; paints?: boolean };
for (const [initial, looks] of [
  [undefined, [{}]], ["light", [{}]], ["light", [{ theme: "dark" }]], ["dark", [{ theme: "auto" }]],
  ["dark", [{ subscribes: true, paints: true }, "terminal light", "terminal light", "terminal dark", { theme: "light", subscribes: true, paints: true }, "terminal dark", { paints: true }, "stop"]],
  ["light", [{ subscribes: true, paints: true, theme: "dark" }, "terminal light", "same", "stop"]],
] as [string | undefined, (Look | string)[]][]) {
  const host = new Host();
  const trace: Any[] = [];
  let listener: Any;
  let count = 0;
  let options: Any;
  const rows = looks.map((step) => {
    const from = trace.length;
    if (typeof step === "object") {
      const id = ++count;
      options = { theme: step.theme, initialThemeMode: initial,
        ...(step.subscribes ? { subscribeThemeMode: (own: Any) => { trace.push(["subscribe", id]); listener = own; return () => trace.push(["unsubscribe", id]); } } : {}),
        ...(step.paints ? { setTerminalBackgroundColor: (color: string) => trace.push(["background", color]) } : {}) };
    } else if (step.startsWith("terminal")) listener(step.slice(9));
    if (step === "stop") host.slots.forEach((slot) => slot.stop?.());
    else host.render(() => useTuiThemeSync(options));
    return { step, mode: theme.getActiveTuiThemeMode(), trace: trace.slice(from) };
  });
  out("themeSync", { initial: initial ?? null, rows });
}
theme.setActiveTuiThemeMode("dark");

// ---- app-startup.tsx: the key handler is taken from the renderer's context ----
const { TuiStartupScreen } = await src("app-startup.tsx");
class KeyHost extends Host {
  handlers: Any[] = [];
  dispatcher(): Any {
    const made = super.dispatcher();
    return { ...made, useContext: (context: Any) => {
      const value = context._currentValue;
      if (value && !("renderer" in value && value.renderer === null)) return value;
      return { renderer: { on() {}, off() {} }, keyHandler: { on: (_: string, run: Any) => this.handlers.push(run), off() {} } };
    } };
  }
}
for (const locale of [undefined, "en-US", "zh-CN", "fa"]) for (const workspaceDirectory of ["/work/dir", undefined]) {
  const host = new KeyHost();
  const exits: Any[] = [];
  const node = host.render(() => TuiStartupScreen({ options: { locale, workspaceDirectory }, onExit: (code: number) => exits.push(code) }));
  const keys = [{ name: "c" }, { name: "x", ctrl: true }, { name: "c", ctrl: true }, { name: "c", ctrl: true, shift: true }, { name: "C", ctrl: true }];
  const after = keys.map((key) => { for (const run of host.handlers) run({ ctrl: false, shift: false, ...key }); return exits.length; });
  out("startup", { locale: locale ?? null, workspaceDirectory: workspaceDirectory ?? null, tree: tree(expand(node) as Any[]), keys, after, exits });
}

// ---- app-workflow-controller.ts ----
const { useTuiWorkflowRuns } = await src("app-workflow-controller.ts");
const { applyWorkflowProgressToMirror } = await src("app-workflow-mirror.ts");
const started = (runId: string, toolCallId?: string, sequence = 0) => ({ runId, ...(toolCallId === undefined ? {} : { toolCallId }), sequence, eventType: "run-started", payload: {} });
const settle = () => new Promise((done) => setTimeout(done, 2));
for (const { replay, list, steps } of [
  { steps: ["expand all", "collapse all", "toggle r1", "toggle r1"] },
  { steps: ["event r1 c1", "toggle r1", "event r2 c2", "expand all", "event r3", "collapse all", "expand all", "event r4 c4", "toggle r2", "expand all"] },
  { replay: [started("r1", "c1"), started("r2", "c2")], list: [{ runId: "r1", status: "stopped", label: "Build", updatedAt: 5, resumable: true }, { runId: "r9", status: "completed" }], steps: ["expand all", "seed r2 Named", "event r1 c7"] },
  { replay: [started("r1", "c1")], steps: ["same functions", "expand all"] },
] as Any[]) {
  const host = new Host();
  const asked: Any[] = [];
  let messages: Any[] = [{ role: "user", content: "Hi" }];
  const options = {
    listWorkflowRuns: list && (async () => { asked.push("list"); return list; }),
    replayWorkflowRuns: replay && (async (ask: Any) => { asked.push(["replay", [...ask.excludeRunIds]]); return replay; }),
  };
  const { DEFAULT_TUI_COPY: copy } = await src("app-locale.ts");
  const setMessages = (next: Any) => { messages = typeof next === "function" ? next(messages) : next; };
  const render = () => host.render(() => useTuiWorkflowRuns({ copy, options: { ...options } as Any, setMessages }));
  render();
  await settle();
  const show = (step: string) => {
    const now = render();
    return { step, runs: now.mirror.state.runs.map((run: Any) => run.runId), seeds: Object.values(now.mirror.seedByRunId), cards: [...now.cardsByToolCallId].map(([id, card]: Any) => [id, card.runId, card.label ?? null]), expanded: [...now.expandedRunIds].sort(), hasCards: now.expansion.hasCards };
  };
  const rows = [show("start")];
  for (const step of steps) {
    const now = render();
    const [word, id, more] = step.split(" ");
    if (word === "expand") now.expansion.expandAll();
    if (word === "collapse") now.expansion.collapseAll();
    if (word === "toggle") now.toggleExpansion(id);
    if (word === "event") now.setMirror((mirror: Any) => applyWorkflowProgressToMirror(mirror, started(id, more, 1)));
    if (word === "seed") now.seed([{ runId: id, label: more }]);
    await settle();
    rows.push(show(step));
  }
  out("workflowRuns", { replay: replay ?? null, list: list ?? null, rows, asked, messages });
}

// ---- app-model-suggestion-panel.tsx, app-mode-suggestion-panel.tsx ----
const { ModelSuggestionPanel } = await src("app-model-suggestion-panel.tsx");
const { ModeSuggestionPanel, visibleModeOptionWindow } = await src("app-mode-suggestion-panel.tsx");
const properties = { inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false }, outputFormat: { supportsText: true } };
const model = (modelId: string, more: Any = {}) => ({ ref: { providerId: "local", modelId }, label: modelId.toUpperCase(), properties, ...more });
const some = [model("m1", { providerLabel: "Local server" }), model("m2", { label: "" }), model("m3", { label: "A model with a long name of many words", disabledReason: "no key", providerLabel: "Provider with a long name" }), model("m4", { label: "\u6a21\u578b\u540d", providerLabel: "" })];
const many = Array.from({ length: 11 }, (_, i) => model(`x${i}`));
for (const [name, models] of [["none", []], ["some", some], ["many", many]] as Any[]) for (const [selectedIndex, currentModel] of [[0, "local/m1"], [2, "local/m3"], [9, "local/x9"]] as Any[]) for (const contentWidth of widths)
  out("modelPanel", { name, models, selectedIndex, currentModel, contentWidth: width(contentWidth), tree: draw(ModelSuggestionPanel, { contentWidth, currentModel, models, selectedIndex }) });
const TUI_MODE_OPTIONS = (await src("app-mode-command.ts")).filterModeOptions("/mode");
for (const count of [0, 1, 4]) for (const selectedIndex of [0, 2, 3, 9]) for (const currentMode of ["plan", "none"]) for (const contentWidth of widths) {
  const modes = TUI_MODE_OPTIONS.slice(0, count);
  out("modePanel", { count, ids: modes.map((one: Any) => one.id), selectedIndex, currentMode, contentWidth: width(contentWidth), tree: draw(ModeSuggestionPanel, { contentWidth, currentMode, modes, selectedIndex }) });
}
for (const [length, selectedIndex, maxVisible] of [[0, 0, 3], [4, 0, 0], [4, 3, -1], [4, -2, 3], [4, 2, 3], [4, 3, 3], [4, 99, 3], [2, 1, 3], [4, 3, 1]]) {
  const answer = visibleModeOptionWindow(TUI_MODE_OPTIONS.slice(0, length), selectedIndex, maxVisible);
  out("modeWindow", { length, selectedIndex, maxVisible, answer: [answer.modes.map((one: Any) => one.id), answer.selectedIndex, answer.startIndex] });
}

// ---- app-input-status.tsx ----
const status = await src("app-input-status.tsx");
const usages = [undefined, {}, { contextUsed: 0 }, { contextUsed: 999.6 }, { contextUsed: 1000 }, { contextUsed: 1949 }, { contextUsed: 1950, contextWindow: 200000 }, { contextUsed: 999_950, contextWindow: 1_000_000 }, { contextUsed: 1_250_000, contextWindow: 1_000_000 }, { contextUsed: 5, contextWindow: 0 }, { contextUsed: -1, contextWindow: 10 }, { contextUsed: 12345, contextWindow: 262144 }, { contextWindow: 10 }];
for (const usage of usages) out("contextBadge", { usage: usage ?? null, badge: status.inputContextUsageBadge(usage) ?? null });
for (const [active, frameMs] of [[false, undefined], [false, 160], [true, 0], [true, 240]] as Any[]) for (const contextUsage of [undefined, usages[11]]) for (const contentWidth of [undefined, 60, 30, 24.9, 8, 1, Number.POSITIVE_INFINITY])
  out("activeStatus", { active, frameMs: frameMs ?? null, usage: contextUsage ?? null, contentWidth: width(contentWidth), tree: draw(status.InputActiveStatus, { active, frameMs, contextUsage, contentWidth }) });
for (const [selection, thoughtLevel] of [["local/m1", "high"], ["provider-with-a-name/a-model-with-a-long-name", " max "], ["plain", ""], ["", "a-very-long-thought-level"], ["\u6a21\u578b/\u540d\u5b57\u540d\u5b57", "low"]]) for (const contentWidth of [undefined, 60, 30, 20, 12, 9.5, 3, Number.POSITIVE_INFINITY])
  out("composerStatus", { selection, thoughtLevel, contentWidth: width(contentWidth), tree: draw(status.InputComposerStatus, { model: selection, thoughtLevel, contentWidth }) });
for (const maxWidth of [undefined, 40, 12, 9, 8, 7, 6, 4, 2, 1, 0, Number.POSITIVE_INFINITY])
  out("composerParts", { maxWidth: width(maxWidth), parts: status.inputComposerStatusParts("prov/some-model", "high", maxWidth) });

// ---- app-input-pane.tsx ----
const pane = await src("app-input-pane.tsx");
out("paneConstants", Object.fromEntries(Object.entries(pane).filter(([, value]) => typeof value !== "function")));
for (const [value, contentWidth] of [["", undefined], ["one", undefined], ["a\nb\nc", undefined], ["a\nb\nc\nd\ne\nf\ng\nh", undefined], ["word ".repeat(12), 20], ["word ".repeat(12), 2], ["word ".repeat(30), Number.POSITIVE_INFINITY]] as Any[])
  out("paneRows", { value, contentWidth: width(contentWidth), rows: pane.inputPaneEditorRows(value, contentWidth) });
for (const rows of [0, 2, 3.9, 6, 40]) out("paneHeight", { rows, height: pane.inputPaneHeight(rows) });
for (const mode of [undefined, "", "build", "plan", "\u00e9dit"]) for (const busy of [false, true]) for (const contentWidth of [undefined, 30, 5])
  out("pane", { mode: mode ?? null, busy, contentWidth: width(contentWidth), tree: draw(pane.InputPane, { busy, contentWidth, focused: !busy, mode, model: "local/m1", onInput() {}, onSubmit() {}, resetCursorToEndVersion: 0, thoughtLevel: "high", value: "a\nb\nc" }) });
for (const steps of [
  [{ value: "" }, { typed: "h" }, { value: "h" }, { typed: "hi" }, { value: "hi" }, { submit: true }],
  [{ value: "" }, { value: "recalled" }, { echo: true }, { version: 1 }, { version: 1 }, { value: "again", version: 2 }, { version: 0 }, { version: 2 }],
  [{ value: "keep", version: 1 }, { remount: true }, { typed: "keep more" }, { submit: true }, { unmount: true }],
  [{ value: "refused" }, { typed: "refused!" }, { value: "refused" }, { value: "other" }],
] as Any[][]) {
  const host = new Host();
  const trace: Any[] = [];
  const editorRef: Any = { current: null };
  let props: Any = { value: "", resetCursorToEndVersion: 0 };
  let area: Any;
  let last: Any;
  const editor = (id: number, text: string) => ({ id, plainText: text,
    setText(next: string) { trace.push(["setText", next]); this.plainText = next; last.onContentChange(); },
    gotoBufferEnd() { trace.push("end"); } });
  let made = 0;
  const rows = steps.map((step) => {
    const from = trace.length;
    if (step.value !== undefined) props = { ...props, value: step.value };
    if (step.version !== undefined) props = { ...props, resetCursorToEndVersion: step.version };
    if (step.typed !== undefined) { area.plainText = step.typed; last.onContentChange(); }
    if (step.echo) last.onContentChange();
    if (step.submit) last.onSubmit();
    if (step.remount) { last.ref(null); area = undefined; }
    if (step.unmount) { last.ref(null); host.slots.forEach((slot) => slot.stop?.()); }
    else host.render(() => {
      const node = pane.InputPane({ busy: false, focused: true, model: "local/m1", thoughtLevel: "high", editorRef, onInput: (value: string) => trace.push(["input", value]), onSubmit: (value: string) => trace.push(["submit", value]), ...props });
      last = node.props.children[0].props;
      // React sets the ref of a new element before the layout effects; the editor starts with
      // `initialValue`.
      if (!area) { area = editor(++made, last.initialValue); last.ref(area); }
      return node;
    });
    return { step, trace: trace.slice(from), text: area.plainText, editor: editorRef.current?.id ?? null };
  });
  out("paneScript", { rows });
}

// ==== run 21: the files that had no rows ====
// ---- app-shiki-highlighter.ts over a scripted `shiki`; its list of languages is the library's ----
const shiki: Any = await import(`${TUI}/node_modules/shiki/dist/index.mjs`);
let act: string[] = [];
let calls: Any[] = [];
const fakeTokens = (line: string) => line.split(/(?<= )/).filter(Boolean).map((content, i) => ({ content, ...(i === 1 ? {} : { color: "#112233" }), ...(i === 2 ? {} : { fontStyle: [0, 1, 0, 2, 12, 15][i % 6] }) }));
const fakeHighlighter = async (input: Any) => {
  calls.push(["create", input]);
  if (act.includes("create fails")) throw new Error("no wasm");
  return {
    loadLanguage: async (language: string) => { calls.push(["load", language]); if (act.includes("load fails")) throw new Error("no grammar"); if (act.includes("hangs")) await new Promise(() => {}); },
    codeToTokens: (code: string, options: Any) => {
      calls.push(["tokens", code, options]);
      if (act.includes("tokens fail")) throw new Error("no tokens");
      const all = code.split("\n").map(fakeTokens);
      return { tokens: act.includes("one line less") ? all.slice(0, -1) : act.includes("one line more") ? [...all, fakeTokens("more")] : all };
    },
  };
};
Bun.plugin({ name: "shiki", setup(build: Any) { build.module("shiki", () => ({ loader: "object", exports: { bundledLanguages: shiki.bundledLanguages, createHighlighter: fakeHighlighter } })); } });
const highlighter = await src("app-shiki-highlighter.ts");
out("shikiLanguages", Object.keys(shiki.bundledLanguages).sort());
for (const filePath of [undefined, "", "a.ts", "/work/dir/A.TSX", "a.jsx", "a.cjs", "a.mjs", "a.cts", "a.mts", "a.h", "a.hpp", "a.htm", "a.psm1", "a.swift", "Dockerfile", "x/dockerfile", "Dockerfile.dev", "Makefile", "makefile.am", "a.rs", "a.unknown", "noextension", ".bashrc", ".ts", "a.", "a..rs", "dir.rs/file", "dir/", "a.rs/", "a.toString", "a.constructor", "constructor", "tostring", "a.c++", "a.C", "a.md", "a.yml", "a.zsh", "/", "a.tar.gz", "\u00c4.PY"])
  out("shikiLanguage", { filePath: filePath ?? null, language: highlighter.inferShikiLanguage(filePath) ?? null });
for (const steps of [
  [{ filePath: "a.ts", lines: ["let a b", ""] }, { filePath: "b.ts", lines: ["let a b", ""] }, { filePath: "a.ts", lines: ["let a b", ""], mode: "light" }, { filePath: "a.rs", lines: ["let a b", ""] }],
  [{ filePath: "a.unknown", lines: ["x"] }, { filePath: undefined, lines: ["x"] }, { filePath: "a.ts", lines: [] }],
  [{ filePath: "a.ts", lines: ["x", "y"], act: ["create fails"] }, { filePath: "a.ts", lines: ["x", "y"] }, { filePath: "a.ts", lines: ["z"] }],
  [{ filePath: "a.ts", lines: ["x"], act: ["load fails"] }, { filePath: "a.ts", lines: ["x"] }, { filePath: "a.ts", lines: ["y"] }, { filePath: "a.ts", lines: ["y"], act: ["tokens fail"], mode: "light" }, { filePath: "a.ts", lines: ["w"] }],
  [{ filePath: "a.ts", lines: ["x", "y"], act: ["one line less"] }, { filePath: "a.ts", lines: ["x"], act: ["one line more"] }],
  [{ filePath: "a.ts", lines: ["x"], act: ["hangs"] }, { filePath: "a.ts", lines: ["x"] }],
] as Any[][]) {
  highlighter.resetShikiHighlighterForTest();
  const rows: Any[] = [];
  for (const { act: doing, mode, ...step } of steps) {
    act = doing ?? [];
    calls = [];
    const from = Date.now();
    const answer = await highlighter.highlightShikiCodeLines({ mode: mode ?? "dark", ...step });
    const ms = Date.now() - from;
    rows.push({ step: { ...step, filePath: step.filePath ?? null, mode: mode ?? "dark", act: act }, calls, answer: answer ?? null, waited: ms > 2_400 && ms < 4_000 });
  }
  out("shikiHighlight", { rows });
}

// ---- app-shiki-diff-view.tsx ----
const diff = await src("app-shiki-diff-view.tsx");
const patches: Record<string, Any[]> = {
  none: [],
  change: [{ oldStart: 9, oldLines: 4, newStart: 9, newLines: 5, lines: [" fn a() {", "-  let b = 1;", "-  let c = 2;", "+  let b = 3;", "+  let c = 4;", "+  let d = 5;", " }", "", "no prefix"] }],
  hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 0, lines: ["-gone"] }, { oldStart: 9998, oldLines: 2, newStart: 9997, newLines: 3, lines: ["+", " a", "+--x", "-++y", " b", "-", "+z"] }],
};
for (const [name, patch] of Object.entries(patches)) {
  const rows = diff.buildDiffRows(patch);
  out("diffRows", { name, patch, rows, split: diff.buildSplitDiffRows(rows) });
}
for (const width of [0, 80, 120, 120.5, 121, 200]) out("diffViewForWidth", { width, view: diff.diffViewForWidth(width) });
const hex = (color: Any) => { const [r, g, b, a] = color.toInts(); return `#${[r, g, b].map((v: number) => v.toString(16).padStart(2, "0")).join("")}${a === 255 ? "" : a.toString(16).padStart(2, "0")}`; };
const drawn = (nodes: Any[]): Any[] => nodes.map((node) => {
  if (typeof node === "string") return node;
  const { key: _, content, ...props } = node.props;
  return [node.type, { ...props, ...(content?.chunks ? { content: content.chunks.map((one: Any) => [one.text, hex(one.fg), hex(one.bg), one.attributes]) } : {}) }, drawn(node.children)];
});
for (const mode of ["dark", "light"]) for (const [name, patch] of Object.entries(patches)) for (const [terminalWidth, view, truncated] of [[80], [130], [80, "split"], [130, "unified", true]] as Any[]) for (const works of [false, true]) {
  if (works && (mode === "light" || truncated)) continue;
  theme.setActiveTuiThemeMode(mode);
  highlighter.resetShikiHighlighterForTest();
  act = works ? [] : ["create fails"];
  const host = new Host();
  const render = () => drawn(expand(host.render(() => diff.ShikiDiffView({ filePath: "a.rs", structuredPatch: patch, terminalWidth, view, truncated }))) as Any[]);
  const first = render();
  await settle();
  const after = render();
  out("diffView", { mode, name, patch, terminalWidth, view: view ?? null, truncated: truncated ?? null, works, first: JSON.stringify(first) === JSON.stringify(after) ? "same" : first, after });
}
theme.setActiveTuiThemeMode("dark");
{
  // The colours of a former patch, file or theme are not shown; an answer that comes late is dropped.
  highlighter.resetShikiHighlighterForTest();
  act = [];
  const host = new Host();
  const asked: Any[] = [];
  const colored = (props: Any) => JSON.stringify(drawn(expand(host.render(() => diff.ShikiDiffView(props))) as Any[])).includes("#112233");
  const props = (filePath: string, name: string) => ({ filePath, structuredPatch: patches[name], terminalWidth: 80 });
  const rows: Any[] = [];
  const note = async (step: string, now: Any, wait: boolean) => { calls = []; const before = colored(now); if (wait) await settle(); rows.push({ step, before, after: colored(now), asked: calls.filter((one) => one[0] === "tokens").map((one) => one[1]) }); };
  const [change, hunks] = [props("a.rs", "change"), props("a.rs", "hunks")];
  await note("change", change, true);
  await note("change again", change, true);
  await note("hunks, not waited for", hunks, false);
  await note("change after it", change, true);
  await note("another file", props("b.unknown", "change"), true);
  await note("hunks", hunks, true);
  out("diffViewScript", { rows, asked });
}

// ---- app-workflow-card.tsx ----
const cardView = await src("app-workflow-card.tsx");
const { getZCodeCopy } = await import(`${TUI}/../../../../packages/i18n/src/index.ts`).catch(() => import(`${TUI}/node_modules/@zcode/i18n`));
const actor = (siteId: string, status: string, more: Any = {}) => ({ siteId, ordinal: 1, status, ...more });
const crew = ["completed", "running", "waiting", "completed", "running", "waiting", "running", "completed"].map((status, i) => actor(`s${i}`, status, i % 3 === 0 ? { name: `Actor ${i}` } : { ordinal: i }));
for (const count of [0, 1, 6, 8]) for (const limit of [undefined, 0, 2, 20])
  out("actorRows", { count, limit: limit ?? null, rows: cardView.actorRowsForCard(crew.slice(0, count), limit).map((one: Any) => one.siteId) });
out("actorRowsConstant", cardView.MAX_ACTOR_ROWS);
const usage = { spentTokens: 12345 };
const bare = { runId: "run-1", status: "running", nodesSettled: 1, nodesTotal: 3, usage: { spentTokens: 0 }, actors: [], logTail: [] };
for (const card of [
  bare, { ...bare, label: "Build", status: "pending" }, { ...bare, status: "completed", usage, resultPreview: "All done: ".repeat(30) },
  { ...bare, status: "errored", error: "It broke", logTail: ["one", "two  "] }, { ...bare, status: "stopped", truncated: true },
  ...["user", "model", "provider", "interrupted", "superseded"].map((stopReason) => ({ ...bare, status: "stopped", stopReason })),
  { ...bare, label: "A long label of a run that has many words in it", usage, actors: crew, logTail: ["a log line that is longer than a narrow terminal has room for"], resultPreview: "", error: "", truncated: false },
] as Any[]) for (const expanded of [undefined, false, true]) for (const terminalWidth of [undefined, 40, 10])
  out("workflowCard", { card, expanded: expanded ?? null, terminalWidth: terminalWidth ?? null, tree: draw(cardView.WorkflowRunCardView, { card, expanded, terminalWidth }) });

// ---- app-components.tsx ----
const parts = await src("app-components.tsx");
const plain = (value: Any): Any => (value?.toInts ? ["rgba", ...value.toInts()] : Array.isArray(value) ? value.map(plain) : value && typeof value === "object" ? Object.fromEntries(Object.entries(value).map(([key, one]) => [key, plain(one)])) : value);
for (const visible of [false, true]) for (const overlay of [false, true]) for (const sidebar of [null, "SIDEBAR"])
  out("appShell", { visible, overlay, sidebar, tree: plain(draw(parts.AppShell, { children: "MAIN", sidebar, sidebarLayout: { overlay, reservedWidth: 0, visible, wide: false } })) });
const commands = Array.from({ length: 8 }, (_, i) => ({ name: i === 1 ? "a-long-command-name" : `c${i}`, summary: ["Short", "A summary of several words that wraps in a narrow panel", "", "\u6a21\u578b\u540d \u6a21\u578b\u540d"][i % 4] }));
for (const count of [0, 1, 4, 8]) for (const selectedIndex of [0, 2, 9]) for (const contentWidth of widths)
  out("slashPanel", { commands: commands.slice(0, count), selectedIndex, contentWidth: width(contentWidth), tree: draw(parts.SlashSuggestionPanel, { commands: commands.slice(0, count), selectedIndex, contentWidth }) });
for (const [terminal, sidebar] of [[120, 0], [120, 42], [120.9, 42], [60, 42], [40, 0], [10, 0], [47, 0], [Number.POSITIVE_INFINITY, 0]]) out("actionWidth", { terminal: width(terminal), sidebar, answer: parts.actionPanelContentWidthForTerminal(terminal, sidebar) });
for (const locale of ["en-US", "zh-CN", "fa-IR"]) {
  const copy = getZCodeCopy(locale).tui;
  out("loginPanel", { locale, tree: draw(parts.LoginRequiredPanel, { copy }), slashTitle: (draw(parts.SlashSuggestionPanel, { commands: commands.slice(0, 1), selectedIndex: 0, copy })[0] as Any)[1].title });
}

// ---- app-transcript-components.tsx: the components of other files stay as names ----
const transcript = await src("app-transcript-components.tsx");
const own = new Set(["MessageRow", "CompactTimelineRow"]);
const outline = (node: Any): Any[] => {
  if (node === null || node === undefined || typeof node === "boolean") return [];
  if (typeof node === "string") return [node];
  if (Array.isArray(node)) return node.flatMap(outline);
  if (typeof node.type === "function" && own.has(node.type.name)) return outline(node.type(node.props));
  const { children, copy: _copy, part, card, ...props } = node.props ?? {};
  const name = typeof node.type === "function" ? node.type.name : node.type;
  return [[name, { ...props, ...(part ? { part: part.toolCallId ?? part.text } : {}), ...(card ? { card: card.runId } : {}) }, outline(children)]];
};
const toolPart = (toolCallId: string) => ({ type: "tool", toolCallId, toolName: "Read", status: "completed", detailLines: [] });
const sample = [{ type: "text", text: "Hello **you**" }, { type: "text", text: "as it is", format: "plain" }, { type: "thought", text: "hmm", status: "thought", contentCharCount: 3 }, toolPart("c1"), toolPart("c2")];
const cards = new Map([["c1", bare]]);
for (const role of ["user", "agent", "system"]) for (const streaming of [undefined, true]) for (const list of [undefined, [], sample]) for (const more of [{}, { workflowCardsByToolCallId: cards }, { workflowCardsByToolCallId: cards, expandedWorkflowRunIds: new Set(["run-1"]), terminalWidth: 60 }]) {
  if (list !== sample && Object.keys(more).length) continue;
  const message = { role, content: "Content", ...(streaming ? { streaming } : {}), ...(list ? { parts: list } : {}) };
  out("messageRow", { message, cards: "workflowCardsByToolCallId" in more, expanded: "expandedWorkflowRunIds" in more, terminalWidth: (more as Any).terminalWidth ?? null, tree: outline(React.createElement(transcript.MessageRow, { index: 0, message, ...more })) });
}
for (const status of ["started", "retrying", "completed", "skipped", "failed", "interrupted"]) for (const more of [{}, { attempt: 2, maxAttempts: 5, command: "/compact keep the names" }]) for (const terminalWidth of [undefined, 60, 10]) {
  const message = { role: "timeline", content: "", timeline: { type: "context_compaction", operationId: "o1", status, ...more } };
  out("timelineRow", { message, terminalWidth: terminalWidth ?? null, tree: outline(React.createElement(transcript.MessageRow, { index: 0, message, terminalWidth })) });
}
for (const message of [{ role: "timeline", content: "x" }, { role: "timeline", content: "x", timeline: { type: "other", operationId: "o1", status: "failed" } }]) out("timelineRow", { message, terminalWidth: null, tree: outline(React.createElement(transcript.MessageRow, { index: 0, message })) });
for (const props of [{ messages: [], focused: false }, { messages: [], focused: true, id: "one", animateEmptyLogo: true }, { messages: [], focused: false, emptyText: "Nothing yet" }, { messages: [], focused: false, emptyText: "" }, { focused: false, terminalWidth: 70, messages: [{ role: "user", content: "Hi" }, { role: "agent", content: "Hello" }] }])
  out("contentPane", { props, tree: outline(transcript.ContentPane(props)) });

// ---- app-keyboard.ts: the state is an object the setters write; every call is a row of the trace ----
const { useTuiKeyboardControls } = await src("app-keyboard.ts");
class LiveKeyHost extends Host {
  handler: Any;
  dispatcher(): Any {
    const made = super.dispatcher();
    return { ...made,
      useEffectEvent: (fn: Any) => { const slot = this.slot(() => ({})); slot.fn = fn; slot.run ??= (...a: Any[]) => slot.fn(...a); return slot.run; },
      useContext: (context: Any) => {
        const value = context._currentValue;
        if (value && !("renderer" in value && value.renderer === null)) return value;
        return { renderer: { on() {}, off() {} }, keyHandler: { on: (_: string, run: Any) => { this.handler = run; }, off() {} } };
      } };
  }
}
const lists = {
  model: [model("m1"), model("m2")], effort: [{ id: "low", label: "Low" }, { id: "high", label: "High" }],
  mode: TUI_MODE_OPTIONS.slice(0, 2), slash: [{ name: "help", summary: "H" }, { name: "model", summary: "M" }],
};
const ctrl = (name: string) => ({ name, ctrl: true });
const compactFailed = [{ role: "timeline", content: "", timeline: { type: "context_compaction", operationId: "o1", status: "failed", command: "/compact keep" } }];
const choice = { title: "T", prompt: "P", emptyMessage: "E", items: [{ id: "i1", command: "/one", primary: "One" }, { id: "i2", command: "/two", primary: "Two" }] };
const { createSelectionState } = await src("app-selection-state.ts");
const everyKey = [{ name: "up" }, { name: "down" }, { name: "left" }, { name: "home" }, { name: "pagedown" }, { name: "return" }, { name: "escape" }, { name: "tab" }, { name: "tab", shift: true }, { name: "a", sequence: "a" }, { name: "+", sequence: "+" }, { name: "=", sequence: "+", shift: true }, { name: "-", sequence: "-" }, { name: "b" }, ctrl("b"), ctrl("c"), ctrl("y"), ctrl("r"), ctrl("u"), ctrl("v"), { name: "v", meta: true }, { name: "", raw: "\x16" }, { name: "v" }, { name: "c" }, { name: "y" }, { name: "u" }, { name: "return", eventType: "release" }];
const scripts: Any[] = [];
for (const [label, start] of Object.entries({
  idle: {}, busy: { busy: true }, draft: { draft: "text" }, "history": { draft: "older", historyActive: true }, cards: { cards: true }, "cards and draft": { cards: true, draft: "x" }, "no cards": { cards: false },
  copyable: { copyable: true, draft: "text" }, mention: { mention: true }, "retry": { compactFailed: true }, "retry busy": { compactFailed: true, busy: true },
  model: { model: 1, draft: "/model" }, "model none": { model: 0, draft: "/model", empty: true }, effort: { effort: 0, draft: "/effort" }, mode: { mode: 1, draft: "/mode" }, slash: { slash: 1, draft: "/" }, "all lists": { model: 0, effort: 0, mode: 0, slash: 0, busy: true },
  approval: { approvals: 2, selection: true }, selection: { selection: true, draft: "x" }, "read only": { readOnly: true, approvals: 1 }, "read only copyable": { readOnly: true, copyable: true },
})) for (const key of everyKey) scripts.push({ label, start, steps: [{ key }] });
for (const [label, start, steps] of [
  ["ctrl-c twice", {}, [{ key: ctrl("c"), at: 0 }, { key: ctrl("c"), at: 2_000 }]],
  ["ctrl-c too late", { busy: true }, [{ key: ctrl("c"), at: 0 }, { key: ctrl("c"), at: 2_001 }, { key: ctrl("c"), at: 2_002 }]],
  ["another key between", {}, [{ key: ctrl("c"), at: 0 }, { key: { name: "x" }, at: 10 }, { key: ctrl("c"), at: 20 }, { key: ctrl("c"), at: 30 }]],
  ["a release between", {}, [{ key: ctrl("c"), at: 0 }, { key: { name: "x", eventType: "release" }, at: 10 }, { key: ctrl("c"), at: 20 }]],
  ["a draft first", { draft: "x" }, [{ key: ctrl("c"), at: 0 }, { key: ctrl("c"), at: 10 }, { key: ctrl("c"), at: 20 }]],
  ["sidebar", {}, [{ key: ctrl("c"), at: 0 }, { key: ctrl("x"), at: 1 }, { key: { name: "b" }, at: 2 }, { key: ctrl("c"), at: 3 }, { key: ctrl("x"), at: 10 }, { key: { name: "m" }, at: 11 }, { key: ctrl("x"), at: 12 }, { key: { name: "a" }, at: 13 }, { key: ctrl("x"), at: 14 }, { key: { name: "b", option: true }, at: 15 }, { key: ctrl("x"), at: 16 }, { key: { name: "b" }, at: 60_000 }]],
  ["sidebar, read only", { readOnly: true }, [{ key: ctrl("x"), at: 1 }, { key: { name: "m" }, at: 2 }, { key: { name: "m" }, at: 3 }]],
  ["approval", { approvals: 2 }, [{ key: { name: "down" }, at: 0 }, { key: { name: "return" }, at: 1 }, { key: { name: "escape" }, at: 2 }, { key: { name: "escape" }, at: 3 }]],
  ["selection", { selection: true }, [{ key: { name: "down" }, at: 0 }, { key: { name: "t", sequence: "t" }, at: 1 }, { key: ctrl("u"), at: 2 }, { key: { name: "return" }, at: 3 }]],
  ["escape closes one after the other", { model: 0, effort: 0, mode: 0, slash: 0, busy: true }, Array.from({ length: 6 }, (_, at) => ({ key: { name: "escape" }, at }))],
  ["escape with a running turn", { busy: true, inFlight: true }, [{ key: { name: "escape" }, at: 0 }, { key: ctrl("c"), at: 1 }, { key: ctrl("c"), at: 2 }]],
] as Any[]) scripts.push({ label, start, steps });
for (const { label, start, steps } of scripts) {
  const host = new LiveKeyHost();
  let trace: Any[] = [];
  const at = (index: number | undefined) => (index === undefined ? undefined : { selectedIndex: index });
  const s: Any = { draft: start.draft ?? "", status: "s", model: at(start.model), effort: at(start.effort), mode: at(start.mode), slash: at(start.slash), selection: start.selection ? createSelectionState(choice) : undefined,
    approvals: Array.from({ length: start.approvals ?? 0 }, (_, i) => ({ cleanup() {}, reject() {}, resolve: (result: Any) => trace.push(["resolved", i, result.decision]), request: { id: `p${i}`, requestId: `p${i}`, toolName: "Write", input: { file_path: "a" }, riskLevel: "low", reason: "r" }, selectedDecision: "allow_once" })) };
  const setter = (name: string, key: string, show: (value: Any) => Any = (value) => value ?? null) => (next: Any) => { s[key] = typeof next === "function" ? next(s[key]) : next; trace.push([name, show(s[key])]); };
  const say = (name: string, answer?: Any) => (...args: Any[]) => { trace.push([name, ...args]); return answer; };
  const calledFor = (name: string) => async () => { trace.push([name]); };
  let shown = true;
  const open: Any = {};
  const props = () => ({
    readOnlyView: start.readOnly ? { back: say("back") } : undefined,
    abortControllerRef: { current: start.inFlight ? { abort: say("abort") } : undefined },
    approvalQueue: s.approvals, busy: !!start.busy, copyCurrentSelection: say("copy", !!start.copyable), draftValue: s.draft,
    workflowExpansion: start.cards === undefined ? undefined : { hasCards: start.cards, expandAll: say("expandAll"), collapseAll: say("collapseAll") },
    filteredEffortOptions: start.empty ? [] : lists.effort, filteredModeOptions: start.empty ? [] : lists.mode, filteredModelOptions: start.empty ? [] : lists.model, filteredSlashCommands: start.empty ? [] : lists.slash,
    handleFileMentionKey: (key: Any) => { trace.push(["mention", key.name]); return !!start.mention; },
    inputHistoryActive: !!start.historyActive, messages: start.compactFailed ? compactFailed : [],
    effortSelection: s.effort, modelSelection: s.model, modeSelection: s.mode, slashSelection: s.slash, selection: s.selection,
    onExit: say("exit"), pasteClipboardImage: calledFor("paste"), recallNextInput: calledFor("next"), recallPreviousInput: calledFor("previous"),
    setApprovalQueue: setter("approvals", "approvals", (queue) => queue.map((one: Any) => [one.request.id, one.selectedDecision])),
    setDraftAttachments: setter("attachments", "attachments"), setDraftValue: setter("draft", "draft"),
    setEffortSelection: setter("effort", "effort"), setModelSelection: setter("model", "model"), setModeSelection: setter("mode", "mode"), setSlashSelection: setter("slash", "slash"),
    setSelection: setter("selection", "selection", (one) => one ? [one.filter, one.selectedIndex] : null), setStatus: setter("status", "status"),
    submitValue: async (value: string, options: Any) => { trace.push(["submit", value, options ?? null]); }, switchMode: say("switchMode"),
    toggleSidebar: () => { shown = !shown; trace.push(["sidebar", shown]); return shown; }, toggleSidebarSection: (section: string) => { open[section] = !(open[section] ?? true); trace.push(["section", section, open[section]]); return open[section]; },
  });
  const now = Date.now;
  const rows = steps.map(({ key, at: time }: Any) => {
    trace = [];
    host.render(() => useTuiKeyboardControls(props() as Any));
    Date.now = () => 1_000_000 + (time ?? 0);
    const used: string[] = [];
    host.handler({ ctrl: false, meta: false, shift: false, option: false, sequence: "", raw: "", eventType: "press", ...key, preventDefault: () => { used.push("prevent"); trace.push(["consume"]); }, stopPropagation: () => used.push("stop") });
    Date.now = now;
    return { key, at: time ?? 0, trace, used: used.join(" ") };
  });
  out("keyboard", { label, start, rows });
}

// ---- app-tool-components.tsx: a call with a result; the diff view stays as its name and props ----
const toolParts = await src("app-tool-components.tsx");
const shownLines = [{ text: "@@ -1 +1 @@", tone: "meta" }, { text: "-gone", tone: "deletion" }, { text: "+here", tone: "addition" }, { text: " same", tone: "context" }];
const edit = { type: "tool", toolCallId: "c1", toolName: "Edit", status: "completed", detailLines: ["replace_all: true"] };
for (const part of [
  { ...edit, detailLines: [] }, { ...edit, title: "Edit a.rs" }, { ...edit, title: "" }, ...["pending", "running", "failed"].map((status) => ({ ...edit, status, error: status === "failed" ? "It broke" : undefined })),
  { ...edit, output: Array.from({ length: 10 }, (_, i) => (i === 1 ? "" : `line ${i} of an output that is longer than a narrow terminal`)).join("\r\n") }, { ...edit, output: "", error: "" },
  { ...edit, resultDisplay: { lines: shownLines } }, { ...edit, resultDisplay: { title: "a.rs", lines: shownLines, structuredPatch: [], truncated: true } }, { ...edit, resultDisplay: { title: "", lines: [] } },
  { ...edit, resultDisplay: { lines: shownLines, structuredPatch: patches.change } }, { ...edit, title: "Edit a.rs", output: "done", error: "It broke", resultDisplay: { title: "a.rs", filePath: "a.rs", filetype: "rs", diff: "-gone", lines: shownLines, structuredPatch: patches.hunks, truncated: true } },
] as Any[]) for (const terminalWidth of [undefined, 20, 80, 121]) {
  const box = toolParts.ToolTranscriptPartView({ part, terminalWidth });
  out("toolPartView", { part, terminalWidth: terminalWidth ?? null, tree: outline(box) });
}

writeFileSync(`${process.cwd()}/lanes/t18/components2_probe.out`, `${lines.join("\n")}\n`);
console.log(`components2_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
