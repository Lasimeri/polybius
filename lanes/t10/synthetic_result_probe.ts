// Probe (lane t10): createSyntheticStreamedToolResult of
// runtime/methods/streaming-tool-synthetic-result.ts, run as it is; the clock- and id-dependent
// fields (startedAt, completedAt, partID) are dropped from the output.
import { createSyntheticStreamedToolResult } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/streaming-tool-synthetic-result.ts";

for (const reason of ["not_executed", "unknown_execution_state"] as const) {
  for (const input of [{ path: "a.txt" }, "raw", null]) {
    const r = createSyntheticStreamedToolResult({ id: "call_1", name: "Read", input } as never, reason);
    const { startedAt: _s, completedAt: _c, ...result } = r.result;
    console.log(JSON.stringify({ input: r.input, ledgerRecorded: r.ledgerRecorded, toolCallId: r.toolCallId, result }));
  }
}
