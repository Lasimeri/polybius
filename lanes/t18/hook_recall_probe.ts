// Lane t18 run 7, item 1: the original with an in-memory hook runner in the runtime's
// dependencies and one UserPromptSubmit callback hook that returns added context (the
// arrangement path B uses for the memory's recall block). Printed: every message of each
// request (role, index, full text), and the session's user-visible events after two turns.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/hook_recall_probe.ts
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const { createTestAgentRuntime } = await import(`${R}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${R}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${R}/core/tests/test-runtime-model.ts`);
const { createInMemoryHookRunner } = await import(`${R}/core/src/hooks/index.ts`);
const c = await import(`${R}/core/node_modules/@zcode/contracts/src/index.ts`);

const sessionId = c.createSessionId("hook-recall");
const eventStore = createTestSessionEventStore();
const hookRunner = createInMemoryHookRunner({});
hookRunner.register({
  event: c.HookEventName.UserPromptSubmit,
  callback: async (input: { prompt: string }) => ({
    hookSpecificOutput: {
      additionalContext: `RECALL-BLOCK for ${input.prompt}`,
      hookEventName: c.HookEventName.UserPromptSubmit,
    },
  }),
});
let n = 0;
const runtime = createTestAgentRuntime(sessionId, {}, {
  eventStore,
  hookRunner,
  modelFactory: createTestModelFactory({
    async generateText(request: { messages: Array<{ role: string; content: unknown }> }) {
      n += 1;
      console.log(`request ${n}: ${request.messages.length} messages`);
      request.messages.forEach((m, i) =>
        console.log(`  [${i}] ${m.role}: ${JSON.stringify(c.modelMessageContentToText(m.content as never))}`),
      );
      return {
        finishReason: "stop",
        text: `Answer ${n}.`,
        usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 },
        content: [{ type: "text", text: `Answer ${n}.` }],
      };
    },
  } as never),
});
await runtime.executeTurn("First prompt.");
await runtime.executeTurn("Second prompt.");
const events = await eventStore.getEvents(sessionId);
console.log("events:");
for (const e of events) {
  const p = JSON.stringify(e.payload ?? {});
  if (/prompt|RECALL|hook_context|Hook/i.test(p) || /user|hook/i.test(String(e.type))) {
    console.log(`  ${String(e.type)}: ${p.slice(0, 300)}`);
  }
}
process.exit(0);
