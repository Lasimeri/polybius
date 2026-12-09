// Probe (lane t10): the module-private extractNestedModelUsage of
// runtime/methods/turn-nested-model-usage.ts, reached through emitNestedModelUsageEvents with a
// recording runtime stub (createEvent returns its payload, appendEvent does nothing).
import { emitNestedModelUsageEvents } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/turn-nested-model-usage.ts";

const outputs: unknown[] = [
  null,
  [1],
  { modelUsage: 3 },
  { modelUsage: [] },
  { modelUsage: {} },
  { modelUsage: { inputTokens: 5, outputTokens: "7", totalTokens: 1.5, cacheReadTokens: null, reasoningTokens: 0, serverToolUse: { webFetchRequests: 2, webSearchRequests: "x" } } },
  { modelUsage: { serverToolUse: [1] } },
];
for (const output of outputs) {
  const events: unknown[] = [];
  const runtime = {
    createEvent: (_t: unknown, payload: unknown) => payload,
    appendEvent: async () => {},
  };
  await emitNestedModelUsageEvents(runtime as never, { events: events as never, results: [{ output }] as never, traceContext: {} as never });
  console.log(JSON.stringify({ output, usage: events.length ? (events[0] as { usage: unknown }).usage : null }));
}
