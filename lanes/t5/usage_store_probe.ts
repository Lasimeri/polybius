// Probe (lane t5, eighth run, R-T5-17): the original's recordToolUsageFromEvent over a plain
// runtime object, once with a session store that is not a usage store and once with one that
// is. Prints every upsertToolUsage record as JSON.
import { recordToolUsageFromEvent } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/usage-observability.ts";

const calls: unknown[] = [];
const usageStore = {
  recordModelUsage: async () => {},
  upsertTurnUsage: async () => {},
  upsertToolUsage: async (record: unknown) => {
    calls.push(record);
  },
  pruneUsage: async () => {},
};
const plainStore = {};
const runtime = (sessionStore: unknown) => ({
  sessionStore,
  sessionId: "session_probe",
  registry: { get: () => undefined },
  logger: undefined,
});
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
await recordToolUsageFromEvent(runtime(plainStore) as never, event as never, trace as never);
console.log("plain store calls", calls.length);
await recordToolUsageFromEvent(runtime(usageStore) as never, event as never, trace as never);
console.log("usage store calls", calls.length);
console.log("record", JSON.stringify(calls[0]));
