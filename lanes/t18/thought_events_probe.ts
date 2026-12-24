// Lane t18 run 23, item 1: the thought row (app-thought-components.tsx) and the two hooks of
// app-session-event-handler.ts, run from the original under the hook runtime of react_probe.ts.
//   thoughtFrame   ThoughtTranscriptPartFrame: copy, theme mode, state, folded and unfolded
//   thoughtView    ThoughtTranscriptPartView: the tree after each click and after a changed part
//   subscription   useSessionEventSubscription: renders with other sources, events, the end
//   applier        useSessionEventApplier: both ways of delivery, stale callbacks, the gate
//   window         rememberSessionEvent: which ids the bounded window still holds
// Writes lanes/t18/thought_events_probe.out ("label<TAB>json" lines, non-ASCII as \u escapes),
// read by the tests of crates/zc-tui/src/app_thought_components.rs and
// crates/zc-tui/src/app_session_event_handler.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/thought_events_probe.ts
import "./home_guard.ts";
import { writeFileSync } from "node:fs";
import { Host, React, TUI, expand, find } from "./react_probe.ts";
type Any = any;
const src = (name: string): Promise<Any> => import(`${TUI}/src/${name}`);
const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const out = (label: string, value: unknown) => lines.push(`${label}\t${ascii(JSON.stringify(value))}`);
// A function among the properties is written as true: it shows which element takes the click.
const tree = (nodes: Any[]): Any[] => nodes.map((node) => {
  if (typeof node === "string") return node;
  const { key: _, ...props } = node.props;
  return [node.type, Object.fromEntries(Object.entries(props).map(([name, value]) => [name, typeof value === "function" ? true : value])), tree(node.children)];
});

// ---- app-thought-components.tsx ----
const theme = await src("theme/index.ts");
const thought = await src("app-thought-components.tsx");
const { getZCodeCopy } = await import(`${TUI}/node_modules/@zcode/i18n`);
const part = (status: string, text: string) => ({ type: "thought", contentCharCount: text.length, status, text });
const texts = ["hmm", "", "  \n two\nlines \n", "\ufeffmarked\u0085"];
for (const mode of ["dark", "light"]) {
  theme.setActiveTuiThemeMode(mode);
  for (const locale of [null, "en-US", "zh-CN"]) for (const status of ["thinking", "thought"]) for (const expanded of [false, true]) for (const text of texts) {
    const copy = locale === null ? {} : { copy: getZCodeCopy(locale).tui };
    const node = React.createElement(thought.ThoughtTranscriptPartFrame, { ...copy, expanded, onToggle() {}, part: part(status, text) });
    out("thoughtFrame", { mode, locale, status, expanded, text, tree: tree(expand(node) as Any[]) });
  }
}
theme.setActiveTuiThemeMode("dark");
for (const steps of [["click", "click", "click"], ["click", "thought", "other", "click"], ["thought", "click", "thinking"]]) {
  const host = new Host();
  let shown = part("thinking", "first");
  const frame = (): Any => host.render(() => thought.ThoughtTranscriptPartView({ part: shown }));
  const states: Any[] = [tree(expand(frame()) as Any[])];
  for (const step of steps) {
    if (step === "click") (find(expand(frame()), (node) => typeof node.props.onMouseUp === "function") as Any).props.onMouseUp();
    else shown = step === "other" ? part("thought", "second") : part(step, shown.text);
    states.push(tree(expand(frame()) as Any[]));
  }
  out("thoughtView", { steps, states });
}

// ---- app-session-event-handler.ts ----
const handler = await src("app-session-event-handler.ts");
const event = (id: string, type = "permission_requested", payload: Any = { toolName: "Read" }, sessionId = "s1") => ({ id, sessionId, type, timestamp: "1970-01-01T00:00:00.000Z", traceId: "t", sequenceNumber: 1, payload });

/** Event sources: each has its sinks; a dropped sink can still be called ("late"). `eager` sends
 * an event while it is being subscribed to. */
const makeSources = (say: (...row: Any[]) => void) => {
  const sources: Any = {};
  for (const name of ["a", "b", "eager"]) {
    const source: Any = { live: undefined, last: undefined };
    source.subscribe = (sink: Any) => {
      say("subscribe", name);
      source.live = source.last = sink;
      if (name === "eager") sink(event("now"));
      return () => { say("unsubscribe", name); if (source.live === sink) source.live = undefined; };
    };
    sources[name] = source;
  }
  return sources;
};
const unmount = (host: Host) => { for (const slot of host.slots) { slot.stop?.(); slot.stop = undefined; } };

// render [source or null, name of the callback]; emit [source, id]; late [source, id]; end
const scripts: Any[] = [
  [["render", null, "one"], ["end"]],
  [["render", "a", "one"], ["emit", "a", "e1"], ["render", "a", "two"], ["emit", "a", "e2"], ["end"], ["emit", "a", "e3"]],
  [["render", "a", "one"], ["render", "b", "two"], ["emit", "a", "e1"], ["late", "a", "e2"], ["emit", "b", "e3"], ["end"], ["late", "b", "e4"]],
  [["render", null, "one"], ["render", "a", "two"], ["emit", "a", "e1"], ["render", null, "three"], ["emit", "a", "e2"], ["render", "a", "four"], ["emit", "a", "e2"], ["end"]],
  [["render", "eager", "one"], ["render", "eager", "two"], ["render", "a", "three"], ["render", "eager", "four"], ["end"], ["end"]],
];
for (const steps of scripts) {
  let trace: Any[] = [];
  const sources = makeSources((...row) => trace.push(row));
  const host = new Host();
  const rows = steps.map((step: Any) => {
    trace = [];
    const [what, name, more] = step;
    if (what === "render") host.render(() => handler.useSessionEventSubscription(name === null ? undefined : sources[name].subscribe, (one: Any) => trace.push(["apply", more, one.id])));
    if (what === "emit") sources[name].live?.(event(more));
    if (what === "late") sources[name].last?.(event(more));
    if (what === "end") unmount(host);
    return { step, trace };
  });
  out("subscription", rows);
}

// Render n has the input "n" and gives the callback n; "apply" calls the callback of a render.
const mirror = event("m1", "tool_call_started", { source: "subagent", toolCallId: "c1", toolName: "Read" });
const answer = event("e5", "assistant_message", { content: "Hello", messageId: "x1" });
const applierScripts: Any[] = [
  { main: "s1", steps: [["render", "a"], ["emit", "a", event("e1")], ["apply", 0, event("e1")], ["apply", 0, event("e2")], ["emit", "a", event("e2")]] },
  { main: "s1", steps: [["render", "a"], ["emit", "a", answer], ["apply", 0, answer], ["render", "a"], ["apply", 1, answer], ["emit", "a", answer]] },
  { main: "s1", steps: [["render", "a"], ["render", "a"], ["emit", "a", event("e1")], ["apply", 0, event("e2")], ["apply", 1, event("e2")], ["render", "b"], ["emit", "b", event("e2")], ["emit", "b", event("e3")], ["late", "a", event("e4")], ["end"], ["apply", 2, event("e6")]] },
  { main: "s1", steps: [["render", "a"], ["emit", "a", event("f1", "permission_requested", { toolName: "Bash" }, "child")], ["emit", "a", event("f1")], ["emit", "a", mirror], ["emit", "a", event("")], ["emit", "a", event("")]] },
  { main: null, steps: [["render", null], ["apply", 0, event("f1", "turn_started", {}, "child")], ["apply", 0, mirror]] },
  { main: "", steps: [["render", null], ["apply", 0, event("f1", "turn_started", {}, "child")]] },
  { main: "s1", unobserved: true, steps: [["render", "eager"], ["emit", "eager", event("e1")], ["render", "eager"], ["emit", "eager", event("now")]] },
];
for (const { main, unobserved, steps } of applierScripts) {
  let trace: Any[] = [];
  const sources = makeSources((...row) => trace.push(row));
  const host = new Host();
  const callbacks: Any[] = [];
  const state: Any = { messages: [], live: "" };
  const names = new Map();
  const ids = new Map();
  const input = (label: number, source: string | null): Any => {
    const say = (name: string) => (value: Any) => trace.push([label, name, value ?? null]);
    const kept = (name: string, key: string, show: (value: Any) => Any) => (next: Any) => {
      state[key] = typeof next === "function" ? next(state[key]) : next;
      trace.push([label, name, show(state[key])]);
    };
    const other = (name: string) => () => trace.push([label, name]);
    return {
      ...(source === null ? {} : { subscribeSessionEvents: sources[source].subscribe }),
      ...(unobserved ? {} : { observeSessionEvent: (one: Any) => trace.push([label, "observe", one.id]) }),
      copy: getZCodeCopy("en-US").tui,
      ...(main === null ? {} : { getMainSessionId: () => main }),
      setLastEvent: say("setLastEvent"), setStatus: say("setStatus"), setActiveTurnId: say("setActiveTurnId"), setLastError: say("setLastError"), setModel: say("setModel"),
      setLiveModelText: kept("setLiveModelText", "live", (value) => value), setMessages: kept("setMessages", "messages", (value) => value.map((one: Any) => one.content)),
      setCacheStats: other("setCacheStats"), setContextUsage: other("setContextUsage"), setNetworkRequests: other("setNetworkRequests"), setTodos: other("setTodos"), setUsage: other("setUsage"),
      assistantMessageIdsByToolCallId: ids, toolNamesById: names,
    };
  };
  const rows = steps.map((step: Any) => {
    trace = [];
    const [what, name, one] = step;
    if (what === "render") {
      const own = input(callbacks.length, name);
      callbacks.push(host.render(() => handler.useSessionEventApplier(own)));
    }
    if (what === "emit") sources[name].live?.(one);
    if (what === "late") sources[name].last?.(one);
    if (what === "apply") callbacks[name](one);
    if (what === "end") unmount(host);
    return { step, trace };
  });
  out("applier", { main, unobserved: unobserved === true, rows });
}

const applied = new Set<string>();
for (let index = 0; index < 2_048; index++) handler.rememberSessionEvent(applied, event(`x${index}`));
const row = (id: string) => ({ id, passes: handler.rememberSessionEvent(applied, event(id)), size: applied.size, first: applied.values().next().value });
out("window", ["x0", "", "x2048", "x0", "x1", "x2047", "x3"].map(row));

writeFileSync(`${process.cwd()}/lanes/t18/thought_events_probe.out`, `${lines.join("\n")}\n`);
console.log(`thought_events_probe: ${lines.length} lines, machine paths ${lines.filter((line) => line.includes("/media/") || line.includes("/home/")).length}`);
process.exit(0);
