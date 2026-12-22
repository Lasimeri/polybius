// Lane t18 run 15, item 1: what the original's pure functions of
// bootstrap/src/zcode-protocol/subagent-session-query.ts and bootstrap/src/session-transcript.ts
// return. Every line of the output holds the input and the output of one call, so the Rust tests
// (crates/zc-bootstrap/src/{session_transcript.rs,zcode_protocol/subagent_session_query.rs}) replay
// it. The probe writes lanes/t18/subagent_query_probe.out itself.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/subagent_query_probe.ts
import { writeFileSync } from "node:fs";
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap";
const Q = await import(`${B}/src/zcode-protocol/subagent-session-query.ts`);
const T = await import(`${B}/src/session-transcript.ts`);
const { STREAM_RECOVERY_DISCARDED_ERROR_NAME } = await import(`${B}/node_modules/@zcode/contracts/src/index.ts`);

type Any = any;
const lines: string[] = [];
const session = (id: string, taskType = "subagent_child", more: Any = {}) => ({
  id, projectID: "project", taskType, slug: id, directory: "/workspace", title: id, version: "test",
  time: { created: 1, updated: 100 }, ...more,
});
const assistant = (id: string, parts: Any[], more: Any = {}) => ({
  info: {
    id, sessionID: "parent", role: "assistant", time: { created: 10, completed: 20 }, parentID: "user",
    mode: "build", agent: "zcode", path: { cwd: "/workspace", root: "/workspace" }, cost: 0,
    tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } }, ...more,
  },
  parts,
});
const user = (id: string, parts: Any[], more: Any = {}) => ({
  info: { id, sessionID: "parent", role: "user", time: { created: 5 }, agent: "zcode", ...more }, parts,
});
const base = (id: string, message = "m") => ({ id, sessionID: "parent", messageID: message });
const text = (id: string, value: string, more: Any = {}) => ({ ...base(id), type: "text", text: value, ...more });
const tool = (id: string, state: Any, more: Any = {}) => ({
  ...base(`part-${id}`), type: "tool", callID: `call-${id}`, tool: "Agent", state, ...more,
});
const completed = (output: unknown, more: Any = {}) => ({
  status: "completed", input: { description: "Look", subagent_type: "Explore" },
  output: typeof output === "string" ? output : JSON.stringify(output), title: "Look", metadata: {},
  time: { start: 10, end: 20 }, ...more,
});
const running = (more: Any = {}) => ({ status: "running", input: { description: "Look" }, time: { start: 10 }, ...more });
const failed = (error: string, more: Any = {}) => ({ status: "error", input: { prompt: "Find it" }, error, time: { start: 10, end: 21 }, ...more });
const projection = (status: string, more: Any = {}) => ({
  id: "child", createdAt: new Date(1), updatedAt: new Date(2), mode: "build", status, turnCount: 1,
  totalTokenCount: 0, contextUsed: 0, contextWindow: 1, pendingPermissions: [], pendingSteerInputs: [],
  activeToolCalls: [], streamingToolLedger: [], backgroundTasks: [], targetCompletionVerifications: [],
  targetCompletionVerificationTimeline: [], ...more,
});
const event = (type: string, payload: Any, at = 15) => ({
  id: `event-${at}`, sessionId: "parent", type, timestamp: new Date(at), traceId: "trace", sequenceNumber: at, payload,
});
const task = (more: Any) => ({ taskId: "t", taskKind: "subagent", status: "running", ...more });
const ack = (id: string) => `Async agent launched successfully.\nagentId: ${id} (internal ID)\nThe agent is working in the background.`;
const background = { description: "Look", run_in_background: true };

const project = (label: string, messages: Any[], more: Any = {}) => {
  const input = {
    revision: 3, parentSession: session("parent", "interactive", more.parent), messages,
    childSessionsById: more.sessions ?? { child: session("child") }, childMessagesById: more.children ?? {},
    childProjectionsById: more.projections ?? {}, parentProjection: more.projection, parentEvents: more.events,
  };
  const output = Q.projectSessionSubagents({
    ...input,
    childSessionsById: new Map(Object.entries(input.childSessionsById)),
    childMessagesById: new Map(Object.entries(input.childMessagesById)),
    childProjectionsById: new Map(Object.entries(input.childProjectionsById)),
  });
  const ids = Q.collectSubagentChildSessionIds(input.parentSession, messages, input.parentEvents);
  lines.push(JSON.stringify({ kind: "project", label, input, ids, output }));
};
const one = (state: Any, more: Any = {}) => [assistant("m1", [tool("1", state, more)])];
const child = { childSessionId: "child", agentId: "a1" };
const childAnswer = (info: Any, parts: Any[] = [text("t", " done ")]) => ({ child: [assistant("c1", parts, info)] });

project("completed, output object", one(completed({ ...child, agentType: "Plan", description: "From output", result: "R" })));
project("completed, content blocks", one(completed({ ...child, content: [{ text: " one " }, { text: "" }, 3, { text: "two" }], result: "R" })));
project("not stored", one(completed(child)), { sessions: {} });
project("not a subagent", one(completed(child)), { sessions: { child: session("child", "interactive") } });
project("another tool", one(completed(child), { tool: "Read" }));
project("Task and subagent tools", [assistant("m1", [tool("1", completed({ childSessionId: "c1" }), { tool: "Task" }), tool("2", completed({ childSessionId: "c2" }), { tool: "subagent" })])], { sessions: { c1: session("c1"), c2: session("c2") } });
project("metadata of part and state", one(completed("{}", { input: {}, metadata: { childSessionId: "child", agentType: "FromState" } }), { metadata: { childSessionId: "lost", agentId: "from-part", description: "D" } }));
project("array output, no ids", one(completed("[1]")));
project("agent id only", one(completed({ agentId: "a9" })), { sessions: { sess_subagent_a9: session("sess_subagent_a9") } });
project("acknowledgement, background", one(completed(ack("a9"), { input: background })), { sessions: { sess_subagent_a9: session("sess_subagent_a9") } });
project("acknowledgement, foreground, child ended", one(completed(ack("a9"))), { sessions: { sess_subagent_a9: session("sess_subagent_a9") }, children: { sess_subagent_a9: [assistant("c1", [text("t", "out")])] } });
project("acknowledgement, id on the next line", one(completed("x agentId: no\nagentId:\n  a9(z", { input: background })), { sessions: { sess_subagent_a9: session("sess_subagent_a9") } });
project("acknowledgement at the start", one(completed("agentId: a9", { input: background })), { sessions: { sess_subagent_a9: session("sess_subagent_a9") } });
project("acknowledgement, background, child answered", one(completed(ack("a9"), { input: background })), { sessions: { sess_subagent_a9: session("sess_subagent_a9") }, children: { sess_subagent_a9: [assistant("c1", [text("t", "out")])] } });
project("async_launched, child failed", one(completed({ ...child, status: "async_launched" })), { children: childAnswer({ error: { name: "ProviderError", data: { detail: "broken" } } }, []) });
project("async_launched, child aborted", one(completed({ ...child, status: "async_launched" })), { children: childAnswer({ error: { name: "MessageAbortedError" } }) });
project("async_launched, child in a tool round", one(completed({ ...child, status: "async_launched" })), { children: childAnswer({ finish: "tool-calls" }, [tool("x", running(), { tool: "Bash" })]) });
project("async_launched, recovery discarded", one(completed({ ...child, status: "async_launched" })), { children: childAnswer({ error: { name: STREAM_RECOVERY_DISCARDED_ERROR_NAME, data: { message: "gone" } } }) });
project("async_launched, finish without completed, ignored text", one(completed({ ...child, status: "async_launched" })), { children: childAnswer({ time: { created: 1 }, finish: "stop" }, [text("t", "hidden", { ignored: true }), text("u", "seen")]) });
project("output status stopped", one(completed({ ...child, status: "stopped" })));
project("output status error", one(completed({ ...child, status: "error" })));
project("tool error", one(failed("Provider failed", { metadata: child })));
project("tool error, interrupted", one(failed("Request INTERRUPTED by user", { metadata: child })));
project("tool running, no projection", one(running({ metadata: child })));
project("tool running, parent projection", one(running({ metadata: child })), { projection: projection("running") });
project("tool pending", [assistant("m1", [tool("1", { status: "pending", input: {}, raw: "" }, { metadata: child })])], { projection: projection("running") });
project("active tool call", one(completed(child)), { projection: projection("running", { activeToolCalls: [{ toolCallId: "call-1", toolName: "Agent", status: "running" }] }) });
project("child waiting", one(completed(child)), { projections: { child: projection("waiting") } });
project("child error", one(completed(child)), { projections: { child: projection("error") } });
project("background blocked", one(completed(child)), { projection: projection("running", { backgroundTasks: [task({ childSessionId: "child", blocked: true, startedAt: new Date(7) })] }) });
project("background ends", [assistant("m1", ["completed", "cancelled", "failed", "timed_out", "spawn_error", "lost"].map((status) => tool(status, completed({ childSessionId: status, agentId: status }))))], {
  sessions: Object.fromEntries(["completed", "cancelled", "failed", "timed_out", "spawn_error", "lost"].map((id) => [id, session(id)])),
  projection: projection("idle", { backgroundTasks: ["completed", "cancelled", "failed", "timed_out", "spawn_error", "lost"].map((status, index) => task({ taskId: index % 2 ? status : "other", toolCallId: index % 2 ? undefined : `call-${status}`, status, startedAt: new Date(index), completedAt: new Date(50 + (index % 3)) })) }),
});
project("events: spawned and stopped", one(running()), {
  events: [
    event("subagent_spawned", { ...child, parentToolCallId: "call-1", agentType: "Plan", prompt: "P" }, 12),
    event("tool_call_started", { ...child, parentToolCallId: "call-1", agentType: "Wrong" }, 13),
    event("subagent_spawned", { childSessionId: "nobody" }, 14),
    event("subagent_stopped", { parentToolCallId: "call-1", status: "stopped", error: "E", description: "D" }, 30),
  ],
});
project("events: failed, success", [assistant("m1", [tool("1", running()), tool("2", running())])], {
  sessions: { c1: session("c1"), c2: session("c2") },
  events: [
    event("subagent_stopped", { parentToolCallId: "call-1", childSessionId: "c1", status: "failed", summaryText: "S", result: "R" }, 30),
    event("subagent_stopped", { parentToolCallId: "call-2", childSessionId: "c2" }, 30),
  ],
});
project("same child twice, order of equal ends", [assistant("m1", [tool("1", completed({ childSessionId: "sess_b" })), tool("2", completed({ childSessionId: "sess_a-1" }))]), assistant("m2", [tool("3", completed({ childSessionId: "sess_b", description: "again" })), tool("4", completed({ childSessionId: "sess_a_1" }))])], { sessions: { sess_b: session("sess_b"), "sess_a-1": session("sess_a-1"), sess_a_1: session("sess_a_1") } });
project("rewound branch", [user("u1", [text("t", "one")]), assistant("m1", [tool("1", completed({ childSessionId: "c1" }))]), user("u2", [text("t", "two")]), assistant("m2", [tool("2", completed({ childSessionId: "c2" }))])], { sessions: { c1: session("c1"), c2: session("c2") }, parent: { revert: { messageID: "u2", targetMessageID: "u2", keptMessageIDs: ["u1", "m1"] } } });

const ended = Array.from({ length: 5 }, (_, index) => ({ childSessionId: `child-${index}`, subagentType: "Explore", title: `C${index}`, status: "success", endedAt: index < 2 ? 90 : 90 - index }))
  .sort((l, r) => r.endedAt - l.endedAt || r.childSessionId.localeCompare(l.childSessionId));
const page = (label: string, cursor: string | undefined, limit: number, input: Any[] = ended) => {
  const result = Q.paginateEndedSubagents(input, { cursor, limit });
  lines.push(JSON.stringify({ kind: "page", label, input, cursor: cursor ?? null, limit, ids: result.items.map((i: Any) => i.childSessionId), nextCursor: result.nextCursor ?? null }));
  return result.nextCursor as string | undefined;
};
const second = page("first", undefined, 1);
const third = page("second, equal ends", second, 2);
page("third", third, 2);
page("whole", undefined, 5);
page("not base64 json", "%%%", 2);
page("no end in it", Buffer.from('{"childSessionId":"x"}').toString("base64url"), 2);
page("past the last", Buffer.from('{"childSessionId":"a","endedAt":0}').toString("base64url"), 2);
page("empty", undefined, 2, []);
page("no end", undefined, 1, [{ childSessionId: "z", subagentType: "x", title: "t", status: "lost" }, { childSessionId: "y", subagentType: "x", title: "t", status: "lost" }]);

const transcript = (label: string, input: Any[]) =>
  lines.push(JSON.stringify({ kind: "transcript", label, input, output: T.projectSessionTranscript(input) }));
const display = { kind: "file_diff", filePath: "/w/a.ts", additions: 1, deletions: 1, truncated: false, structuredPatch: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ["-old", "+new"] }] };
transcript("text only", [user("u", [text("a", "one"), text("b", "two")]), assistant("m", [text("a", "A"), text("b", "B")])]);
transcript("blank", [user("u", [text("a", " \n\u00a0")]), assistant("m", [text("a", "  ")]), assistant("n", [])]);
transcript("user file and agent", [user("u", [text("a", "x"), { ...base("f"), type: "file", mime: "text/plain", filename: "a.txt", url: "file:///a" }, { ...base("g"), type: "file", mime: "text/plain", url: "file:///b" }, { ...base("h"), type: "agent", name: "Plan" }])]);
transcript("ignored text", [user("u", [text("a", "x", { ignored: true })]), assistant("m", [text("a", "x", { ignored: true }), text("b", "y")])]);
transcript("reasoning and tool", [assistant("m", [{ ...base("r"), type: "reasoning", text: "hmm", time: { start: 1 } }, text("a", "A"), tool("1", completed("out")), text("b", "B")])]);
transcript("tool states", [assistant("m", [tool("1", { status: "pending", input: { a: 1 }, raw: "" }), tool("2", running({ title: "" })), tool("3", running({ title: "T" })), tool("4", failed("bad"))])]);
transcript("display in valid metadata", [assistant("m", [tool("1", completed("out", { metadata: { schemaVersion: 1, display } }))])]);
transcript("display in other metadata", [assistant("m", [tool("1", completed("out", { metadata: { display } }))])]);
transcript("display of no kind", [assistant("m", [tool("1", completed("out", { metadata: { display: { kind: "nothing" } } }))])]);
transcript("same part twice", [assistant("m", [text("a", "old"), text("b", "B"), text("a", "new")])]);
transcript("summaries", [user("u", [text("a", "x")], { summary: { diffs: [] } }), assistant("m", [text("a", "S")], { summary: true }), assistant("n", [text("a", "kept")], { summary: false })]);
transcript("goal continuation", [user("u", [text("a", "go", { synthetic: true, metadata: { source: "goal-continuation", visibility: "model-only" } })], { source: "goal-continuation", synthetic: true, visibility: "model-only" })]);
transcript("task notification", [user("u", [text("a", "<task-notification>x</task-notification>")], { synthetic: true })]);
transcript("system reminder text", [user("u", [text("a", "<system-reminder>x</system-reminder>")])]);

writeFileSync(`${process.cwd()}/lanes/t18/subagent_query_probe.out`, `${lines.join("\n")}\n`);
const count: Record<string, number> = {};
for (const line of lines) count[JSON.parse(line).kind] = (count[JSON.parse(line).kind] ?? 0) + 1;
console.log(JSON.stringify(count));
