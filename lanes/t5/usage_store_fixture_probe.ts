// Seventeenth run of lane t5: pins `usage_observability::a_tool_usage_record_reaches_only_a_usage_store`
// over the original's own runtime fixture (createTestAgentRuntime) with the original's recording
// session store (tests/subagent-test-store.ts), once as it is and once with the four usage methods
// added (the duck test of `asUsageStore`). Prints every upsertToolUsage record as JSON.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t5/scratch/home ./x js lanes/t5/usage_store_fixture_probe.ts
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
const { recordToolUsageFromEvent } = await import(
  `${B}/core/src/runtime/methods/usage-observability.ts`
);

const SESSION = "00000000-0000-4000-8000-000000000001";
const build = (sessionStore: unknown) =>
  createTestAgentRuntime(createSessionId(SESSION), { workingDirectory: "/work/probe" }, {
    eventStore: createTestSessionEventStore(),
    sessionStore,
  }) as Record<string, any>;

const calls: unknown[] = [];
const trace = { traceId: "trace_ctx", spanId: "span_ctx", turnId: "turn_ctx" };
const event = {
  id: "event_1",
  sessionId: "session_probe",
  type: "tool_call_scheduled",
  timestamp: new Date(1700000000000),
  traceId: "trace_event",
  sequenceNumber: 1,
  payload: { toolCallId: "call_1", toolName: "Read" },
};

const plain = createRecordingSubagentSessionStore();
await recordToolUsageFromEvent(build(plain) as never, event as never, trace as never);
console.log("plain store calls", calls.length);

const usage = Object.assign(createRecordingSubagentSessionStore(), {
  recordModelUsage: async () => {},
  upsertTurnUsage: async () => {},
  upsertToolUsage: async (record: unknown) => {
    calls.push(record);
  },
  pruneUsage: async () => {},
});
await recordToolUsageFromEvent(build(usage) as never, event as never, trace as never);
console.log("usage store calls", calls.length);
console.log("record", JSON.stringify(calls[0]));
