// Probe (lane t12, third run): persistSubagentMessageCommand of runtime/methods/subagent-messages.ts
// over the original's own test runtime (in-memory event store, no session store, an event sink
// that records every event). Prints, per midTurn value: the returned id's shape, the last runtime
// history entry, and the type and payload of every event the sink saw.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t12/scratch/home ./x js lanes/t12/messages_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t12/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${JSON.stringify(value === undefined ? "<undefined>" : value)}`);

for (const midTurn of [false, true]) {
  const events: any[] = [];
  const rt = createTestAgentRuntime(
    createSessionId(SESSION),
    { workingDirectory: "/work/probe" },
    {
      eventStore: createTestSessionEventStore(),
      eventSink: { onSessionEvent: async (event: any) => void events.push(event) },
    },
  ) as Record<string, any>;
  const { persistSubagentMessageCommand } = await import(
    `${B}/core/src/runtime/methods/subagent-messages.ts`
  );
  const id = await persistSubagentMessageCommand.call(
    rt,
    {
      kind: "subagent_message",
      id: "cmd_1",
      priority: "next",
      traceContext: { traceId: "trace_1" },
      responseId: "response_1",
      agentId: "agent_1",
      agentType: "Explore",
      childSessionId: "sess_child",
      childToolCallId: "call_child",
      parentToolCallId: midTurn ? "call_parent" : "",
      summary: "S",
      message: "M",
      text: "T",
    },
    midTurn,
  );
  const tag = midTurn ? "mid" : "idle";
  out(`${tag}.id_shape`, String(id).replace(/[0-9A-Za-z]{8,}$/, "<rand>"));
  const entries = rt.messageHistory.toRuntimeEntries();
  out(`${tag}.entry_count`, entries.length);
  out(`${tag}.last_entry`, entries.at(-1));
  out(
    `${tag}.events`,
    events.map((e) => ({ type: e.type, payload: e.payload })),
  );
}
