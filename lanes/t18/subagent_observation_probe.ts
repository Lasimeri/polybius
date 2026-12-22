// Lane t18 run 15, item 1: what `readSubagents` and `readSubagentTranscript` of the original's
// assembled application return for a foreground subagent (after its turn) and for a background
// one (while it waits, after it ended). The harness of child_background_probe.ts, with the
// prompts and the texts of the two subagent scenarios of crates/polybius/tests/runtime_screen.rs.
// Random ids are printed as ID, times as numbers' presence (T). Events of a transcript are
// printed as their types.
// Run 16: `modelStreaming: "on"`, as the terminal interface submits every prompt
// (cli/src/tui-prompt-handler.ts line 174; the child inherits it), and the background state is
// read once the child's request reached the model. The scripted executor stands where the
// network adapter is, so no `model_network_status` event is recorded here.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/subagent_observation_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
type Any = any;
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
const text = (m: Any) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const lines: string[] = [];
const mask = (value: Any): Any => JSON.parse(JSON.stringify(value, (key, v) =>
  (key === "startedAt" || key === "endedAt") && typeof v === "number" ? "T" : key === "revision" || key === "sequenceNumber" ? (v > 0 ? "N" : v) : v,
).replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f-]{22}/g, "ID").replace(/agent_[0-9a-z]+/g, "agent_ID"));
const out = (label: string, value: Any) => lines.push(`${label}\t${JSON.stringify(mask(value))}`);

for (const background of [false, true]) {
  const name = background ? "background" : "foreground";
  const dir = `${scratch}observation-${name}-${Date.now()}`;
  mkdirSync(dir, { recursive: true });
  let release = () => {};
  const released = new Promise<void>((resolve) => { release = resolve; });
  if (!background) release();
  let asked = () => {};
  const childAsked = new Promise<void>((resolve) => { asked = resolve; });
  let parent = 0;
  const answer = async (messages: Any[]): Promise<Any> => {
    if (messages.some((m) => m.role === "user" && text(m).includes("CHILD-TASK-14"))) {
      asked();
      await released;
      return { finishReason: "stop", text: "CHILD-REPORT-14 done.", usage };
    }
    parent++;
    if (parent === 1)
      return { finishReason: "tool-calls", text: "", usage, toolCalls: [{ id: "call_agent", name: "Agent", input: {
        description: "Count files", prompt: "CHILD-TASK-14: count the files.", subagent_type: "general-purpose", ...(background ? { run_in_background: true } : {}) } }] };
    return { finishReason: "stop", text: parent === 2 ? "The child reported." : "Noted the report.", usage };
  };
  async function* streamText(request: Any) {
    const result = await answer(request.messages);
    // The adapter's first event of every stream (adapters/src/model/runner-normalization.ts).
    yield { type: "start" };
    for (const call of result.toolCalls ?? []) yield { toolCall: call, type: "tool_call" };
    if (result.text) {
      yield { id: "t", type: "text_start" };
      yield { id: "t", text: result.text, type: "text_delta" };
      yield { id: "t", type: "text_end" };
    }
    yield { finishReason: result.finishReason, type: "finish", usage };
  }
  const app = await createRegistryBackedTestApp({
    skipUserConfig: true, env: {},
    permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
    modelExecutor: { generateText: (request: Any) => answer(request.messages), streamText } as never,
    runtimeConfig: { workingDirectory: dir, modelStreaming: "on" },
    sessionId: createSessionId(`observation-${name}-${Date.now()}`),
  });
  const read = async (when: string) => {
    const directory = await app.readSubagents();
    out(`${name} ${when} directory`, directory);
    for (const id of directory.childSessionIds) {
      const { events, ...rest } = await app.readSubagentTranscript(id);
      out(`${name} ${when} transcript`, { ...rest, events: [...new Set(events.map((e: Any) => e.type))] });
    }
  };
  await read("before");
  await app.submitPrompt("Use a child.", { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) });
  await childAsked;
  await new Promise((resolve) => setTimeout(resolve, 300));
  await read("after the turn");
  if (background) {
    release();
    await new Promise((resolve) => setTimeout(resolve, 2000));
    await read("after the child");
  }
  await app.readSubagentTranscript("sess_nobody").catch((error: Error) => out(`${name} stranger`, String(error)));
  await (app as Any).close?.();
}
writeFileSync(`${process.cwd()}/lanes/t18/subagent_observation_probe.out`, `${lines.join("\n")}\n`);
console.log(`subagent_observation_probe: ${lines.length} lines`);
process.exit(0);
