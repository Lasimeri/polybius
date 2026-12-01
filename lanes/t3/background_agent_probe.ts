// What the original does with a background subagent that asks for approval while no turn of the
// parent runs (lane t3, BRIEF-8 part 1, the coordinator's D2): the real bootstrap app with a
// scripted model and a broker built like the CLI's (tui-prompt-handler.ts): it hands a request
// to the active turn's handler, and with none answers deny `No interactive approval handler
// configured for <tool>`. The parent's turn launches a general-purpose agent with
// run_in_background; the child asks for a Bash command only after that turn ended. Printed: the
// launch result, what the child's model reads for its call, whether the handler was asked,
// whether the command ran, the notice of the idle turn.
// Run: HOME=<scratch> ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/background_agent_probe.ts
import { existsSync, mkdirSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const dir = `${process.cwd()}/lanes/t3/scratch/background-agent-probe`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const call = (id: string, name: string, input: unknown) => ({
  finishReason: "tool-calls",
  text: "",
  toolCalls: [{ id, name, input }],
  usage,
});
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });

let active: ((request: Record<string, unknown>) => Promise<unknown>) | undefined;
let handlerCalls = 0;
const permissionBroker = {
  requestPermission: async (request: Record<string, unknown>) => {
    const requestPermission = active;
    if (!requestPermission) {
      return {
        decision: "deny",
        reason: `No interactive approval handler configured for ${request.toolName}`,
        resolvedAt: new Date(),
      };
    }
    return await requestPermission(request);
  },
};

let parentEnded!: () => void;
const parentDone = new Promise<void>((resolve) => {
  parentEnded = resolve;
});
let parentCalls = 0;
let childCalls = 0;
const lasts: string[] = [];
const target = `${dir}/made-by-background-child`;
const e = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker,
  eventStore: createInMemorySessionEventStore(),
  modelExecutor: {
    generateText: async (request: { messages: Msg[] }) => {
      if (isChild(request.messages)) {
        childCalls++;
        if (childCalls === 1) {
          await parentDone;
          return call("child_1", "Bash", { command: `touch ${target}`, description: "Make a file" });
        }
        const last = request.messages[request.messages.length - 1]!;
        out("E.child.toolResult.role", last.role);
        out("E.child.toolResult", text(last));
        return answer("The command was not allowed.");
      }
      parentCalls++;
      lasts.push(text(request.messages[request.messages.length - 1]!));
      return parentCalls === 1
        ? call("call_bg", "Agent", {
            description: "Make a file",
            prompt: "Create the file, then report.",
            subagent_type: "general-purpose",
            run_in_background: true,
          })
        : answer(`parent ${parentCalls}`);
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("background-agent-probe-e"),
});
active = async () => {
  handlerCalls++;
  return { decision: "allow", resolvedAt: new Date() };
};
try {
  await e.submitPrompt("Start a background agent.", {});
} finally {
  active = undefined;
}
parentEnded();
await new Promise((resolve) => setTimeout(resolve, 2000));
out("E.parentCalls", parentCalls);
out("E.childCalls", childCalls);
out("E.launchResult.head", lasts[1]?.split("\n")[0]);
out("E.lastHeads", lasts.map((last) => last.slice(0, 50)));
out("E.handlerCalls", handlerCalls);
out("E.fileMade", existsSync(target));
out("E.notice", lasts.find((last) => last.includes("<task-notification>")));
await (e as { close?: () => Promise<void> }).close?.();
process.exit(0);
