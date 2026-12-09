// Probe (lane t10): the module-private outputSizeBytes of runtime/methods/turn-tool-usage.ts,
// reached through recordToolUsageFromResult with a usage store stub that records its input.
import { recordToolUsageFromResult } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/turn-tool-usage.ts";

for (const output of ["abc", "é中\u{1f600}", { a: 1 }]) {
  let record: { outputBytes?: number; id?: string } = {};
  const store = {
    recordModelUsage() {}, upsertTurnUsage() {}, pruneUsage() {},
    upsertToolUsage(input: typeof record) { record = input; },
  };
  const runtime = { sessionStore: store, sessionId: "s1", registry: { get: () => undefined } };
  const now = new Date(0);
  await recordToolUsageFromResult(runtime as never, { toolCallId: "c1", toolName: "t", success: true, output, durationMs: 0, startedAt: now, completedAt: now } as never, { traceId: "tr" } as never);
  console.log(JSON.stringify({ output, outputBytes: record.outputBytes ?? null, id: record.id }));
}
