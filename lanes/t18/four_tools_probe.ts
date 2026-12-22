// Lane t18 run 7, item 8: which of DeferredToolCall, Task, ToolSearch and WebSearch the
// original offers in its first request with path B's runtime configuration
// (`embeddedSearchBranchEnabled: false`, `dynamicWorkflowEnabled: false`, streaming on), and
// with each switch unset. Also: the registered tool names against the offered ones.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/four_tools_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const FOUR = ["DeferredToolCall", "Task", "ToolSearch", "WebSearch"];
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const configs: Array<[string, Record<string, unknown>]> = [
  ["path B", { embeddedSearchBranchEnabled: false, dynamicWorkflowEnabled: false, modelStreaming: "on" }],
  ["unset", {}],
];
for (const [label, extra] of configs) {
  const dir = `${scratch}four-${Date.now()}/project`;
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
      streamText: async (input: Record<string, any>) => {
        const tools = input.tools ?? input.request?.tools ?? {};
        names = Array.isArray(tools) ? tools.map((t: any) => t.name) : Object.keys(tools);
        throw new Error("probe: stream not scripted");
      },
    } as never,
    runtimeConfig: { workingDirectory: dir, ...extra },
    sessionId: createSessionId("four"),
  })) as Record<string, any>;
  try {
    await app.submitPrompt("Hi." as never, {} as never);
  } catch (error) {
    console.log(`${label}: submit ended: ${String(error).slice(0, 120)}`);
  }
  const registry = app.runtime?.getToolRegistry?.() ?? app.getRuntime?.()?.getToolRegistry?.();
  const registered: string[] = registry?.list?.().map((t: any) => t.name ?? t.definition?.name) ?? [];
  console.log(`${label}: offered ${names.length} ${names.join(",")}`);
  console.log(`${label}: of the four offered: ${FOUR.filter((n) => names.includes(n)).join(",") || "none"}`);
  console.log(`${label}: of the four registered: ${registered.length ? FOUR.filter((n) => registered.includes(n)).join(",") || "none" : "(registry not reachable)"}`);
}
process.exit(0);
