// Lane t18 run 6, item 1: after a permission answer that carries a whole-tool allow rule for
// Bash (no rule content), does the original ask for the next, different Bash command in the
// same turn, and in the next turn? A scripted model calls Bash twice in turn 1 (`touch a.txt`,
// `touch b.txt`) and once in turn 2 (`touch c.txt`). The broker answers the first request with
// `permissionUpdates` = addRules allow Bash (no content) to the project, later ones allow once.
// Printed: every request the broker received (tool, rule, reason) per turn.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/always_allow_probe.ts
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
const destination = process.env.DEST ?? "projectSettings";
const dir = `${scratch}always-${Date.now()}/project`;
mkdirSync(dir, { recursive: true });
let n = 0;
let turn = 1;
const asked: string[] = [];
const app = (await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker: {
    requestPermission: async (request: Record<string, any>) => {
      asked.push(`turn ${turn}: ${JSON.stringify({ tool: request.toolName, input: request.input?.command, rule: request.ruleId, reason: request.reason, mode: request.approvalMode })}`);
      if (asked.length === 1) {
        return {
          decision: "allow",
          resolvedAt: new Date(),
          permissionUpdates: [{ type: "addRules", behavior: "allow", destination, rules: [{ toolName: "Bash" }] }],
        };
      }
      return { decision: "allow", resolvedAt: new Date() };
    },
  } as never,
  modelExecutor: {
    generateText: async () => {
      n += 1;
      const call = (id: string, command: string) => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id, name: "Bash", input: { command, description: "Touch" } }], usage });
      if (n === 1) return call("call_1", "touch a.txt");
      if (n === 2) return call("call_2", "touch b.txt");
      if (n === 3) return { finishReason: "stop", text: "Touched.", usage };
      if (n === 4) return call("call_3", "touch c.txt");
      return { finishReason: "stop", text: "Again.", usage };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("always"),
})) as Record<string, (...args: never[]) => Promise<unknown>>;
const results: string[] = [];
const onEvent = (event: Record<string, any>) => {
  if (/tool_call_result|tool_call_error/.test(String(event.type))) results.push(`turn ${turn}: ${event.type}`);
};
await app.submitPrompt("Touch both." as never, { onEvent } as never);
turn = 2;
await app.submitPrompt("Touch c." as never, { onEvent } as never);
console.log(`destination ${destination}: asked ${asked.length}`);
for (const a of asked) console.log(`  ${a}`);
for (const r of results) console.log(`  ${r}`);
process.exit(0);
