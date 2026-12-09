// Probe (lane t10): completedToolPartMetadata of runtime/methods/tool-part-metadata.ts, run as it is.
import { completedToolPartMetadata } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/tool-part-metadata.ts";

const base = { toolCallId: "c1", toolName: "t", success: true, output: null, durationMs: 0, startedAt: 0, completedAt: 0 };
for (const modelContent of [
  "plain",
  [{ type: "text", text: "x" }, { type: "tool_reference", toolName: "Read" }],
  undefined,
]) {
  console.log(JSON.stringify(completedToolPartMetadata({ ...base, modelContent } as never)));
}
