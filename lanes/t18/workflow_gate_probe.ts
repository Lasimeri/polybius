// Lane t18 run 6, item 2: the tools the original offers in its first request with the runtime
// configuration's `dynamicWorkflowEnabled` unset, true and false (the CLI's TUI passes false
// unless --workflow-mode enables it). Printed per setting: the count and the names in order.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/workflow_gate_probe.ts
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
for (const enabled of [undefined, true, false]) {
  const dir = `${scratch}wfgate-${Date.now()}/project`;
  mkdirSync(dir, { recursive: true });
  let names: string[] = [];
  const app = (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    modelExecutor: {
      generateText: async (input: Record<string, any>) => {
        const tools = input.tools ?? input.request?.tools ?? {};
        names = Array.isArray(tools) ? tools.map((t: any) => t.name) : Object.keys(tools);
        return { finishReason: "stop", text: "Done.", usage };
      },
    } as never,
    runtimeConfig: { workingDirectory: dir, ...(enabled === undefined ? {} : { dynamicWorkflowEnabled: enabled }) },
    sessionId: createSessionId("wfgate"),
  })) as Record<string, (...args: never[]) => Promise<unknown>>;
  await app.submitPrompt("Hi." as never, {} as never);
  console.log(`dynamicWorkflowEnabled ${String(enabled)}: ${names.length} ${names.join(",")}`);
}
process.exit(0);
