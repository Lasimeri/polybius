// Lane t18 run 13, item 2: what the original's assembled app answers to a TodoWrite call whose
// input lies outside its schema (`activeForm` given, `priority` missing; the input of the
// scenario `todo_write_with_input_outside_its_schema_on_both_paths`). A scripted model calls
// TodoWrite, then answers. Printed: the tool events and the tool message of the second request.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/todo_schema_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const inputs: Array<[string, unknown]> = [
  ["SCENARIO", { todos: [{ content: "Write the plan", status: "in_progress", activeForm: "Writing the plan" }] }],
  ["MISSING-ONLY", { todos: [{ content: "Write the plan", status: "in_progress" }] }],
  ["EXTRA-ONLY", { todos: [{ content: "Write the plan", status: "in_progress", priority: "high", activeForm: "Writing the plan" }] }],
];
for (const [label, input] of inputs) {
  const dir = `${scratch}todo-${Date.now()}/project`;
  mkdirSync(dir, { recursive: true });
  let n = 0;
  let second: unknown = null;
  const lines: string[] = [];
  const app = (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    modelExecutor: {
      generateText: async (request: Record<string, any>) => {
        n += 1;
        if (n === 1) return { finishReason: "tool-calls", text: "", toolCalls: [{ id: "call_t", name: "TodoWrite", input }], usage };
        second = request.messages ?? request.request?.messages ?? request.prompt;
        return { finishReason: "stop", text: "Done.", usage };
      },
    } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId("todo"),
  })) as Record<string, (...args: never[]) => Promise<unknown>>;
  const onEvent = (event: Record<string, unknown>) => {
    const t = String(event.type);
    if (/tool_call_result|tool_call_error|tool_call_completed/.test(t)) lines.push(`${t} ${JSON.stringify(event.payload ?? {}).slice(0, 900)}`);
  };
  await app.submitPrompt("Do the thing." as never, { onEvent } as never);
  console.log(`== ${label}`);
  for (const l of lines) console.log(`  ${l}`);
  const all = Array.isArray(second) ? second : [];
  const tool = all.filter((m: any) => m.role === "tool");
  console.log(`  tool messages of the second request: ${JSON.stringify(tool)}`);
}
process.exit(0);
