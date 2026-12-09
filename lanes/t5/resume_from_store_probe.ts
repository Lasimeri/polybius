// Eighteenth run of lane t5: pins `resume::runtime_tests::resume_*`.
// Stores a short session in the original's recording store (tests/subagent-test-store.ts), resumes
// a fresh runtime of the original's fixture (createTestAgentRuntime) from it with resumeFromStore
// and prints the result, the message history entries, the todos, the target state, the runtime
// state the resume sets and the stored events (type and payload).
// Cases: user+assistant, tool call with result, empty session, a store without the optional
// sessionEntries/saveSessionEntry, no session store, an unknown session.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/resume_from_store_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t5/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createRecordingSubagentSessionStore } = await import(`${B}/core/tests/subagent-test-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { resumeFromStore } = await import(`${B}/core/src/runtime/methods/resume.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const sid = createSessionId(SESSION);
const user = {
  id: "msg_u1", sessionID: sid, role: "user", time: { created: 1000 }, agent: "build",
};
const userText = {
  id: "prt_u1", sessionID: sid, messageID: "msg_u1", type: "text", text: "hello",
};
const assistant = {
  id: "msg_a1", sessionID: sid, role: "assistant", time: { created: 1001, completed: 1002 },
  parentID: "msg_u1", mode: "build", agent: "build", path: { cwd: "/work/probe", root: "/work/probe" },
  cost: 0, tokens: { input: 1, output: 2, reasoning: 0, cache: { read: 0, write: 0 } },
};
const assistantText = {
  id: "prt_a1", sessionID: sid, messageID: "msg_a1", type: "text", text: "hi there",
};
const toolPart = {
  id: "prt_a2", sessionID: sid, messageID: "msg_a1", type: "tool", callID: "call_1", tool: "Read",
  state: {
    status: "completed", input: { file_path: "/work/probe/a.txt", offset: 5, limit: 1 },
    output: "line", title: "a.txt", metadata: {}, time: { start: 1001, end: 1002 },
  },
};

async function makeStore(withOptional: boolean, parts: { messages: unknown[]; parts: unknown[] }) {
  const store = createRecordingSubagentSessionStore() as Record<string, any>;
  if (!withOptional) {
    delete store.sessionEntries;
    delete store.saveSessionEntry;
  }
  await store.createSession({
    id: sid, projectID: "p", slug: "s", directory: "/work/probe", title: "t", version: "1",
    time: { created: 5 },
  });
  for (const m of parts.messages) await store.saveMessage(m);
  for (const p of parts.parts) await store.savePart(p);
  return store;
}

async function run(label: string, sessionStore: unknown, sessionExists = true) {
  const eventStore = createTestSessionEventStore();
  const runtime = createTestAgentRuntime(
    sessionExists ? sid : createSessionId("00000000-0000-4000-8000-000000000002"),
    { workingDirectory: "/work/start" },
    { eventStore, sessionStore },
  ) as Record<string, any>;
  try {
    const result = await resumeFromStore.call(runtime, {
      traceContext: { traceId: "trace-1", turnId: "turn-1" },
    });
    console.log(label, "result", JSON.stringify(result));
  } catch (error) {
    console.log(label, "error", (error as Error).message);
    return;
  }
  const entries = runtime.messageHistory.toRuntimeEntries();
  console.log(label, "entry count", entries.length, "context prefix", runtime.messageHistory.getContextPrefixCount?.());
  // The system prompt entries are the fixture's context prefix; the rest is the resumed history.
  console.log(label, "entries", JSON.stringify(
    entries.filter((e: any) => !(e.message && e.message.role === "system")),
  ));
  console.log(label, "state", JSON.stringify({
    workingDirectory: runtime.workingDirectory,
    turnNumber: runtime.turnNumber,
    latestConversationMessageId: runtime.latestConversationMessageId,
    latestAssistantMessageId: runtime.latestAssistantMessageId,
    lastAssistantCompletedAtMs: runtime.lastAssistantCompletedAtMs,
    sessionPersisted: runtime.sessionPersisted,
    branchGeneration: runtime.branchGeneration,
    mode: runtime.config.mode,
    planEnabled: runtime.config.planEnabled,
    taskType: runtime.config.taskType,
  }));
  console.log(label, "todos", JSON.stringify(await runtime.readSessionTodosForContext({ traceId: "t" })));
  console.log(label, "target", JSON.stringify(await runtime.readSessionTargetForContext({ traceId: "t" })));
  const events = await eventStore.getEvents(runtime.sessionId);
  console.log(label, "events", JSON.stringify(events.map((e: any) => [e.type, e.payload])));
}

await run("plain", await makeStore(true, { messages: [user, assistant], parts: [userText, assistantText] }));
await run("tool", await makeStore(true, { messages: [user, assistant], parts: [userText, assistantText, toolPart] }));
await run("empty", await makeStore(true, { messages: [], parts: [] }));
await run("nooptional", await makeStore(false, { messages: [user, assistant], parts: [userText, assistantText] }));
await run("nostore", undefined);
await run("unknown", createRecordingSubagentSessionStore());
