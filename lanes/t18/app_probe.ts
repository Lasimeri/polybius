// Lane t18 run 23, item 3 (the record; the port is run 24's): app.tsx of the original, `TuiApp`.
//   states   the names of all state slots in the order of the hooks, with their first values
//   app      one script: {label, given, rows}; a row is {step, trace, state}
//   view     as "app", with AppView drawn from the props: its mouse, its sidebar, its MCP servers
//   frame    TuiApp under the original's test renderer: the screen after each typed text or key
// A row of "app": `step` is what was done. `trace` holds, in order, every call of a state setter
// (["set", slot, new value], ["keep", slot] when the value stayed the same object) and every call
// of an option (["call", name, ...arguments]); ["consumed"] is a key's preventDefault. `state`
// holds what TuiApp gives AppView, only the members that differ from the row before (null: gone).
// TuiApp runs under the hook runtime of react_probe.ts. InputPane is not drawn there, so the
// probe does its part: the editor takes over a changed draft, with the cursor at its end.
// Promises of the options wait for a step "answer" or "fail". The clock is the step's `at`.
// Writes lanes/t18/app_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes).
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/app_probe.ts [OUT]
// With OUT the record is written there instead, to be compared first (compare_records.ts).
import "./home_guard.ts";
import { useWebWorker, waiting } from "./highlighter.ts";
import { writeFileSync } from "node:fs";
import { Host, React, TUI } from "./react_probe.ts";
type Any = any;
const { act } = React as Any;
const { testRender } = await import(`${TUI}/../../../../node_modules/@mbears/opentui-react/test-utils.js`);
const { TuiApp } = await import(`${TUI}/src/app.tsx`);
const { AppView } = await import(`${TUI}/src/app-view.tsx`);
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const masked = (text: string) => text.replace(/local-(user|compact)-\d+/g, "local-$1-N");
const plain = (value: Any): Any => {
  if (value === undefined || typeof value === "function") return null;
  if (value instanceof Map) return Object.fromEntries([...value].map(([key, one]) => [key, plain(one)]));
  if (value instanceof Set) return [...value];
  if (value instanceof AbortSignal) return value.aborted ? "aborted signal" : "signal";
  if (value instanceof Date) return "date";
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).filter(([, one]) => one !== undefined && typeof one !== "function").map(([key, one]) => [key, plain(one)]));
  return value;
};
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(masked(JSON.stringify(plain(value))))}`);

const slots = [
  "themeSync.terminalThemeMode", "messages", "draft", "draftAttachments", "busy", "mode", "model", "thoughtLevel", "locale", "lastEvent", "lastError", "loginRequired", "status", "statusDetails", "traceId", "activeTurnId",
  "contextUsage", "cacheStats", "usage", "todos", "networkRequests", "modifiedFiles", "liveModelText", "queuedInputs", "selection", "slashSelection", "approvalQueue", "inputCursorToEndVersion",
  "workflowRuns.mirror", "workflowRuns.expandedRunIds", "terminalDimensions", "sidebar.state", "subagents.directory", "subagents.directoryError", "subagents.selected", "subagents.transcript", "subagents.loading", "subagents.error",
  "effortOptions", "effortCommand.selection", "modelCommand.modelOptions", "modelCommand.selection", "modeCommand.selection", "fileMentions.state",
];

/** The hook runtime with a keyboard, names for the state slots, and a trace of their setters. */
class AppHost extends Host {
  handler: Any;
  resize: Any;
  trace: Any[] = [];
  names = new Map<Any, Any>();
  first: Any[] = [];
  dispatcher(): Any {
    const made = super.dispatcher();
    return { ...made,
      useState: (initial: Any) => {
        const [value, raw] = made.useState(initial);
        if (!this.names.has(raw)) {
          const name = slots[this.first.length] ?? `slot ${this.first.length}`;
          this.first.push([name, plain(value)]);
          this.names.set(raw, (action: Any) => raw((before: Any) => {
            const next = typeof action === "function" ? action(before) : action;
            this.trace.push(Object.is(before, next) ? ["keep", name] : ["set", name, plain(next)]);
            return next;
          }));
        }
        return [value, this.names.get(raw)];
      },
      useEffectEvent: (fn: Any) => { const slot = this.slot(() => ({})); slot.fn = fn; slot.run ??= (...a: Any[]) => slot.fn(...a); return slot.run; },
      useContext: (context: Any) => {
        const value = context._currentValue;
        if (value && !("renderer" in value && value.renderer === null)) return value;
        return { renderer: { ...this.dimensions, on: (name: string, run: Any) => { if (name === "resize") this.resize = run; }, off() {} }, keyHandler: { on: (_: string, run: Any) => { this.handler = run; }, off() {} } };
      } };
  }
}

const properties = { inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false }, outputFormat: { supportsText: true } };
const models = ["m1", "m2"].map((modelId) => ({ ref: { providerId: "local", modelId }, label: modelId.toUpperCase(), properties }));
const base = {
  initialMode: "build", initialModel: "local/m1", initialThoughtLevel: "low", noColor: true, workspaceDirectory: "/w", modelOptions: models, effortOptions: [{ id: "low", label: "Low" }, { id: "high", label: "High" }],
  slashCommands: [["help", "Help"], ["model", "Choose a model"], ["mode", "Choose a mode"]].map(([name, summary]) => ({ name, summary, usage: `/${name}` })),
};
const choice = (placement?: string) => ({ title: "Pick one", prompt: "Which?", emptyMessage: "None.", items: [{ id: "i1", primary: "First", command: "/first", keywords: [] }, { id: "i2", primary: "Second", command: "/second", keywords: [] }], ...(placement ? { placement } : {}) });
const event = (id: string, type: string, payload: Any, sessionId = "s1", more: Any = {}) => ({ id, sessionId, type, timestamp: "1970-01-01T00:00:00.000Z", traceId: "t", sequenceNumber: 1, payload, ...more });
const request = (requestId: string) => ({ requestId, sessionId: "s1", turnId: "u", traceId: "t", toolCallId: "c1", toolName: "Bash", input: { command: "echo one" }, mode: "build", ruleId: "r", reason: "Tool has side effects", riskLevel: "medium", requestedAt: new Date(0) });
const child = { childSessionId: "sess_child", subagentType: "Explore", title: "Look around", status: "running" };

async function script(label: string, given: Any, steps: Any[]) {
  const host = new AppHost(given.dimensions);
  const say = (...row: Any[]) => host.trace.push(row.map(plain));
  const waiting: Any[] = [];
  const sinks: Any = {};
  let last: Any;
  /** An option that answers when a step tells it to. */
  const asked = (name: string) => (...args: Any[]) => {
    const shown = args.map((one) => (one && typeof one === "object" && ("onEvent" in one || "abortSignal" in one) ? { ...Object.fromEntries(Object.entries(one).filter(([, value]) => typeof value !== "function")), callbacks: Object.keys(one).filter((key) => typeof one[key] === "function") } : one));
    say("call", name, ...shown);
    const turn = args.find((one) => typeof one?.onEvent === "function");
    if (turn) last = turn;
    return new Promise((resolve, reject) => waiting.push({ name, resolve, reject }));
  };
  const source = (name: string) => (sink: Any) => { say("call", "subscribeSessionEvents", name); sinks[name] = sink; return () => { say("call", "unsubscribe", name); sinks[name] = undefined; }; };
  const make = (more: Any): Any => {
    const { asks = [], events, themes, ...plainOptions } = more;
    const themed = themes ? {
      subscribeThemeMode: (own: Any) => { say("call", "subscribeThemeMode"); listener = own; return () => say("call", "unsubscribeThemeMode"); },
      setTerminalBackgroundColor: (color: string) => say("call", "setTerminalBackgroundColor", color),
    } : {};
    return { ...base, ...plainOptions, ...themed, submitPrompt: asked("submitPrompt"), ...Object.fromEntries(asks.map((name: string) => [name, asked(name)])), ...(events ? { subscribeSessionEvents: source(events), getMainSessionId: () => main } : {}) };
  };
  let listener: Any;
  let main = "s1";
  let options = make(given.options ?? {});
  let copyable = given.copyable === true;
  let props: Any;
  const editor: Any = {
    plainText: "", cursorOffset: 0, focused: true, focus: () => say("call", "editor.focus"), setText(text: string) { this.plainText = text; }, gotoBufferEnd() { this.cursorOffset = this.plainText.length; },
    get logicalCursor() { return { row: 0, col: this.cursorOffset, offset: this.cursorOffset }; }, insertText(text: string) { this.plainText = this.plainText.slice(0, this.cursorOffset) + text + this.plainText.slice(this.cursorOffset); this.cursorOffset += text.length; },
    deleteRange(startRow: number, start: number, endRow: number, end: number) { this.plainText = this.plainText.slice(0, start) + this.plainText.slice(end); this.cursorOffset = start; },
  };
  const appProps = { copySelection: asked("copySelection"), hasCopyableSelection: () => copyable, onExit: (code: number) => say("call", "onExit", code) };
  // "view" scripts: AppView is drawn too, under a hook runtime of its own; its long timers wait for a step "tick".
  const viewHost = new Host(given.dimensions);
  const timers = new Map<number, Any>();
  let shell: Any;
  let clock = 0;
  let nextTimer = -1;
  const real = [globalThis.setTimeout, globalThis.clearTimeout] as Any[];
  if (given.view) {
    (globalThis as Any).setTimeout = (run: Any, ms: number, ...more: Any[]) => {
      if (!(ms >= 1000)) return real[0](run, ms, ...more);
      timers.set(nextTimer, { due: clock + ms, run });
      return nextTimer--;
    };
    (globalThis as Any).clearTimeout = (id: Any) => { if (!timers.delete(id)) real[1](id); };
  }
  const draw = async () => {
    for (let round = 0; round < 6; round++) {
      props = (host.render(() => TuiApp({ ...appProps, options })) as Any).props;
      if (given.view) shell = (viewHost.render(() => AppView(props)) as Any).props;
      props.editorRef.current = given.noEditor ? null : editor;
      if (editor.plainText !== props.draft) { editor.plainText = props.draft; editor.cursorOffset = props.draft.length; }
      await new Promise((done) => setTimeout(done, 1));
    }
  };
  const shown = (): Any => {
    const { options: _o, copy, editorRef: _e, subagents, ...rest } = props;
    const state = plain(rest);
    for (const key of Object.keys(state)) if (typeof rest[key] === "function") delete state[key];
    state.copy = ["en-US", "zh-CN"].find((locale) => getZCodeCopy(locale).tui === copy) ?? "other";
    state.subagents = plain({ selected: subagents.selected?.childSessionId, loading: subagents.loading, error: subagents.error });
    state.approvalQueue = rest.approvalQueue.map((one: Any) => [one.request.requestId, one.selectedDecision]);
    if (given.view && shell.sidebar) state.mcpStatus = plain(shell.sidebar.props.mcpStatus);
    return state;
  };
  let before: Any = {};
  const rows: Any[] = [];
  const row = async (step: Any, run: () => Any) => {
    host.trace = [];
    const real = Date.now;
    Date.now = () => step?.at ?? 0;
    try { await run(); await draw(); } finally { Date.now = real; }
    const now = shown();
    const state: Any = {};
    for (const key of new Set([...Object.keys(before), ...Object.keys(now)])) if (JSON.stringify(before[key]) !== JSON.stringify(now[key])) state[key] = now[key] ?? null;
    before = now;
    rows.push({ step, trace: host.trace, state });
  };
  await row(null, () => {});
  for (const step of steps) await row(step, () => {
    if (step.type !== undefined) { editor.plainText = step.type; editor.cursorOffset = step.type.length; props.setDraftValue(step.type); }
    if (step.submit !== undefined) props.submitValue(step.submit);
    if (step.key) host.handler({ eventType: "press", ctrl: false, shift: false, meta: false, option: false, sequence: "", ...step.key, preventDefault: () => say("consumed"), stopPropagation() {} });
    if (step.emit) sinks[step.source ?? "a"]?.(step.emit);
    if (step.turnEvent) last.onEvent(step.turnEvent);
    if (step.permission) void last.requestPermission(request(step.permission)).then((answer: Any) => say("call", "permission answered", step.permission, answer.decision));
    if (step.open) props.subagents.open(child);
    if (step.section) props.toggleSidebarSection(step.section);
    if (step.copyCurrent) say("call", "copyCurrentSelection gave", props.copyCurrentSelection());
    if (step.copyable !== undefined) copyable = step.copyable;
    if (step.options) options = make(step.options);
    if (step.width) host.resize(step.width, 40);
    if (step.theme) listener(step.theme);
    if (step.main) main = step.main;
    if (step.loadMore) void props.subagents.loadMore();
    if ("answer" in step || step.fail) {
      const at = waiting.findIndex((one) => one.name === step.to);
      if (at < 0) return say("nobody waits", step.to);
      const [one] = waiting.splice(at, 1);
      if (step.fail) one.reject(new Error(step.fail)); else one.resolve(step.answer);
    }
    if (step.mouseUp) shell.onMouseUp();
    if (step.openInSidebar) shell.sidebar.props.onOpenSubagent(child);
    if (step.tick !== undefined) {
      clock = step.tick;
      for (const [id, timer] of [...timers]) if (timer.due <= clock) { timers.delete(id); timer.run(); }
    }
    if (step.end) for (const slot of [...viewHost.slots, ...host.slots]) { slot.stop?.(); slot.stop = undefined; }
  });
  [globalThis.setTimeout, globalThis.clearTimeout] = real as Any;
  out(given.view ? "view" : "app", { label, given, rows });
  return host.first;
}

const key = (name: string, more: Any = {}) => ({ key: { name, ...more } });
const ctrl = (name: string, at = 0) => ({ key: { name, ctrl: true }, at });
const result = { response: "Resumed.", mode: "plan", model: "local/m2", thoughtLevel: "high", sessionId: "s1", effortOptions: [{ id: "max", label: "Max" }], modelOptions: [models[1]] };
const answered = { to: "submitPrompt", answer: { response: "Done." } };

// ---- the first draw ----
const first = await script("defaults", {}, [{ end: true }]);
out("states", first);
await script("nothing given", { options: { initialMode: undefined, initialModel: undefined, initialThoughtLevel: undefined, modelOptions: undefined, effortOptions: undefined, slashCommands: undefined } }, [{ type: "/" }, { type: "/model " }]);
await script("a login is required", { options: { loginRequired: true } }, []);
await script("another language", { options: { locale: "zh-CN", loginRequired: true } }, [{ submit: "" }]);
await script("a first result", { options: { initialResult: result, loginRequired: true } }, [{ type: "/model " }, { type: "/effort " }]);
await script("a first result with a selection", { options: { initialResult: { response: "", loginRequired: false, selection: choice() }, loginRequired: true } }, [key("down"), key("return"), { to: "submitPrompt", answer: { response: "Taken." } }]);
await script("a first result with a composer selection", { options: { initialResult: { response: "", selection: choice("composer") } } }, [key("escape")]);

// ---- the draft and the panels ----
const drafts = ["/", "/mo", "/model ", "/effort ", "/mode ", "/model ", "/mode ", "/effort ", "/", "plain", ""];
await script("each panel after the other", {}, drafts.map((type) => ({ type })));
for (const [label, type, submit] of [["the command panel", "/", "/"], ["the model panel", "/model ", "/model "], ["the effort panel", "/effort ", "/effort "], ["the mode panel", "/mode ", "/mode "]] as const) {
  await script(label, {}, [{ type }, key("down"), key("down"), key("up"), key("tab"), key("escape"), { type }, key("down"), { submit }, answered]);
}
await script("a chosen mode", { options: { asks: ["setMode"] } }, [key("tab", { shift: true }), { to: "setMode", answer: { mode: "plan" } }, key("tab", { shift: true }), { to: "setMode", answer: { mode: "yolo", response: "Now yolo." } }, key("tab", { shift: true }), { to: "setMode", fail: "It broke" }]);
await script("no mode switch", {}, [key("tab", { shift: true })]);
await script("a file mention", { options: { asks: ["listWorkspacePathSuggestions"] } }, [{ type: "@a" }, { to: "listWorkspacePathSuggestions", answer: { items: [{ kind: "file", path: "src/a.rs" }, { kind: "directory", path: "src" }], truncated: false } }, key("down"), key("up"), key("return"), { type: "" }, { type: "/ @b" }, { to: "listWorkspacePathSuggestions", fail: "No access" }, key("escape")]);
await script("an image", { options: { asks: ["readClipboardImage"] } }, [{ type: "Look" }, ctrl("v"), { to: "readClipboardImage", answer: { dataUrl: "data:image/png;base64,AA==", mediaType: "image/png" } }, { type: "Look here" }, ctrl("v"), { to: "readClipboardImage", answer: { dataUrl: "data:image/png;base64,AA==", mediaType: "image/png" } }, { submit: "Look here [Image 2]" }, answered, ctrl("v"), { to: "readClipboardImage", answer: null }]);
await script("no history while a draft stands", { options: { asks: ["recallPreviousInput"] } }, [{ type: "now" }, key("up")]);
await script("the history", { options: { asks: ["recallPreviousInput"] } }, [key("up"), { to: "recallPreviousInput", answer: { text: "/mode older" } }, key("up"), { to: "recallPreviousInput", answer: { text: "oldest" } }, key("down"), { to: "recallPreviousInput", answer: { text: "/mode older" } }, key("down"), { type: "typed" }]);

// ---- a turn ----
const live = event("e1", "turn_started", {}, "s1", { turnId: "t1" });
const text = event("e2", "model_streaming", { kind: "text_delta", delta: "Work", assistantMessageId: "x1" });
await script("a turn", { options: { events: "a" } }, [{ type: "Hello" }, { submit: "Hello" }, { turnEvent: live }, { emit: live }, { emit: text }, { turnEvent: text }, { emit: event("e3", "assistant_message", { content: "Working", messageId: "x1" }) }, { emit: event("e4", "turn_started", {}, "sess_other") }, { emit: event("e5", "turn_complete", { response: "Working" }) }, { to: "submitPrompt", answer: { response: "Working" } }]);
await script("a failed turn", {}, [{ submit: "Hello" }, { to: "submitPrompt", fail: "It broke" }, { submit: "" }]);
await script("a stopped turn", {}, [{ submit: "Hello" }, key("escape"), { to: "submitPrompt", fail: "aborted" }]);
await script("input during a turn", { options: { asks: ["sendInput"], events: "a" } }, [{ submit: "Hello" }, { turnEvent: live }, { type: "More" }, { submit: "More" }, { to: "sendInput", answer: { kind: "queued", pendingInputId: "p1", queueLength: 1, turnId: "t1" } }, { emit: event("e6", "turn_steer_drained", { pendingInputIds: ["p1"] }) }, answered]);
await script("an answer that changes the screen", {}, [{ submit: "/resume" }, { to: "submitPrompt", answer: { ...result, locale: "zh-CN", resetSessionProjection: true } }, { type: "/model " }]);
for (const placement of [undefined, "composer"]) await script(`an answer with a selection, ${placement ?? "no place"}`, {}, [{ submit: "/pick" }, { to: "submitPrompt", answer: { response: "", selection: choice(placement) } }, key("down"), { type: "/model " }, key("escape"), key("escape"), key("escape")]);
await script("permissions", {}, [{ submit: "Hello" }, { permission: "p1" }, { permission: "p2" }, key("down"), key("up"), key("return"), key("escape"), answered]);
await script("a permission and a stop", {}, [{ submit: "Hello" }, { permission: "p1" }, ctrl("c"), { to: "submitPrompt", fail: "aborted" }]);

// ---- the rest of the keyboard, the sidebar, the options ----
await script("leaving", {}, [{ type: "draft" }, ctrl("c"), ctrl("c", 10), ctrl("c", 3_000), ctrl("c", 3_500)]);
await script("copying", { copyable: true }, [ctrl("c"), { to: "copySelection", answer: { kind: "copied", characterCount: 3 } }, { copyCurrent: true }, { to: "copySelection", answer: { kind: "empty" } }, { copyable: false }, { copyCurrent: true }]);
for (const width of [80, 160]) await script(`the sidebar at ${width} columns`, { dimensions: { width, height: 40 } }, [ctrl("x"), key("b"), ctrl("x"), key("b"), { section: "mcp" }, ctrl("x"), key("m")]);
await script("a subagent", { options: { asks: ["readSubagentTranscript"], events: "a" } }, [{ type: "draft" }, { open: true }, key("x"), { to: "readSubagentTranscript", answer: { sessionId: "sess_child", sequenceNumber: 0, messages: [], events: [], replayMessageIds: [] } }, key("escape")]);
await script("other options", { options: { events: "a" } }, [{ options: { events: "b", modelOptions: [models[1]], effortOptions: [], slashCommands: [] } }, { type: "/model " }, { type: "/effort " }, { type: "/" }, { emit: live }, { source: "b", emit: live }, { end: true }]);

// ---- run 24: what the scripts above leave out ----
const image = { dataUrl: "data:image/png;base64,AA==", mediaType: "image/png" };
await script("the history over an attachment", { options: { asks: ["readClipboardImage", "recallPreviousInput"] } }, [ctrl("v"), { to: "readClipboardImage", answer: image }, key("up"), { to: "recallPreviousInput", answer: { text: "older", attachments: [{ type: "file", path: "a.ts" }] } }, key("down"), key("up"), { type: "typed meanwhile" }, { to: "recallPreviousInput", answer: { text: "late" } }, { type: "" }, key("up"), { to: "recallPreviousInput", answer: null }, key("up"), { to: "recallPreviousInput", fail: "No store" }]);
const run = (id: string, runId: string, toolCallId: string) => event(id, "dynamic_workflow_run_progress", { runId, toolCallId, sequence: 1, eventType: "run-started", payload: {} });
await script("workflow cards", { options: { events: "a", asks: ["listWorkflowRuns", "replayWorkflowRuns"] } }, [{ to: "replayWorkflowRuns", answer: [{ runId: "r1", toolCallId: "c1", sequence: 0, eventType: "run-started", payload: {} }] }, { to: "listWorkflowRuns", answer: [{ runId: "r1", status: "stopped", label: "Build", updatedAt: 5, resumable: true }] }, key("+", { sequence: "+" }), key("-", { sequence: "-" }), { emit: run("w1", "r2", "c2") }, key("+", { sequence: "+" }), { type: "a" }, key("+", { sequence: "+" })]);
await script("a compaction again", {}, [ctrl("r"), { submit: "/compact keep" }, ctrl("r"), { to: "submitPrompt", fail: "It broke" }, ctrl("r"), { to: "submitPrompt", answer: { response: "Compacted." } }]);
await script("the screen's facts at the submit", { options: { asks: ["setMode"] } }, [{ submit: "Hello" }, key("tab", { shift: true }), { to: "setMode", answer: { mode: "plan" } }, answered]);
const ended = { childSessionId: "sess_old", subagentType: "Explore", title: "Done", status: "success" };
const directory = (revision: number, running: Any[], items: Any[], nextCursor?: string) => ({ revision, childSessionIds: [...running, ...items].map((one) => one.childSessionId), running, ended: { total: 2, items, ...(nextCursor ? { nextCursor } : {}) } });
await script("the subagents' directory", { options: { events: "a", asks: ["readSubagents", "readSubagentTranscript"] } }, [{ to: "readSubagents", answer: directory(1, [child], [], "next") }, { open: true }, { loadMore: true }, { to: "readSubagents", answer: directory(1, [], [ended]) }, { emit: event("d1", "turn_started", {}, "sess_child") }, { to: "readSubagents", fail: "No list" }, { main: "s2", type: "x" }, { to: "readSubagents", answer: directory(2, [], []) }, { to: "readSubagentTranscript", fail: "Too late" }, { open: true }, { options: { events: "b", asks: ["readSubagents"] } }, { to: "readSubagentTranscript", fail: "Too late" }, { to: "readSubagents", answer: directory(3, [child], []) }]);
await script("another width", {}, [{ width: 160 }, { width: 80 }, ctrl("x"), key("b"), { width: 160 }]);
await script("the terminal's theme", { options: { themes: true, theme: "auto", initialThemeMode: "dark" } }, [{ theme: "light" }, { theme: "light" }, { options: { themes: true, theme: "dark" } }, { theme: "dark" }, { end: true }]);
await script("the models' catalog", { options: { asks: ["listModelOptions"], modelOptions: [] } }, [{ type: "/model " }, { to: "listModelOptions", answer: models }, { type: "x" }, { type: "/model " }, { type: "" }, { to: "listModelOptions", answer: [] }, { type: "/model " }, { to: "listModelOptions", fail: "No catalog" }]);
await script("other options in a turn", { options: { events: "a", locale: "en-US" } }, [{ submit: "Hello" }, { options: { events: "b", locale: "zh-CN", workspaceDirectory: "/other" } }, { turnEvent: live }, { source: "b", emit: text }, answered, { submit: "" }]);

// ---- run 26: an answer that comes after a later draw, with other lists meanwhile ----
// The draft it puts back is matched against the lists of the draw its callback was made in.
const emptied = { response: "", effortOptions: [], modelOptions: [] };
for (const text of ["/effort high", "/model local/m2"]) await script(`a refused input after the lists went, ${text}`, { options: { asks: ["sendInput"] } }, [{ submit: "Hello" }, { submit: text }, { to: "submitPrompt", answer: emptied }, { to: "sendInput", fail: "No place" }, { type: text }]);
await script("a refused input after the lists came", { options: { asks: ["sendInput"], effortOptions: [] } }, [{ submit: "Hello" }, { submit: "/effort high" }, { to: "submitPrompt", answer: { response: "", effortOptions: base.effortOptions } }, { to: "sendInput", answer: { kind: "rejected", reason: "turn_not_steerable" } }, { type: "/effort high" }]);
for (const [had, has] of [[base.slashCommands, []], [[], base.slashCommands]]) await script(`a refused input after the commands ${has.length ? "came" : "went"}`, { options: { asks: ["sendInput"], slashCommands: had } }, [{ submit: "Hello" }, { submit: "/he" }, { options: { asks: ["sendInput"], slashCommands: has } }, { to: "sendInput", fail: "No place" }, { type: "/he" }]);
await script("an image after the lists went", { noEditor: true, options: { asks: ["readClipboardImage", "sendInput"] } }, [{ type: "/effort " }, ctrl("v"), { submit: "Hello" }, { to: "submitPrompt", answer: emptied }, { type: "/effort " }, { to: "readClipboardImage", answer: image }, { type: "/effort x" }]);

// ---- run 24: what AppView calls back (label "view") ----
const wide = { width: 160, height: 40 };
const server = { status: "connected", transport: "stdio", toolCount: 2, updatedAt: "1970-01-01T00:00:00.000Z" };
await script("the mouse over the screen", { view: true, copyable: true, options: { asks: ["readSubagentTranscript"] } }, [{ mouseUp: true }, { to: "copySelection", answer: { kind: "copied", characterCount: 3 } }, { copyable: false }, { mouseUp: true }, { open: true }, { mouseUp: true }, { copyable: true }, { mouseUp: true }, { to: "copySelection", answer: { kind: "empty" } }]);
await script("the MCP servers", { view: true, dimensions: wide, options: { asks: ["listMcpServers"] } }, [{ to: "listMcpServers", answer: {} }, { tick: 4_999 }, { tick: 5_000 }, { type: "x" }, { to: "listMcpServers", answer: { near: server } }, { tick: 10_000 }, { to: "listMcpServers", answer: { near: { ...server, status: "failed", toolCount: 0, error: "gone" }, far: server } }, { tick: 15_000 }, { to: "listMcpServers", fail: "No list" }, { tick: 24_999 }, { tick: 25_000 }, { options: { asks: ["listMcpServers"] } }, { to: "listMcpServers", answer: {} }, { to: "listMcpServers", answer: { near: server } }, { options: {} }, { tick: 60_000 }, { options: { asks: ["listMcpServers"] } }, { to: "listMcpServers", answer: { near: server } }, { end: true }, { tick: 90_000 }]);
await script("the MCP servers after a login", { view: true, dimensions: wide, options: { asks: ["listMcpServers"], loginRequired: true } }, [{ tick: 60_000 }, { submit: "/login" }, { to: "submitPrompt", answer: { response: "", loginRequired: false } }, { to: "listMcpServers", answer: { near: server } }]);
for (const width of [80, 160]) await script(`a subagent from the sidebar at ${width} columns`, { view: true, dimensions: { width, height: 40 }, options: { asks: ["readSubagentTranscript"] } }, [...(width === 80 ? [ctrl("x"), key("b")] : []), { openInSidebar: true }, { to: "readSubagentTranscript", fail: "It broke" }, key("escape")]);

// ---- the frames ----
(globalThis as Any).IS_REACT_ACT_ENVIRONMENT = true;
useWebWorker();
const typedScripts: [string, Any, (string | { press: string })[]][] = [
  ["commands", {}, ["/", { press: "down" }]], ["models", {}, ["/model ", { press: "down" }, { press: "escape" }]], ["efforts", {}, ["/effort "]], ["modes", {}, ["/mode "]],
  ["mention", { listWorkspacePathSuggestions: async () => ({ items: [{ kind: "file", path: "src/a.rs" }], truncated: false }) }, ["@a", { press: "enter" }]],
  ["selection", { submitPrompt: async () => ({ response: "", selection: choice() }) }, ["pick", { press: "enter" }, { press: "down" }, { press: "escape" }]],
  ["composer selection", { submitPrompt: async () => ({ response: "", selection: choice("composer") }) }, ["pick", { press: "enter" }, { press: "escape" }]],
  ["approval", { submitPrompt: async (_: Any, options: Any) => { await options.requestPermission(request("p1")); return { response: "" }; } }, ["go", { press: "enter" }, { press: "down" }, { press: "enter" }]],
  ["login", { loginRequired: true }, ["a"]],
];
for (const [label, more, steps] of typedScripts) {
  let view: Any;
  await act(async () => {
    view = await testRender(React.createElement(TuiApp, { copySelection: async () => ({ kind: "empty" }), hasCopyableSelection: () => false, onExit() {}, options: { ...base, submitPrompt: async () => ({ response: "" }), stdin: process.stdin, stdout: process.stdout, stderr: process.stderr, ...more } }), { height: 40, width: 100, kittyKeyboard: true, otherModifiersMode: true });
    await view.renderOnce();
  });
  const frames: Any[] = [];
  // At least six paints, and on until the highlighter owed no answer after two paints in a row.
  const settle = async () => {
    for (let i = 0, quiet = 0; i < 6 || quiet < 2; i++) {
      if (i > 600) throw new Error(`${label}: the highlighter does not answer`);
      await act(async () => { await new Promise((done) => setTimeout(done, 15)); await view.renderOnce(); });
      quiet = waiting() === 0 ? quiet + 1 : 0;
    }
  };
  const take = async (step: Any) => { await settle(); const rows = view.captureCharFrame().split("\n").map((line: string) => line.trimEnd()).slice(0, 40); frames.push({ step, screen: rows.filter(Boolean), rows }); };
  await take(null);
  for (const step of steps) {
    await act(async () => {
      if (typeof step === "string") await view.mockInput.typeText(step);
      else if (step.press === "enter") view.mockInput.pressEnter();
      else if (step.press === "escape") view.mockInput.pressEscape();
      else view.mockInput.pressArrow(step.press);
    });
    await take(step);
  }
  out("frame", { label, frames });
  await act(async () => { view.renderer.destroy(); });
}

writeFileSync(process.argv[2] ?? `${process.cwd()}/lanes/t18/app_probe.out`,`${lines.join("\n")}\n`);
console.log(`app_probe: ${lines.length} lines, ${first.length} state slots of ${slots.length} names, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
