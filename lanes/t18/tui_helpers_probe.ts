// Lane t18 run 17, item 4: the files of the original's terminal interface without a component
// (and the selection keys, the sidebar, its API section, the markdown and motion pieces). Every
// row carries its input, so that the Rust test replays it.
// Writes lanes/t18/tui_helpers_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read by
// the tests of crates/zc-tui/src/app_{keyboard_helpers,submit_resolver,copy,motion,markdown,
// markdown_theme,workflow_seed,file_mentions,keyboard_suggestions,sidebar_api,sidebar,
// sidebar_layout,input_history,result,selection_keyboard,selection_panel}.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/tui_helpers_probe.ts
import { writeFileSync } from "node:fs";
import { Host, React, TUI, expand } from "./react_probe.ts";
type Any = any;
const src = (name: string): Promise<Any> => import(`${TUI}/src/${name}`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
const copyOf = (value: Any) => (value === undefined ? null : JSON.parse(JSON.stringify(value)));
const { DEFAULT_TUI_COPY } = await src("app-locale.ts");
const key = (name: string, more: Any = {}) => ({ name, ctrl: false, meta: false, shift: false, sequence: "", raw: "", ...more });
/** A React state: value, setter that takes a value or a function, and a log of its changes. */
const cell = (value: Any, log?: (value: Any) => void) => {
  const made: Any = { value };
  made.set = (next: Any) => { made.value = typeof next === "function" ? next(made.value) : next; log?.(made.value); };
  return made;
};

// ---- app-keyboard-helpers.ts, app-submit-resolver.ts ----
const helpers = await src("app-keyboard-helpers.ts");
const slash = [{ name: "help", summary: "Help", usage: "/help" }, { name: "model", summary: "Model", usage: "/model" }];
const models = [{ ref: { providerId: "local", modelId: "m1" }, label: "M1" }, { ref: { providerId: "local", modelId: "m2" }, label: "M2" }];
const efforts = [{ id: "low", label: "Low" }, { id: "high", label: "High" }];
const modes = [{ id: "plan", label: "Plan", description: "p" }, { id: "yolo", label: "Yolo", description: "y" }];
const lists: Any = { slash, model: models, effort: efforts, mode: modes };
const complete: Any = { slash: helpers.completeSlashCommand, model: helpers.completeModelCommand, effort: helpers.completeEffortCommand, mode: helpers.completeModeCommand };
for (const kind of Object.keys(lists)) for (const empty of [false, true]) for (const index of [null, 0, 1, 7, -3]) {
  const set: string[] = [];
  const done = complete[kind](empty ? [] : lists[kind], index === null ? undefined : { selectedIndex: index }, (value: string) => set.push(value));
  out("complete", { kind, empty, index, done, set });
}
for (const draftValue of ["", "a"]) for (const inputHistoryActive of [true, false]) out("historyNavigation", { draftValue, inputHistoryActive, handled: helpers.shouldHandleInputHistoryNavigation({ draftValue, inputHistoryActive }) });
for (const k of [key("tab"), key("tab", { shift: true }), key("a", { shift: true })]) out("modeSwitchKey", { key: k, is: helpers.isModeSwitchKey(k) });
for (const k of [key("+"), key("-"), key("+", { ctrl: true }), key("-", { meta: true }), key("+", { shift: true }), key("="), key("a")])
  for (const draftValue of ["", "x"]) for (const hasCards of [true, false]) out("expansion", { key: k, draftValue, hasCards, action: helpers.workflowExpansionActionFor({ key: k, draftValue, hasCards }) ?? null });
out("ctrlc.constants", [helpers.PROMPT_DRAFT_CLEARED_STATUS, helpers.CTRL_C_EXIT_PROMPT, helpers.CTRL_C_EXIT_CONFIRMATION_WINDOW_MS, helpers.shouldClearPromptDraftOnCtrlC(""), helpers.shouldClearPromptDraftOnCtrlC(" ")]);
for (const script of [[1000, 3000], [1000, 3001, 3002], [1000, 999, 1000], [5, "reset", 6, 7], [0, 0]] as Any[]) {
  const guard = helpers.createCtrlCExitGuard();
  const intents = script.map((at: Any) => { if (at === "reset") { helpers.resetCtrlCExitGuard(guard); return ["reset", guard.lastPressAtMs ?? null]; } const intent = helpers.resolveCtrlCExitIntent(guard, at); return [intent, guard.lastPressAtMs ?? null]; });
  out("ctrlc", { script, intents });
}
const { resolveComposerSubmittedText } = await src("app-submit-resolver.ts");
for (const submittedValue of ["/he", "/model x", "hello", "/help me"]) for (const index of [null, 0, 9]) for (const option of [null, "model", "effort", "mode"]) {
  const { filterSlashCommands } = await src("app-input.ts");
  const slashCommands = filterSlashCommands(submittedValue, slash);
  out("submitted", { submittedValue, index, option, text: resolveComposerSubmittedText({ submittedValue, slashCommands, slashSelection: index === null ? undefined : { selectedIndex: index }, modelOption: option === "model" ? models[1] : undefined, effortOption: option === "effort" ? efforts[1] : undefined, modeOption: option === "mode" ? modes[1] : undefined }) });
}

// ---- app-keyboard-suggestions.ts ----
const { handleSuggestionNavigationKey } = await src("app-keyboard-suggestions.ts");
for (const name of ["up", "down", "left"]) for (const open of [["model"], ["effort"], ["mode"], ["slash"], ["model", "slash"], ["effort", "mode"], []] as string[][]) for (const empty of [false, true]) for (const index of [0, 1]) {
  const trace: Any[] = [];
  const selection = (kind: string) => (open.includes(kind) ? { selectedIndex: index } : undefined);
  const list = (kind: string) => (empty && kind === open[0] ? [] : lists[kind]);
  const set = (kind: string) => (next: Any) => trace.push([kind, next]);
  const handled = handleSuggestionNavigationKey({ key: key(name), consumeKey: (k: Any) => trace.push(["consume", k.name]),
    effortSelection: selection("effort"), modelSelection: selection("model"), modeSelection: selection("mode"), slashSelection: selection("slash"),
    filteredEffortOptions: list("effort"), filteredModelOptions: list("model"), filteredModeOptions: list("mode"), filteredSlashCommands: list("slash"),
    setEffortSelection: set("effort"), setModelSelection: set("model"), setModeSelection: set("mode"), setSlashSelection: set("slash") });
  out("suggestion", { name, open, empty, index, handled, trace });
}

// ---- app-copy.ts ----
const copying = await src("app-copy.ts");
for (const text of ["some text", " \n", "", null, "\ud83d\ude00 a"]) for (const writer of ["works", "fails", "throws text", "none"]) {
  const trace: Any[] = [];
  const result = await copying.createSelectionCopyHandler({
    clearSelection: () => trace.push("clear"), getSelectionText: () => text,
    writeClipboardText: writer === "none" ? undefined : async (value: string) => { trace.push(["write", value]); if (writer === "fails") throw new Error("no clipboard"); if (writer === "throws text") throw "broken"; },
  })();
  out("copy", { text, writer, trace, result, status: copying.selectionCopyStatus(result, DEFAULT_TUI_COPY.copy) });
}

// ---- app-motion.tsx ----
const motion = await src("app-motion.tsx");
for (const frameMs of [0, 79, 80, 799, 800, -1, 1800000000123]) out("spinner", { frameMs, frame: motion.spinnerFrame(frameMs) });
for (const [text, options] of [["Working", {}], ["", {}], ["a\ud83d\ude00b", { baseColor: "#000000", highlightColor: "#ffffff" }], ["name", { baseColor: "red", highlightColor: "#ffffff" }], ["Mixed", { baseColor: "#AbCdEf", highlightColor: "#010203" }]] as Any[])
  for (const frameMs of [0, 700, 900, 1100, 1799, 1800, -50]) out("shimmer", { text, options, frameMs, segments: motion.shimmerTextSegments(text, frameMs, options) });
for (const props of [{ animated: false, text: "Idle" }, { animated: true, text: "Go", frameMs: 900 }, { animated: false, text: "x", baseColor: "#111111" }]) out("shimmerText", { props, tree: expand(React.createElement(motion.ShimmerText, props)) });

// ---- app-markdown-theme.ts, app-markdown.tsx ----
const theme = await src("theme/index.ts");
const markdownTheme = await src("app-markdown-theme.ts");
out("markdownRules", { dark: markdownTheme.markdownSyntaxRules(theme.DARK_TUI_THEME), light: markdownTheme.markdownSyntaxRules(theme.LIGHT_TUI_THEME) });
const markdown = await src("app-markdown.tsx");
out("markdownMode", [{ markdown: () => 1, code: () => 1 }, { code: () => 1 }, { markdown: "no" }, {}].map((c) => markdown.detectMarkdownRenderMode(c)));
out("markdownModeHere", markdown.detectMarkdownRenderMode());
for (const mode of ["markdown", "code", "plain", undefined]) for (const content of ["", "# Hi"]) for (const foregroundColor of [undefined, "#123456"]) for (const streaming of [undefined, true]) {
  const tree = expand(React.createElement(markdown.MarkdownText, { mode, content, foregroundColor, streaming })) as Any[];
  const { syntaxStyle, ...props } = tree[0].props;
  out("markdownText", { mode: mode ?? null, content, foregroundColor: foregroundColor ?? null, streaming: streaming ?? null, type: tree[0].type, props, styled: syntaxStyle !== undefined, children: tree[0].children });
}

// ---- app-workflow-seed.ts ----
const seeds = await src("app-workflow-seed.ts");
const summaries = [{ runId: "r1", status: "stopped", label: "Build", updatedAt: 5, resumable: true }, { runId: "r2", status: "completed" }, { runId: "r3", status: "stopped", updatedAt: 9, resumable: true }, { runId: "r4", status: "stopped", resumable: false }];
out("seedFunctions", { summaries, seeds: summaries.map(seeds.workflowRunSeedFromSummary), notices: summaries.map((s) => seeds.workflowInterruptedNoticeText(seeds.workflowRunSeedFromSummary(s), DEFAULT_TUI_COPY)), interrupted: seeds.interruptedWorkflowNotices(summaries), appended: seeds.appendWorkflowInterruptedNotices([{ role: "user", content: "Hi" }], seeds.interruptedWorkflowNotices(summaries), DEFAULT_TUI_COPY), none: seeds.appendWorkflowInterruptedNotices([{ role: "user", content: "Hi" }], [], DEFAULT_TUI_COPY) });
for (const script of [{ list: summaries, replay: [{ e: 1 }] }, { list: summaries, replay: [] }, { list: summaries, replay: "fails" }, { list: summaries }, { list: "fails", replay: [{ e: 1 }] }, { list: [], replay: [{ e: 1 }] }, { replay: [{ e: 1 }] }, { list: [summaries[1]] }, {}, { list: summaries, replay: [{ e: 1 }], stop: "before replay" }, { list: summaries, replay: [{ e: 1 }], stop: "before list" }] as Any[]) {
  const trace: Any[] = [];
  const host = new Host();
  const messages = cell([{ role: "user", content: "Hi" }], (value) => trace.push(["messages", value]));
  const gate = async (name: string, value: Any) => { trace.push(name); await Promise.resolve(); if (script.stop === `before ${name.split(" ")[0]}`) stop(); if (value === "fails") throw new Error("no"); return value; };
  const input = { copy: DEFAULT_TUI_COPY, knownRunIds: () => new Set(["known"]),
    listWorkflowRuns: script.list === undefined ? undefined : () => gate("list", script.list),
    replayWorkflowRuns: script.replay === undefined ? undefined : (ask: Any) => gate(`replay ${[...ask.excludeRunIds]}`, script.replay),
    replay: (value: Any) => trace.push(["replayed", value]), seed: (value: Any) => trace.push(["seeded", value]), setMessages: messages.set };
  const stop = () => { trace.push("unmount"); host.slots.forEach((slot) => slot.stop?.()); };
  host.render(() => seeds.useWorkflowRunSeeding(input));
  host.render(() => seeds.useWorkflowRunSeeding({ ...input }));
  await new Promise((r) => setTimeout(r, 5));
  out("seeding", { script, trace });
}

// ---- app-file-mentions.ts ----
const mentions = await src("app-file-mentions.ts");
for (const [text, cursor] of [["@", undefined], ["@src/a", undefined], ["see @src/a", undefined], ["see @src/a b", undefined], ["see @src/a b", 10], ["x@y", undefined], ["a @b @c", undefined], ["a @b @c", 4], ["@a", 0], ["@a", 99], ["@a", -4], ["@a", Number.NaN], ["", undefined], ["\ud83d\ude00 @\u00e9", undefined], ["a\u00a0@b", undefined], ["a\u200b@b", undefined]] as Any[])
  out("activeMention", { text, cursor: cursor === undefined ? null : Number.isNaN(cursor) ? "NaN" : cursor, active: mentions.resolveActiveFileMention(text, cursor) ?? null });
const paths = Array.from({ length: 10 }, (_, i) => ({ kind: i % 3 ? "file" : "directory", path: `p${i}` }));
for (const [count, selected, max] of [[10, 0, 8], [10, 7, 8], [10, 8, 8], [10, 99, 8], [3, 1, 8], [0, 4, 8], [10, 2, 0]]) out("mentionWindow", { count, selected, max, window: mentions.visibleFileMentionWindow(paths.slice(0, count), selected, max) });
out("cursorOffset", [mentions.promptEditorCursorOffset(null, 7), mentions.promptEditorCursorOffset({ cursorOffset: 3 }, 7), mentions.promptEditorCursorOffset({ get cursorOffset() { throw new Error("stale"); } }, 7), mentions.FILE_MENTION_VISIBLE_COUNT]);
const mentionScript = async (label: string, steps: Any[], more: Any = {}) => {
  const trace: Any[] = [];
  const host = new Host();
  const asks: Any[] = [];
  const attachments = cell([], (value) => trace.push(["attachments", value]));
  const options: Any = { busy: false, draft: "", editorRef: { current: null }, nextAttachmentIdRef: { current: 4 },
    listWorkspacePathSuggestions: (request: Any) => { trace.push(["ask", request.token, request.limit]); return new Promise((yes, no) => asks.push({ yes, no, request })); },
    setDraftAttachments: attachments.set, setDraftValue: (value: string) => { trace.push(["draft", value]); options.draft = value; },
    setSlashSelection: (value: Any) => trace.push(["slash", value ?? null]), setStatus: (value: string) => trace.push(["status", value]), ...more };
  const states: Any[] = [];
  let controller: Any;
  for (const step of steps) {
    if (step.draft !== undefined) options.draft = step.draft;
    if (step.busy !== undefined) options.busy = step.busy;
    if (step.provider === false) options.listWorkspacePathSuggestions = undefined;
    if (step.answer) { asks[step.answer.ask].yes({ items: step.answer.items, truncated: step.answer.truncated ?? false }); await new Promise((r) => setTimeout(r, 1)); }
    if (step.fail) { asks[step.fail.ask].no(step.fail.text ? step.fail.text : new Error(step.fail.message)); await new Promise((r) => setTimeout(r, 1)); }
    let handled: Any = null;
    if (step.key) handled = controller.handleKey(key(step.key));
    controller = host.render(() => mentions.useFileMentionController(options));
    states.push({ handled, draft: options.draft, state: copyOf(controller.state), aborted: asks.map((ask) => ask.request.abortSignal.aborted) });
  }
  out("mentionController", { label, steps, states, trace });
};
const three = [{ kind: "directory", path: "src" }, { kind: "file", path: "src/a.ts" }, { kind: "file", path: "b.ts" }];
await mentionScript("complete a file, then a directory", [{ draft: "see @s" }, { answer: { ask: 0, items: three } }, { key: "down" }, { key: "tab" }, { draft: "see @src/a.ts @s" }, { answer: { ask: 1, items: three, truncated: true } }, { key: "up" }, { key: "return" }, { key: "x" }]);
await mentionScript("the same file twice", [{ draft: "@b" }, { answer: { ask: 0, items: [three[2]] } }, { key: "tab" }, { draft: "@b.ts @b" }, { answer: { ask: 1, items: [three[2]] } }, { key: "tab" }]);
await mentionScript("escape, then the same token, then another", [{ draft: "@s" }, { key: "escape" }, { draft: "@s" }, { draft: "@sr" }, { key: "down" }, { key: "return" }]);
await mentionScript("an old answer and a failure", [{ draft: "@a" }, { draft: "@ab" }, { answer: { ask: 0, items: three } }, { fail: { ask: 1, message: "no such directory" } }, { key: "return" }]);
await mentionScript("a failure that is a text", [{ draft: "@a" }, { fail: { ask: 0, text: "plain" } }]);
await mentionScript("busy, no mention, no provider", [{ draft: "@a", busy: true }, { busy: false }, { draft: "plain" }, { key: "up" }, { draft: "@a", provider: false }]);
await mentionScript("the selection stays inside a shorter list", [{ draft: "@s" }, { answer: { ask: 0, items: three } }, { key: "down" }, { key: "down" }, { key: "down" }, { busy: true }, { busy: false }, { answer: { ask: 1, items: three.slice(0, 1) } }]);

// ---- app-input-history.ts ----
const { useInputHistory } = await src("app-input-history.ts");
const historyRows = [{ text: "newest", attachments: [{ type: "file", path: "a.ts" }] }, { text: "older" }, { text: "" }, null];
for (const script of [["previous", "previous", "next", "next", "next"], ["previous", "previous", "previous", "previous"], ["next"], ["previous", "next"], ["fail", "previous"], ["previous", "previous", "fail", "next"], ["fail text"]] as string[][]) for (const source of [true, false]) {
  const trace: Any[] = [];
  const log = (name: string) => (value: Any) => trace.push([name, value ?? null]);
  let failing: Any = null;
  const refs: Any = { draftAttachmentsRef: { current: [{ id: 1, path: "d.ts", placeholder: "@d.ts", type: "file" }] }, draftRef: { current: "my draft" }, inputHistoryDraftAttachmentsRef: { current: undefined }, inputHistoryDraftRef: { current: undefined }, inputHistoryIndexRef: { current: 0 }, nextAttachmentIdRef: { current: 2 } };
  const cursor = cell(0, log("cursor"));
  const options = { recallPreviousInput: source ? async (skip: number) => { trace.push(["recall", skip]); if (failing) throw failing; return historyRows[skip] ?? null; } : undefined };
  const history: Any = new Host().render(() => useInputHistory({ copy: DEFAULT_TUI_COPY, ...refs, options, setDraftAttachments: (v: Any) => { refs.draftAttachmentsRef.current = v; log("attachments")(v); }, setDraftState: log("draftState"), setDraftValue: (v: string) => { refs.draftRef.current = v; log("draftValue")(v); }, setInputCursorToEndVersion: cursor.set, setSlashSelection: log("slash"), setStatus: log("status"), setStatusDetails: log("details") }));
  for (const step of script) {
    if (step.startsWith("fail")) { failing = step === "fail text" ? "plain" : new Error("no store"); if (step === "fail text") await history.recallPreviousInput(); continue; }
    await (step === "previous" ? history.recallPreviousInput() : history.recallNextInput());
  }
  out("inputHistory", { script, source, trace, refs: { index: refs.inputHistoryIndexRef.current, draft: refs.inputHistoryDraftRef.current ?? null, next: refs.nextAttachmentIdRef.current } });
}

// ---- app-result.ts ----
const { useTuiApplyResult } = await src("app-result.ts");
const usage = { cacheCreationInputTokens: 0, cacheReadInputTokens: 0, cacheReadTokens: 1, cacheWriteTokens: 0, inputTokens: 5, outputTokens: 6, modelRequestCount: 1, reasoningTokens: 0, totalTokens: 11, webFetchRequests: 0, webSearchRequests: 0 };
const selection = { title: "T", prompt: "Pick one.", emptyMessage: "None", items: [{ id: "a", command: "/a", primary: "A" }, { id: "b", command: "/b", primary: "B" }], selectedIndex: 9 };
for (const [result, preserve] of [
  [{ response: "Hi" }, false], [{ response: "Hi", turnId: "turn_1", traceId: "t1", usage, projection: { contextUsed: 7 }, model: "m2", mode: "plan" }, false],
  [{ response: "", selection, thoughtLevel: "high" }, false], [{ response: "", resetSessionProjection: true, thoughtLevel: undefined }, false],
  [{ response: "x", loginRequired: true, locale: "zh-CN" }, false], [{ response: "x", effortOptions: efforts, modelOptions: models, usage, turnId: "turn_2" }, true],
  [{ response: "x", projection: { contextUsed: -1, contextWindow: 100 } }, false], [{ response: "x", loginRequired: false }, false],
] as Any[]) for (const loginRequired of [false, true]) {
  const trace: Any[] = [];
  const log = (name: string) => (value: Any) => trace.push([name, value === undefined ? null : value]);
  const messages = cell([], (value) => trace.push(["messages", value.length]));
  const context = cell({ contextUsed: 1, contextWindow: 2 }, log("contextUsage"));
  const ids = new Set(["c1"]);
  const apply: Any = new Host().render(() => useTuiApplyResult({ fallback: { locale: "en-US", loginRequired, mode: "build", model: "m1" }, modifiedFileToolCallIds: ids,
    setActiveTurnId: log("activeTurnId"), setCacheStats: log("cacheStats"), setContextUsage: context.set, setEffortOptions: (v: Any) => trace.push(["effortOptions", v.length]), setLastEvent: log("lastEvent"), setLiveModelText: log("liveModelText"), setLocale: log("locale"), setLoginRequired: log("loginRequired"),
    setMessages: messages.set, setMode: log("mode"), setModel: log("model"), setModelOptions: (v: Any) => trace.push(["modelOptions", v.length]), setModifiedFiles: log("modifiedFiles"), setNetworkRequests: log("networkRequests"), setQueuedInputs: log("queuedInputs"),
    setSelection: (v: Any) => trace.push(["selection", v ? [v.title, v.filter, v.selectedIndex] : null]), setStatus: log("status"), setThoughtLevel: log("thoughtLevel"), setTodos: log("todos"), setTraceId: log("traceId"), setUsage: (v: Any) => trace.push(["usage", v ? v.totalTokens : null]) }));
  apply(result, preserve);
  out("applyResult", { result, hasThoughtLevel: "thoughtLevel" in result, preserve, loginRequired, trace, ids: ids.size });
}

// ---- app-selection-keyboard.ts, app-selection-panel.tsx: input and pending ----
const selecting = await src("app-selection-keyboard.ts");
const { SelectionPanel } = await src("app-selection-panel.tsx");
const { createSelectionState } = await src("app-selection-state.ts");
const items = [
  { id: "key", command: "/login key", primary: "API key", input: { primary: "Enter the key", secondary: "It stays here.", help: "Enter sends", mask: true, placeholder: "sk-...", status: "Type it.", emptyStatus: "A key, please.", clearStatus: "Gone.", cancelStatus: "No key.", submitStatus: "Checking." } },
  { id: "name", command: "/name", primary: "Name", input: { primary: "Enter a name", secondary: "findme" } },
  { id: "web", command: "/login web", primary: "Browser", pending: { primary: "Waiting", secondary: "In the browser", help: "Esc stops", status: "Opened.", cancelStatus: "Stopped." } },
  { id: "bare", command: "/bare", primary: "Bare", pending: { primary: "Waiting" } },
  { id: "off", command: "/off", primary: "Off", disabledReason: "Not now." },
];
const down = (n: number) => Array.from({ length: n }, () => key("down"));
const typed = (text: string) => [...text].map((c) => key(c, { sequence: c }));
for (const [label, keys] of [
  ["masked input", [key("return"), key("return"), ...typed("ab"), key("c", { shift: true, sequence: "C" }), key("backspace"), key("return")]],
  ["input cleared and left", [key("return"), ...typed("xy"), key("u", { ctrl: true }), key("space", { sequence: " " }), key("return"), key("escape"), key("escape")]],
  ["a paste, control keys", [key("return"), key("", { sequence: "\ud83d\ude00paste" }), key("left", { sequence: "\u001b[D" }), key("tab", { sequence: "\t" }), key("", { sequence: "a\u0007b" }), key("v", { meta: true, sequence: "v" }), key("backspace"), key("backspace"), key("backspace"), key("backspace"), key("backspace"), key("backspace")]],
  ["a long masked value", [key("return"), key("", { sequence: "0123456789012345678901234567" }), key("return")]],
  ["input with defaults", [...down(1), key("return"), key("return"), ...typed("a"), key("u", { ctrl: true }), ...typed(" n "), key("return")]],
  ["input with defaults, left", [...down(1), key("return"), key("escape")]],
  ["pending", [...down(2), key("return"), key("a"), key("return"), key("escape"), key("escape")]],
  ["pending with defaults", [...down(3), key("return"), key("escape")]],
  ["disabled", [...down(4), key("return")]],
  ["the filter reads the input's texts", [...typed("findme"), key("return")]],
] as Any[]) {
  const trace: Any[] = [];
  const state = cell(createSelectionState({ title: "Login", prompt: "How?", emptyMessage: "None", items }));
  const shown = () => ({ filter: state.value?.filter ?? null, selectedIndex: state.value?.selectedIndex ?? null, input: copyOf(state.value?.input), pending: copyOf(state.value?.pending), display: state.value?.input ? selecting.selectionInputDisplayValue(state.value.input) : null,
    rows: state.value ? textRowsOf(expand(React.createElement(SelectionPanel, { selection: state.value, contentWidth: 40 }))) : null });
  const states: Any[] = [];
  for (const k of keys) {
    if (!state.value) break;
    selecting.handleSelectionKey(k, state.value, state.set, (status: string) => trace.push(["status", status]), async (value: string, options: Any) => { trace.push(["submit", value, options === undefined ? null : { abortStatus: options.abortStatus ?? null, preserveSelection: options.preserveSelection ?? null }]); }, () => trace.push(["cancelPending"]));
    states.push(shown());
  }
  out("selectionKeys", { label, keys, trace, states });
}
function textRowsOf(nodes: Any[]): Any[] {
  return nodes.flatMap((node) => (typeof node === "string" ? [] : node.type === "text" ? [[node.children.join(""), node.props.style?.fg ?? null]] : textRowsOf(node.children)));
}
out("selectionItems", items);

// ---- app-sidebar-layout.ts, app-sidebar-api.tsx, app-sidebar.tsx ----
const layout = await src("app-sidebar-layout.ts");
out("sidebarConstants", [layout.SIDEBAR_WIDTH, layout.SIDEBAR_HORIZONTAL_PADDING_COLUMNS, layout.SIDEBAR_CONTENT_WIDTH, layout.SIDEBAR_OVERLAY_BACKGROUND.toInts(), layout.DEFAULT_SIDEBAR_STATE]);
for (const width of [80, 120, 120.9, 121, 200]) for (const preference of ["auto", "hidden"]) for (const narrowOverlayOpen of [true, false]) {
  const state = { ...layout.DEFAULT_SIDEBAR_STATE, narrowOverlayOpen, preference };
  out("sidebarLayout", { width, preference, narrowOverlayOpen, layout: layout.sidebarLayoutForTerminal(width, state), toggled: layout.toggleSidebarState(state, width) });
}
for (const width of [80, 140.5]) {
  const host = new Host({ width, height: 40 });
  const states: Any[] = [];
  for (const act of ["", "toggle", "toggle", "section mcp", "section mcp", "toggle", "section todos"]) {
    let controller: Any = host.render(() => layout.useSidebarController());
    const answer = act === "toggle" ? controller.toggleSidebar() : act ? controller.toggleSidebarSection(act.split(" ")[1]) : null;
    controller = host.render(() => layout.useSidebarController());
    states.push({ act, answer, layout: controller.layout, sections: controller.sections, terminalWidth: controller.terminalWidth });
  }
  out("sidebarController", { width, states });
}
const { ApiSection } = await src("app-sidebar-api.tsx");
const request = (id: string, more: Any = {}) => ({ id, method: "post", requestId: id, source: "model", startedAt: "s", updatedAt: "u", status: "complete", url: "http://x/v1/chat/completions", ...more });
const uuid = "0a1b2c3d-1111-2222-3333-444455556666";
const requests = [request("1", { durationMs: 1234 }), request("2", { status: "pending", provider: "local", model: "m", url: "local/m" }), request("3", { status: "error", statusCode: 503, durationMs: 5, provider: uuid, model: "big", url: `${uuid}/big` }), request("4", { status: "error", provider: uuid, url: `${uuid} chat` }), request("5", { provider: "local", url: "local" }), request("6", { provider: "local", url: "other" }), request("7", { method: "averyveryverylongmethodnamethatfillstherow", durationMs: 61000 })];
const styled = (nodes: Any[]): Any[] => nodes.flatMap((node) => (typeof node === "string" ? [] : node.type === "text" ? [[node.children.join(""), node.props.style?.fg ?? node.props.fg ?? null, node.props.style?.attributes ?? node.props.attributes ?? null]] : styled(node.children)));
for (const [expanded, list, withUsage] of [[true, [], false], [true, requests.slice(0, 5), true], [true, [requests[6], requests[5], ...requests.slice(0, 5)], true], [false, requests, true]] as Any[]) out("apiSection", { expanded, requests: list, usage: withUsage ? { ...usage, modelRequestCount: 3, webFetchRequests: 1, webSearchRequests: 2 } : null, rows: styled(expand(ApiSection({ copy: DEFAULT_TUI_COPY, expanded, networkRequests: list, usage: withUsage ? { ...usage, modelRequestCount: 3, webFetchRequests: 1, webSearchRequests: 2 } : undefined }))) });
const { Sidebar } = await src("app-sidebar.tsx");
const base = { busy: false, contextUsage: {}, draft: "", lastEvent: "idle", messageCount: 0, mode: "build", model: "local/m1", modifiedFiles: [], networkRequests: [], status: "Ready.", statusDetails: [], thoughtLevel: "high", todos: [] };
const full = { ...base, busy: true, activeTurnId: "turn_123", cacheStats: { cacheReadTokens: 4, lastCacheHit: true }, contextUsage: { contextUsed: 1500, contextWindow: 6000 }, draft: "a \ud83d\ude00", lastError: "The provider said no and a lot more than fits in one row of it", lastEvent: "turn turn_123 with a long name that is cut", messageCount: 12, statusDetails: ["first detail", "second detail", "third"], traceId: "trace-1", usage: { ...usage, inputTokens: 2000, cacheReadTokens: 500, cacheWriteTokens: 7, outputTokens: 30, reasoningTokens: 3, totalTokens: 2030 }, workspaceDirectory: "/home/someone/projects/a-rather-long-directory-name", workspaceGitBranch: "main", todos: [{ content: "one", status: "completed", priority: "medium" }, { content: "two", status: "in_progress", priority: "medium" }], modifiedFiles: [{ filePath: "src/a.ts", additions: 3, deletions: 1 }], networkRequests: requests.slice(0, 2), mcpStatus: { loading: false, servers: { near: { status: "connected", transport: "stdio", toolCount: 2 } } } };
const { McpSection } = await src("app-sidebar-mcp.tsx");
const server = (status: string, more: Any = {}) => ({ status, transport: "stdio", toolCount: 1, ...more });
const many = { zeta: server("connected", { toolCount: 12 }), Alpha: server("connecting"), beta: server("failed", { error: "spawn no-such-program ENOENT and then some more words" }), "a-long-server-name": server("untrusted", { transport: "http", toolCount: 0 }), gamma: server("disabled"), delta: server("connected") };
for (const [expanded, mcpStatus] of [[true, { loading: true, servers: {} }], [true, { loading: false, servers: {} }], [true, { loading: false, servers: {}, error: "The list could not be read." }], [true, { loading: true, servers: { one: server("connected") } }], [true, { loading: false, servers: many, error: "late" }], [false, { loading: false, servers: many }]] as Any[])
  out("mcpSection", { expanded, mcpStatus, rows: styled(expand(McpSection({ copy: DEFAULT_TUI_COPY, expanded, mcpStatus }))) });
const { ModifiedFilesSection } = await src("app-sidebar-modified-files.tsx");
const changed = Array.from({ length: 8 }, (_, i) => ({ filePath: i === 1 ? "src/a/very/long/path/to/a/file/name.ts" : `f${i}.ts`, additions: i === 2 ? 1234567 : i, deletions: i === 3 ? 98765 : i * 10 }));
for (const [expanded, count] of [[true, 0], [true, 6], [true, 8], [false, 8]] as Any[]) out("modifiedFilesSection", { expanded, files: changed.slice(0, count), rows: styled(expand(ModifiedFilesSection({ copy: DEFAULT_TUI_COPY, expanded, files: changed.slice(0, count) }))) });
const cases: Any[] = [["plain", base, {}], ["developer", base, { developerMode: true, version: "1.2.3" }], ["full", full, { version: "9.9.9" }], ["full developer", full, { developerMode: true }],
  ["folded", full, { developerMode: true, sectionExpansion: { subagents: false, apis: false, mcp: false, modifiedFiles: false, todos: false } }],
  ["cache miss", { ...base, cacheStats: { lastCacheHit: false }, contextUsage: { contextUsed: 9 } }, { developerMode: true }], ["window only", { ...base, contextUsage: { contextWindow: 9 }, usage: { ...usage, inputTokens: 0 }, model: "bare" }, { developerMode: true }], ["window zero", { ...base, contextUsage: { contextUsed: 5, contextWindow: 0 }, workspaceDirectory: "/w" }, { developerMode: true }]];
for (const [label, state, more] of cases) out("sidebar", { label, state, more, rows: styled(expand(React.createElement(Sidebar, { ...state, ...more }))) });

writeFileSync(`${process.cwd()}/lanes/t18/tui_helpers_probe.out`, `${lines.join("\n")}\n`);
console.log(`tui_helpers_probe: ${lines.length} lines`);
process.exit(0);
