// Lane t18 run 15, item 1: the original's app-subagents.ts (the hook, step by step),
// app-subagent-transcript.ts, app-subagent-view.tsx, app-sidebar-subagents.tsx and
// app-sidebar-section-header.tsx. Writes lanes/t18/subagent_view_probe.out ("label<TAB>json"
// lines), read by the tests of the five Rust files.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/subagent_view_probe.ts
import { writeFileSync } from "node:fs";
import { Host, React, TUI, expand, find, textRows } from "./react_probe.ts";
const { useSubagents } = await import(`${TUI}/src/app-subagents.ts`);
const { hydrateSubagentTranscript, applySubagentTranscriptEvent } = await import(`${TUI}/src/app-subagent-transcript.ts`);
const { SubagentView } = await import(`${TUI}/src/app-subagent-view.tsx`);
const { ContentPane } = await import(`${TUI}/src/app-transcript-components.tsx`);
const { SubagentsSection } = await import(`${TUI}/src/app-sidebar-subagents.tsx`);
const { SidebarSectionHeader } = await import(`${TUI}/src/app-sidebar-section-header.tsx`);
const { DEFAULT_TUI_COPY } = await import(`${TUI}/src/app-locale.ts`);
type Any = any;
const lines: string[] = [];
const out = (label: string, value: unknown) => lines.push(`${label}\t${JSON.stringify(value)}`);
const copyOf = (value: Any) => JSON.parse(JSON.stringify(value));

const child = "sess_child";
const event = (type: string, sequenceNumber: number, payload: Any = {}, sessionId = child) => ({
  id: `evt_${sequenceNumber}`, sessionId, type, timestamp: new Date(sequenceNumber), traceId: "trace", sequenceNumber, payload,
});
const stream = (sequenceNumber: number, payload: Any, sessionId = child) =>
  event("model_streaming", sequenceNumber, { assistantMessageId: "answer", ...payload }, sessionId);
const snapshot = (more: Any = {}) => ({ sessionId: child, sequenceNumber: 0, messages: [], events: [], replayMessageIds: [], ...more });

// The transcript reducer.
const transcript = (label: string, snap: Any, live: Any[]) => {
  const shown = (s: Any) => ({ sequenceNumber: s.sequenceNumber, messages: s.messages, liveModelText: s.liveModelText });
  let state = hydrateSubagentTranscript(snap, "/w");
  const states: Any[] = [copyOf(shown(state))];
  for (const item of live) {
    const next = applySubagentTranscriptEvent(state, item, "/w");
    states.push(copyOf({ changed: next !== state, state: shown(next) }));
    state = next;
  }
  out("transcript", { label, snapshot: snap, live, states });
};
transcript("saved only", snapshot({ sequenceNumber: 9, messages: [{ id: "m1", role: "user", content: "Go" }, { id: "m2", role: "agent", content: "Done" }], events: [event("turn_complete", 8, { response: "Done" }), stream(7, { assistantMessageId: "m2", kind: "text_delta", delta: "Done" })] }), []);
transcript("replayed stream, then live", snapshot({ sequenceNumber: 4, messages: [{ id: "answer", role: "agent", content: "" }], replayMessageIds: ["answer"], events: [stream(1, { kind: "start" }), stream(2, { kind: "reasoning_delta", delta: "hm" }), stream(3, { kind: "text_delta", delta: "One" })] }), [
  stream(4, { kind: "text_delta", delta: "OLD" }), stream(5, { kind: "text_delta", delta: " two" }), stream(6, { kind: "text_delta", delta: "X" }, "sess_other"),
  stream(7, { kind: "finish" }), event("turn_complete", 8, { response: " One two " }), event("turn_complete", 9, { response: "Another" }), event("assistant_message", 10, { content: "Another" }), event("assistant_message", 11, { content: "  " }),
]);
transcript("tools", snapshot(), [
  stream(1, { kind: "tool_call", toolCallId: "c1", toolName: "Bash" }),
  event("tool_call_scheduled", 2, { toolCallId: "c1", toolName: "Bash", input: { command: "ls", description: "List" } }),
  event("tool_call_started", 3, { toolCallId: "c1", toolName: "Bash" }),
  event("tool_call_progress", 4, { toolCallId: "c1", toolName: "Bash", stdoutTail: "a", stderrTail: "b" }),
  event("tool_call_result", 5, { toolCallId: "c1", toolName: "Bash", result: { content: "a\nb\nc" } }),
  event("tool_call_scheduled", 6, { toolCallId: "c2", toolName: "Read", input: { file_path: "/w/a.ts" }, source: "subagent" }),
  event("tool_call_scheduled", 7, { toolCallId: "c2", toolName: "Read", input: { file_path: "/w/a.ts" } }),
  event("tool_call_error", 8, { toolCallId: "c2", toolName: "Read", error: { message: "No such file" } }),
]);
transcript("live text without a message", snapshot(), [
  event("model_streaming", 1, { kind: "text_delta", delta: "Lost" }), event("model_streaming", 2, { delta: " text" }),
  event("turn_error", 3, { error: { message: "The provider failed" } }), event("turn_error", 4, { error: {} }), event("turn_started", 5, {}),
]);
transcript("tool replay", snapshot({ sequenceNumber: 3, messages: [{ id: "m1", role: "agent", content: "", parts: [{ type: "tool", input: { command: "ls" }, status: "completed", toolCallId: "c1", toolName: "Bash", output: "saved", title: "ls" }] }], events: [event("tool_call_scheduled", 1, { toolCallId: "c1", toolName: "Bash", input: { command: "ls" } }), event("tool_call_result", 2, { toolCallId: "c1", toolName: "Bash", result: { content: "out" } })] }), []);

// The hook.
const item = (id: string, status = "running", more: Any = {}) => ({ childSessionId: id, subagentType: "Explore", title: `Title ${id}`, status, ...more });
const directory = (running: Any[], ended: Any = { total: 0, items: [] }) => ({ revision: 1, childSessionIds: [], running, ended });
{
  let main: string | undefined = "sess_parent";
  type Read = { settle: (value: Any) => void };
  const waiting: Read[] = [];
  const asked: Any[] = [];
  const read = (entry: Any) => new Promise<Any>((resolve, reject) => {
    waiting.push({ settle: (value) => { asked.push(entry); value.throws ? reject(new Error(value.throws)) : resolve(value); } });
  });
  const options = {
    getMainSessionId: () => main, workspaceDirectory: "/w",
    readSubagents: (input: Any) => read(["directory", input?.endedCursor ?? null]),
    readSubagentTranscript: (id: string) => read(["transcript", id]),
  };
  const host = new Host();
  let controller: Any;
  const steps: Any[] = [];
  const step = async (name: string, argument: Any = null, at = 0) => {
    if (name === "session") main = argument ?? undefined;
    if (name === "settle") waiting.splice(at, 1)[0]!.settle(argument);
    if (name === "open") controller.open(argument);
    if (name === "back") controller.back();
    if (name === "event") controller.onEvent(argument);
    if (name === "loadMore") void controller.loadMore();
    for (let i = 0; i < 5; i++) {
      controller = host.render(() => useSubagents(options as Any));
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    controller = host.render(() => useSubagents(options as Any));
    steps.push(copyOf({
      do: name, argument, at, waiting: waiting.length, asked,
      state: {
        directory: controller.directory, directoryError: controller.directoryError ?? null, selected: controller.selected ?? null,
        transcript: controller.transcript ? { sequenceNumber: controller.transcript.sequenceNumber, messages: controller.transcript.messages } : null,
        loading: controller.loading, error: controller.error ?? null,
      },
    }));
  };
  const other = "sess_two";
  await step("mount");
  await step("event", event("turn_started", 1, {}, "sess_parent"));
  await step("settle", directory([item(child)]));
  await step("settle", directory([item(child), item(other)], { total: 3, items: [item("e1", "success")], nextCursor: "CUR" }));
  await step("event", event("tool_call_result", 2, { toolCallId: "x" }, child));
  await step("open", item(child));
  await step("event", stream(3, { kind: "text_delta", delta: " live" }));
  await step("settle", snapshot({ sequenceNumber: 2, messages: [{ id: "answer", role: "agent", content: "" }], replayMessageIds: ["answer"], events: [stream(1, { kind: "start" }), stream(2, { kind: "text_delta", delta: "Hi" })] }));
  await step("event", stream(4, { kind: "text_delta", delta: "!" }));
  await step("event", stream(9, { kind: "text_delta", delta: " gap" }));
  await step("settle", { throws: "gone" });
  await step("open", item(other));
  await step("open", item("e1", "success"));
  await step("settle", snapshot({ sessionId: other }));
  await step("settle", snapshot());
  await step("loadMore");
  await step("settle", directory([], { total: 3, items: [item("e1", "failed"), item("e2", "lost")] }));
  await step("loadMore");
  await step("event", event("subagent_stopped", 5, {}, "sess_parent"));
  await step("settle", { throws: "store closed" });
  await step("event", event("subagent_stopped", 6, {}, "sess_parent"));
  await step("open", item(child));
  await step("session", "sess_next");
  await step("settle", directory([item("stale")]));
  await step("settle", snapshot());
  await step("settle", directory([item("fresh", "waiting")]));
  out("hook", steps);
}

// The view and the section, with a plain object as the controller.
const base = { directory: directory([]), directoryError: undefined, transcript: undefined, loading: false, error: undefined, back() {}, open() {}, loadMore() {} };
const view = (label: string, more: Any) => {
  const { snap, live = [], width = 40, pendingMain = false, selected = item(child), ...rest } = more;
  let state = snap ? hydrateSubagentTranscript(snap) : undefined;
  for (const entry of live) state = applySubagentTranscriptEvent(state, entry);
  const element = new Host().render(() => SubagentView({ controller: { ...base, selected, transcript: state, ...rest }, copy: DEFAULT_TUI_COPY, contentWidth: width, pendingMain }));
  // The content pane is read as the element it is, not expanded.
  const panes: Any[] = [];
  const cut = (node: Any): Any => {
    if (!node || typeof node !== "object" || Array.isArray(node)) return Array.isArray(node) ? node.map(cut) : node;
    if (node.type === ContentPane) { panes.push({ key: node.key, ...node.props }); return null; }
    return React.createElement(node.type, { ...node.props, children: undefined }, ...[node.props.children].flat().map(cut));
  };
  const rows = textRows(expand(cut(element))).map((row) => row.slice(0, 3));
  const pane = panes[0];
  if (pane && pane.focused !== true) throw new Error("the pane is focused");
  out("view", {
    label, item: selected, snapshot: snap ?? null, live, loading: rest.loading ?? false, error: rest.error ?? null, width, pendingMain,
    output: { rows, ...(pane ? { pane: { key: pane.key, messages: pane.messages, emptyText: pane.emptyText, terminalWidth: pane.terminalWidth } } : {}) },
  });
};
view("loading", { loading: true });
view("error, the main conversation waits", { error: "Error: gone", pendingMain: true });
view("empty, long title", { snap: snapshot(), selected: item(child, "waiting", { title: "A title that is longer than the forty columns" }) });
view("ended", { snap: snapshot({ messages: [{ role: "agent", content: "Hi" }] }), selected: item(child, "cancelled") });
view("live text", { snap: snapshot(), live: [event("model_streaming", 1, { kind: "text_delta", delta: "Now" })] });

const section = (label: string, more: Any) => {
  const { endedOpen = false, expanded = true, terminalHeight = 40, selected, ...rest } = more;
  const controller = { ...base, selected, ...rest, ...(rest.directory === null ? { directory: directory([]), directoryError: "no" } : {}) };
  const host = new Host({ width: 120, height: terminalHeight });
  const element = () => SubagentsSection({ controller, copy: DEFAULT_TUI_COPY, expanded, onToggle() {}, onOpen() {} });
  let tree = expand(host.render(element));
  if (endedOpen) {
    find(tree, (t) => t.type === "text" && /Ended/.test(t.children.join("")))!.props.onMouseUp({ stopPropagation() {} });
    tree = expand(host.render(element));
  }
  const list = find(tree, (t) => t.type === "scrollbox");
  out("section", {
    label, directory: rest.directory, selected: selected ?? null, endedOpen, expanded, terminalHeight,
    output: { rows: textRows(tree), height: list?.props.style.height ?? null },
  });
};
const many = directory([item("r1"), item("r2", "blocked", { title: "A title that is longer than the sidebar is wide by far" })], { total: 9, items: [item("e1", "failed"), item("e2", "lost")], nextCursor: "C" });
section("folded", { directory: many, expanded: false });
section("empty", { directory: directory([]) });
section("unreadable", { directory: null });
section("running, ended folded", { directory: many, selected: item("r1") });
section("ended open", { directory: many, endedOpen: true });
section("ended open, low terminal", { directory: many, endedOpen: true, terminalHeight: 24 });
section("ended open, 28 rows", { directory: many, endedOpen: true, terminalHeight: 28 });
section("ended only, the last page", { directory: directory([], { total: 1, items: [item("e1", "success")] }), endedOpen: true });

out("header", [true, false].map((expanded) => {
  const tree = expand(new Host().render(() => SidebarSectionHeader({ expanded, title: "Title" })))[0] as Any;
  return [tree.children.join(""), tree.props.style.fg, tree.props.style.attributes === 1, tree.props.style.width];
}));
// The original's copy holds dashes this repository's files may not: written as JSON escapes.
const escaped = lines.join("\n").replace(/[\u2013\u2014]/g, (c) => `\\u${c.charCodeAt(0).toString(16)}`);
writeFileSync(`${process.cwd()}/lanes/t18/subagent_view_probe.out`, `${escaped}\n`);
console.log(lines.map((line) => line.split("\t")[0]).join(" "));
process.exit(0);
