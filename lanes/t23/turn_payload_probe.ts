// Lane t23 run 2: the ORIGINAL's session event payloads of one turn, with every optional key made
// to appear. The assembled app (createZCodeApp through the registry backed test helper) runs
// turns on a scripted model; `runtime.executeTurn` gets the options directly.
// One JSON array per line: [case, event type, payload]. Masked: ids, times, durations, paths.
// Run (repository root):
//   HOME=$PWD/lanes/t23/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/turn_payload_probe.ts
// (writes lanes/t23/turn_payload_probe.out)
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const scratch = `${process.cwd()}/lanes/t23/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t23/scratch");
const dir = `${scratch}turn-${Date.now()}/project`;
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/notes.txt`, "hello\n");

const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const file = `${dir}/notes.txt`;
async function* streamText(request: { messages: { role: string }[] }) {
  if (JSON.stringify(request.messages).includes("TOOLS") && request.messages.at(-1)?.role !== "tool") {
    yield { type: "start" };
    yield { type: "reasoning_start", id: "r" };
    yield { type: "reasoning_delta", id: "r", text: "think" };
    yield { type: "reasoning_end", id: "r" };
    yield { type: "tool_input_start", id: "call_1", toolName: "Read", providerExecuted: false };
    yield { type: "tool_input_delta", id: "call_1", delta: "{\"file_path\":" };
    yield { type: "tool_input_delta", id: "call_1", delta: `${JSON.stringify(file)}}` };
    yield { type: "tool_input_end", id: "call_1" };
    yield { type: "tool_call", toolCall: { id: "call_1", name: "Read", input: { file_path: file } } };
    yield { type: "tool_input_start", id: "call_2", toolName: "Read" };
    yield { type: "tool_input_delta", id: "call_2", delta: "{}" };
    yield { type: "finish", finishReason: "tool-calls", usage };
    return;
  }
  yield { type: "start" };
  yield { type: "text_start", id: "t" };
  yield { type: "text_delta", id: "t", text: "Answer." };
  yield { type: "text_end", id: "t" };
  yield { type: "finish", finishReason: "stop", usage };
}
const mask = (text: string) => text.replaceAll(dir, "<dir>")
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>").replace(/msg_[0-9a-z]+_/g, "msg_")
  .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>").replace(/\b1[78]\d{11}(\.\d+)?\b/g, "0")
  .replace(/"(durationMs|duration)":\d+(\.\d+)?/g, "\"$1\":0");
const LOG: string[] = [];
const newApp = async (name: string) => (await createRegistryBackedTestApp({
  skipUserConfig: true, env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  modelExecutor: { generateText: async () => ({ finishReason: "stop", text: "Title", usage }), streamText } as never,
  runtimeConfig: { workingDirectory: dir, modelStreaming: "on" },
  sessionId: createSessionId(name),
})) as never as { runtime: { executeTurn: (...args: unknown[]) => Promise<unknown>; subscribeEvents: (sink: unknown) => () => void }; close: () => Promise<void> };
const turn = async (name: string, input: string, attachments: unknown, options: unknown, types: string[]) => {
  const app = await newApp(name);
  const off = app.runtime.subscribeEvents({ onSessionEvent: (event: { type: string; payload: unknown }) => {
    if (types.includes(event.type)) LOG.push(mask(JSON.stringify([name, event.type, event.payload])));
  } });
  try { await app.runtime.executeTurn(input, attachments, options); }
  catch (error) { LOG.push(mask(JSON.stringify([name, "ERROR", (error as Error).message]))); }
  off();
  await app.close();
};
const T = ["turn_started", "turn_complete"];
await turn("none", "hi", undefined, undefined, T);
await turn("empty options", "hi", undefined, {}, T);
await turn("input id", "hi", undefined, { inputId: "in_1" }, T);
await turn("automation", "hi", undefined, { inputId: "in_1", automationId: "auto_1", offPeakTaskId: "off_1" }, T);
await turn("off peak", "hi", undefined, { offPeakTaskId: "off_1", offPeakRunType: "resume" }, T);
await turn("off peak without type", "hi", undefined, { offPeakTaskId: "off_1" }, T);
await turn("source", "hi", undefined, { inputSource: "workflow_launch", inputVisibility: "model-only", originMeta: { backgroundSource: "bash", workId: "work_1", title: "Title" }, epilogueStart: 0, backgroundSource: "subagent", targetId: "target_1", intent: { planEnabled: false, sourceCommandId: "command_1", queueItemId: "command_1", clientId: "cli", kind: "sendText", text: "hi", admissionSeq: 1, admittedAt: 2, requestedDelivery: "auto", admittedDelivery: "startNow" } }, T);
await turn("attachments", "hi", [{ type: "file", path: file }], {}, T);
await turn("streaming", "TOOLS", undefined, undefined, ["model_streaming", ...T]);
writeFileSync(`${process.cwd()}/lanes/t23/turn_payload_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows written`);
process.exit(0);
