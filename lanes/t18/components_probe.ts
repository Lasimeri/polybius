// Lane t18 run 19, item 3: the first of the original's terminal components and hooks that had no
// recorded rows. Every row carries its input, so that the Rust test replays it.
// Writes lanes/t18/components_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes), read by
// the tests of crates/zc-tui/src/app_{effort_command,model_command,sidebar_shortcut,
// sidebar_keyboard,mcp_status,clipboard_image,empty_transcript,file_mention_panel,
// effort_suggestion_panel}.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/components_probe.ts
import { writeFileSync } from "node:fs";
import { Host, React, TUI, expand } from "./react_probe.ts";
type Any = any;
const src = (name: string): Promise<Any> => import(`${TUI}/src/${name}`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
const copyOf = (value: Any) => (value === undefined ? null : JSON.parse(JSON.stringify(value)));
const key = (name: string, more: Any = {}) => ({ name, ctrl: false, meta: false, shift: false, sequence: "", raw: "", ...more });
const settle = () => new Promise((done) => setImmediate(done));
/** An element tree without its functions and keys: [type, props, children]. */
const tree = (nodes: Any[]): Any[] => nodes.map((node) => (typeof node === "string" ? node : [node.type, Object.fromEntries(Object.entries(node.props).filter(([name, value]) => name !== "key" && typeof value !== "function")), tree(node.children)]));

const model = (id: string, more: Any = {}) => ({ ref: { providerId: "local", modelId: id }, label: id.toUpperCase(), ...more });
const models = [model("m1"), model("m2")];
const efforts = [{ id: "low", label: "Low", description: "Quick answers" }, { id: "high", label: "High" }, { id: "max", label: "max", description: " " }];

// ---- app-effort-command.ts, app-model-command.ts: scripts of drafts and calls ----
const { useEffortCommandController } = await src("app-effort-command.ts");
const { useModelCommandController } = await src("app-model-command.ts");
type Step = { draft?: string; reconcile?: string; select?: number | null; submit?: string; options?: string[]; answer?: string[]; fail?: boolean; provider?: string };
const scripts: Step[][] = [
  [{ draft: "" }, { draft: "/effort " }, { reconcile: "/effort " }, { submit: "/effort " }, { select: 1 }, { submit: "/effort " }, { submit: "hello" }, { reconcile: "x" }],
  [{ draft: "/effort hi" }, { reconcile: "/effort hi" }, { submit: "/effort hi" }, { select: 9 }, { submit: "/effort hi" }],
  [{ draft: "/effort zzz" }, { reconcile: "/effort zzz" }, { submit: "/effort zzz" }],
];
for (const steps of scripts) {
  const host = new Host();
  let draft = "";
  const states: Any[] = [];
  let controller: Any = host.render(() => useEffortCommandController(draft, efforts));
  for (const step of steps) {
    if (step.draft !== undefined) draft = step.draft;
    let result: Any = null;
    if (step.reconcile !== undefined) result = controller.reconcileDraft(step.reconcile) ?? null;
    if (step.select !== undefined) controller.setSelection(step.select === null ? undefined : { selectedIndex: step.select });
    if (step.submit !== undefined) result = controller.selectedOption(step.submit)?.id ?? null;
    controller = host.render(() => useEffortCommandController(draft, efforts));
    states.push({ result, filtered: controller.filteredOptions.map((one: Any) => one.id), selection: controller.selection ?? null });
  }
  out("effortCommand", { steps, states });
}
const modelScripts: { initial: string[] | null; options: string[] | null; provider: boolean; steps: Step[] }[] = [
  { initial: null, options: ["m1", "m2"], provider: false, steps: [{ draft: "/model" }, { draft: "/model m2" }, { submit: "/model m2" }, { select: 1 }, { submit: "/model" }, { draft: "x" }, { reconcile: "/model" }, { draft: "/model" }] },
  { initial: ["m2"], options: ["m1"], provider: false, steps: [{ draft: "/model" }, { submit: "/model" }] },
  { initial: null, options: null, provider: true, steps: [{ draft: "/model" }, { reconcile: "/model" }, { answer: ["m1", "m2"] }, { submit: "/model" }, { select: 1 }, { draft: "x" }, { draft: "/model" }, { answer: ["m2"] }] },
  { initial: null, options: ["m1"], provider: true, steps: [{ draft: "/model" }, { fail: true }, { draft: "x" }, { draft: "/model " }, { draft: "" }, { answer: ["m1", "m2"] }, { draft: "/model" }, { answer: ["m2"] }] },
  { initial: null, options: ["m1"], provider: true, steps: [{ draft: "/model" }, { options: ["m2", "m1"] }, { select: 1 }, { answer: [] }, { options: ["m1"] }] },
];
for (const script of modelScripts) {
  const host = new Host();
  const list = (ids: string[] | null) => ids?.map((id) => model(id));
  const asks: Any[] = [];
  const listModelOptions = script.provider ? () => new Promise((yes, no) => asks.push({ yes, no })) : undefined;
  const options = { modelOptions: list(script.options), initialResult: script.initial ? { response: "", modelOptions: list(script.initial) } : undefined, listModelOptions };
  let draft = "";
  const states: Any[] = [];
  let controller: Any = host.render(() => useModelCommandController(draft, options));
  for (const step of script.steps) {
    if (step.draft !== undefined) draft = step.draft;
    let result: Any = null;
    if (step.reconcile !== undefined) result = controller.reconcileDraft(step.reconcile) ?? null;
    if (step.select !== undefined) controller.setSelection(step.select === null ? undefined : { selectedIndex: step.select });
    if (step.submit !== undefined) result = controller.selectedOption(step.submit)?.ref.modelId ?? null;
    if (step.options) controller.setModelOptions(list(step.options));
    if (step.answer) asks.shift().yes(list(step.answer));
    if (step.fail) asks.shift().no(new Error("no"));
    await settle();
    controller = host.render(() => useModelCommandController(draft, options));
    states.push({ result, filtered: controller.filteredOptions.map((one: Any) => one.ref.modelId), selection: controller.selection ?? null, waiting: asks.length });
  }
  out("modelCommand", { ...script, states });
}

// ---- app-sidebar-shortcut.ts, app-sidebar-keyboard.ts ----
const shortcut = await src("app-sidebar-shortcut.ts");
const { handleSidebarShortcutKey } = await src("app-sidebar-keyboard.ts");
out("shortcutTexts", Object.fromEntries(Object.entries(shortcut).filter(([, value]) => typeof value === "string")));
const x = key("x", { ctrl: true });
for (const presses of [
  [[x, 0], [key("b"), 100]], [[x, 0], [key("B", { shift: true }), 2000]], [[x, 0], [key("b"), 2001]], [[x, 0], [key("m"), 5]], [[x, 0], [key("a"), 5]],
  [[x, 0], [key("b", { ctrl: true }), 5], [key("b"), 6]], [[x, 0], [key("b", { meta: true }), 5]], [[x, 0], [key("a", { option: true }), 5]], [[x, 0], [x, 1500], [key("m"), 3000]],
  [[x, 0], [key("q"), 5], [key("b"), 6]], [[key("b"), 0]], [[key("x"), 0]], [[key("X", { ctrl: true }), 0], [key("M"), 1]],
] as [Any, number][][]) for (const shown of [true, false]) {
  const state = shortcut.createSidebarShortcutState();
  const other = shortcut.createSidebarShortcutState();
  const rows = presses.map(([k, at]) => {
    const trace: Any[] = [];
    const handled = handleSidebarShortcutKey({ consumeKey: (used: Any) => trace.push(["consume", used.name]), key: k, nowMs: at, setStatus: (value: Any) => trace.push(["status", value]), shortcutState: state,
      toggleSidebar: () => { trace.push("toggle"); return shown; }, toggleSidebarSection: (section: string) => { trace.push(["section", section]); return shown; } });
    return { intent: shortcut.resolveSidebarShortcut(other, k, at), handled, until: state.leaderArmedUntilMs ?? null, trace };
  });
  out("sidebarKeys", { presses, shown, rows });
}

// ---- app-mcp-status.ts: the timers are held by the probe ----
const { useMcpSidebarStatus } = await src("app-mcp-status.ts");
const server = { status: "connected", transport: "stdio", toolCount: 2, updatedAt: "2026-12-22T00:00:00.000Z" };
const servers = { near: server };
for (const steps of [["none"], ["first", "answer", "timer", "answer empty", "timer", "answer"], ["first", "fail", "timer", "fail text", "timer", "answer", "timer", "fail"], ["first", "second", "answer old", "answer"], ["first", "answer", "none"], ["first", "answer", "stop"], ["first", "stop", "answer"]]) {
  const host = new Host();
  const asks: Any[] = [];
  const timers = new Map<number, Any>();
  let next = 1;
  const trace: Any[] = [];
  const real = [globalThis.setTimeout, globalThis.clearTimeout];
  const list = (name: string) => () => { trace.push(["ask", name]); return new Promise((yes, no) => asks.push({ yes, no })); };
  const lists: Any = { none: undefined, first: list("first"), second: list("second") };
  let current: Any;
  const states: Any[] = [];
  for (const step of steps) {
    (globalThis as Any).setTimeout = (run: Any, ms: number) => { trace.push(["timer", ms]); timers.set(next, run); return next++; };
    (globalThis as Any).clearTimeout = (id: number) => { if (timers.delete(id)) trace.push("clear"); };
    if (step in lists) current = lists[step];
    if (step === "timer") { const [id, run] = [...timers][0]; timers.delete(id); run(); }
    if (step === "answer old") asks.shift().yes({ old: server });
    if (step === "answer") asks.pop().yes(servers);
    if (step === "answer empty") asks.pop().yes({});
    if (step.startsWith("fail")) asks.pop().no(step === "fail text" ? "plain" : new Error("no list"));
    if (step === "stop") host.slots.forEach((slot) => slot.stop?.());
    await settle();
    const state = step === "stop" ? states.at(-1).state : host.render(() => useMcpSidebarStatus(current));
    states.push({ step, state: copyOf(state) });
    [globalThis.setTimeout, globalThis.clearTimeout] = real as Any;
  }
  out("mcpStatus", { steps, states, trace, timers: timers.size });
}

// ---- app-clipboard-image.ts ----
const { useClipboardImagePaste } = await src("app-clipboard-image.ts");
const good = { dataUrl: "data:image/png;base64,QUJD", mediaType: "image/png", sizeBytes: 3 };
for (const [name, busy, read] of [["busy", true, "good"], ["no reader", false, null], ["good", false, "good"], ["none", false, "none"], ["wrong", false, "wrong"], ["fails", false, "fails"], ["fails with a text", false, "fails text"]] as Any[])
  for (const editor of [null, "", "see  \n"]) for (const draft of ["", "look "]) {
    const trace: Any[] = [];
    const made: Any = editor === null ? null : { plainText: editor, setText: (text: string) => trace.push(["editor", text]), gotoBufferEnd: () => trace.push("end") };
    const readClipboardImage = read === null ? undefined : async () => { trace.push("read"); if (read === "fails") throw new Error("no clipboard"); if (read === "fails text") throw "plain"; return read === "good" ? good : read === "wrong" ? { ...good, dataUrl: "data:image/gif;base64,QUJD" } : undefined; };
    let attachments: Any[] = [];
    const next = { current: 3 };
    const paste: Any = new Host().render(() => useClipboardImagePaste({ abortControllerRef: { current: undefined }, busy, getDraftValue: () => draft, inputEditorRef: { current: made }, nextAttachmentIdRef: next, options: { readClipboardImage },
      setDraftAttachments: (value: Any) => { attachments = value(attachments); trace.push(["attachments", copyOf(attachments)]); }, setDraftValue: (value: string) => trace.push(["draft", value]), setStatus: (value: string) => trace.push(["status", value]), setStatusDetails: (value: Any) => trace.push(["details", value]) }));
    await paste();
    out("pasteImage", { name, busy, read, editor, draft, trace, next: next.current });
  }

// ---- app-empty-transcript.tsx ----
const empty = await src("app-empty-transcript.tsx");
out("logoLines", empty.ZCODE_LOGO_LINES);
out("logo", tree(expand(React.createElement(empty.EmptyTranscriptLogo, {})) as Any[]));
{
  const now = Date.now;
  Date.now = () => 900;
  out("logoAnimated", (tree(expand(React.createElement(empty.EmptyTranscriptLogo, { animated: true })) as Any[])[0][2] as Any[]).map((row) => row[2].map((one: Any) => one[1].style.fg)));
  Date.now = now;
}

// ---- app-file-mention-panel.tsx, app-effort-suggestion-panel.tsx ----
const { FileMentionPanel } = await src("app-file-mention-panel.tsx");
const paths = (count: number) => Array.from({ length: count }, (_, i) => ({ kind: i % 3 ? "file" : "directory", path: i === 1 ? "a/long/path with blanks/that wraps in a narrow panel/file.ts" : `p${i}` }));
for (const [count, selectedIndex, loading] of [[0, 0, true], [0, 0, false], [3, 1, false], [12, 10, false]] as Any[]) for (const contentWidth of [undefined, 30, 3, 40.7]) {
  const state = { endOffset: 1, token: "", triggerIndex: 0, items: paths(count), loading, selectedIndex, truncated: false };
  out("mentionPanel", { count, selectedIndex, loading, contentWidth: contentWidth ?? null, tree: tree(expand(React.createElement(FileMentionPanel, { contentWidth, state })) as Any[]) });
}
const { EffortSuggestionPanel } = await src("app-effort-suggestion-panel.tsx");
const many = Array.from({ length: 9 }, (_, i) => ({ id: `e${i}`, label: `Effort ${i}`, ...(i % 2 ? { description: `What effort ${i} is good for, at some length` } : {}) }));
for (const [name, list] of [["none", []], ["three", efforts], ["many", many]] as Any[]) for (const selectedIndex of [0, 7]) for (const contentWidth of [undefined, 40, 14, 0, 5])
  out("effortPanel", { list, name, selectedIndex, contentWidth: contentWidth ?? null, currentEffort: "high", tree: tree(expand(React.createElement(EffortSuggestionPanel, { contentWidth, currentEffort: "high", efforts: list, selectedIndex })) as Any[]) });

writeFileSync(`${process.cwd()}/lanes/t18/components_probe.out`, `${lines.join("\n")}\n`);
console.log(`components_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
