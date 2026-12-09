// Probe (lane t10): buildModelMessageTailDiagnostics of runtime/methods/context-usage.ts.
import { buildModelMessageTailDiagnostics } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts";

const messages = [
  { role: "system", content: "sys" },
  { role: "user", content: [{ type: "text", text: "hé" }, { type: "text", text: "" }] },
  { role: "assistant", content: "", toolCalls: [{ id: "c1", name: "read", input: {} }] },
  { role: "tool", content: "out", toolCallId: "c1", toolName: "read" },
];
const call = (limit?: number) =>
  JSON.stringify((buildModelMessageTailDiagnostics as Function).call({}, messages, limit));
for (const limit of [undefined, 2, 0, -1, 2.7]) {
  console.log(String(limit), call(limit));
}
