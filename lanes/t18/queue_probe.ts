// Lane t18 run 3, item 2: what the original does with a prompt sent while a turn runs.
// The original's assembled app (createZCodeApp through the registry backed test helper) with a
// scripted model: the first request streams "Reading. ", waits until the probe has sent the
// second prompt (`sendInput`, delivery auto, the active turn id), then ends; every later request
// answers at once. Printed: the admission answer, every session event until 2 s after the first
// turn's end, the last user text of every model request.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/queue_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const dir = `${scratch}queue-${Date.now()}/project`;
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/notes.txt`, "hello\n");

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const textOf = (m: { content: unknown }): string =>
  typeof m.content === "string"
    ? m.content
    : Array.isArray(m.content)
      ? (m.content as Array<Record<string, unknown>>).map((b) => (typeof b.text === "string" ? b.text : `[${String(b.type)}]`)).join(" | ")
      : JSON.stringify(m.content);
const requests: string[] = [];
let release: () => void = () => {};
const released = new Promise<void>((resolve) => (release = resolve));
let firstStreaming: () => void = () => {};
const streaming = new Promise<void>((resolve) => (firstStreaming = resolve));
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
async function* streamText(request: Record<string, unknown>) {
  const messages = request.messages as Array<{ role: string; content: unknown }>;
  const n = requests.length + 1;
  const users = messages.filter((m) => m.role === "user").map(textOf).map((t) => t.slice(-60));
  requests.push(`request ${n}: ${messages.length} messages; user texts ${JSON.stringify(users)}`);
  yield { id: "t", type: "text_start" };
  if (n === 1) {
    yield { id: "t", text: "Reading. ", type: "text_delta" };
    firstStreaming();
    await released;
    if (process.env.TOOL === "1") {
      // As tests/runtime_loop.rs: after the pause the first request calls Read.
      yield { id: "t", type: "text_end" };
      yield { toolCall: { id: "call_q", name: "Read", input: { file_path: `${dir}/notes.txt` } }, type: "tool_call" };
      yield { finishReason: "tool-calls", type: "finish", usage };
      return;
    }
    yield { id: "t", text: "First answer.", type: "text_delta" };
  } else {
    yield { id: "t", text: `Answer ${n}.`, type: "text_delta" };
  }
  yield { id: "t", type: "text_end" };
  yield { finishReason: "stop", type: "finish", usage };
}
const events: string[] = [];
const t0 = Date.now();
const record = (where: string) => (event: Record<string, unknown>) => {
  const payload = JSON.stringify(event.payload ?? {});
  events.push(`${Date.now() - t0}ms ${where} ${String(event.type)} ${payload.slice(0, 220)}`);
};
const app = (await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  modelExecutor: {
    generateText: async () => ({ finishReason: "stop", text: "Title", usage }),
    streamText,
  } as never,
  runtimeConfig: { workingDirectory: dir, modelStreaming: "on" },
  eventSink: { emit: record("sink"), push: record("sink") } as never,
  sessionId: createSessionId("queue"),
})) as Record<string, (...args: never[]) => Promise<unknown>>;

let activeTurn: string | undefined;
const onEvent = (event: Record<string, unknown>) => {
  record("turn1")(event);
  const payload = (event.payload ?? {}) as Record<string, unknown>;
  if (event.type === "turn_started" && typeof payload.turnId === "string") activeTurn = payload.turnId;
  if (!activeTurn && typeof event.turnId === "string") activeTurn = event.turnId as string;
};
const first = app.submitPrompt("First prompt." as never, { onEvent } as never);
await streaming;
console.log(`active turn id known: ${activeTurn !== undefined}`);
const admission = (await app.sendInput("Second prompt." as never, {
  delivery: "auto",
  expectedTurnId: activeTurn,
  onEvent: record("input"),
} as never)) as Record<string, unknown>;
console.log(`admission ${JSON.stringify({ ...admission, completion: admission.completion ? "promise" : undefined })}`);
release();
const result = (await first) as Record<string, unknown>;
const ended = Date.now() - t0;
console.log(`first turn result response ${JSON.stringify(result.response)} at ${ended}ms`);
if (admission.completion) console.log(`admission completion ${JSON.stringify(((await admission.completion) as Record<string, unknown>).response)}`);
await sleep(2000);
for (const line of requests) console.log(line);
for (const line of events) console.log(line);
process.exit(0);
