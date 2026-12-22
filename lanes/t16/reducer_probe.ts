// Lane t16: feeds the recorded SessionEvent streams (lanes/t16/session_event_streams.json) through
// the original's applySessionEventToState with a recording handler bag and writes every setter
// call, per stream, to lanes/t16/reducer_calls.json: [setter name, value]. A setter given an
// updater function records the updater applied to the recorded previous value. The clock is
// fixed at 0 (new Date() of the network rows).
// Run: HOME=$PWD/lanes/t16/scratch/home ./x js lanes/t16/reducer_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const fs = await import("node:fs");
const SCRATCH = path.resolve("lanes/t16/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const RealDate = Date;
(globalThis as any).Date = class extends RealDate {
  constructor(...args: unknown[]) {
    super(...((args.length ? args : [0]) as [number]));
  }
  static now() {
    return 0;
  }
};
const { applySessionEventToState } = await import(`${B}/tui/src/app-events.ts`);

const streams = JSON.parse(fs.readFileSync(path.resolve("lanes/t16/session_event_streams.json"), "utf8"));
const out: Record<string, unknown[]> = {};
for (const [label, events] of Object.entries(streams as Record<string, unknown[]>)) {
  const calls: unknown[] = [];
  const state: Record<string, unknown> = {
    cacheStats: undefined,
    contextUsage: {},
    liveModelText: "",
    messages: [],
    modifiedFiles: [],
    networkRequests: [],
    queuedInputs: [],
    todos: [],
    usage: undefined,
  };
  const dispatch = (name: string, key: string) => (action: unknown) => {
    const next = typeof action === "function" ? (action as (p: unknown) => unknown)(state[key]) : action;
    state[key] = next;
    calls.push([name, next === undefined ? null : next]);
  };
  const plain = (name: string) => (value: unknown) => {
    calls.push([name, value === undefined ? null : value]);
  };
  const handlers = {
    setActiveTurnId: plain("setActiveTurnId"),
    setCacheStats: dispatch("setCacheStats", "cacheStats"),
    setContextUsage: dispatch("setContextUsage", "contextUsage"),
    setLastError: plain("setLastError"),
    setLiveModelText: dispatch("setLiveModelText", "liveModelText"),
    setMessages: dispatch("setMessages", "messages"),
    setModel: plain("setModel"),
    setThoughtLevel: plain("setThoughtLevel"),
    setModifiedFiles: dispatch("setModifiedFiles", "modifiedFiles"),
    setNetworkRequests: dispatch("setNetworkRequests", "networkRequests"),
    setQueuedInputs: dispatch("setQueuedInputs", "queuedInputs"),
    setStatus: plain("setStatus"),
    setTodos: dispatch("setTodos", "todos"),
    setUsage: dispatch("setUsage", "usage"),
    setWorkflowMirror: () => calls.push(["setWorkflowMirror", null]),
    assistantMessageIdsByToolCallId: new Map<string, string>(),
    modifiedFileToolCallIds: new Set<string>(),
    toolNamesById: new Map<string, string>(),
    workspaceDirectory: "/work/probe",
  };
  for (const event of events) applySessionEventToState(event, handlers);
  out[label] = JSON.parse(JSON.stringify(calls));
}
fs.writeFileSync(path.resolve("lanes/t16/reducer_calls.json"), `${JSON.stringify(out, null, 1)}\n`);
console.log(Object.entries(out).map(([k, v]) => `${k}:${v.length}`).join(" "));
