// Lane t18 run 8 item 5: does the original's child request (a foreground general-purpose Agent)
// carry the current date, and in which message (role, position)? The real bootstrap app with a
// scripted model (the harness of lanes/t3/agent_probe.ts). Printed per request of parent and
// child: every message's role and whether it holds `currentDate` or today's date.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/child_date_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createInMemorySessionEventStore } = await import(
  `${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`
);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const dir = `${scratch}child-date-probe`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const today = new Date().toISOString().slice(0, 10);
const show = (who: string, messages: Msg[]) =>
  messages.forEach((m, i) => {
    const t = text(m);
    const marks = [
      t.includes("currentDate") ? "currentDate" : "",
      t.includes(today) ? "today" : "",
    ].filter(Boolean);
    const at = t.indexOf("currentDate");
    const snippet = at >= 0 ? JSON.stringify(t.slice(Math.max(0, at - 30), at + 60)) : JSON.stringify(t.slice(0, 50));
    console.log(`${who} [${i}] ${m.role} ${marks.join("+") || "-"} ${snippet}`);
  });

let parent = 0;
let child = 0;
const app = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  eventStore: createInMemorySessionEventStore(),
  modelExecutor: {
    generateText: async (request: { messages: Msg[] }) => {
      if (isChild(request.messages)) {
        child++;
        show(`child ${child}`, request.messages);
        return { finishReason: "stop", text: "Child done.", usage };
      }
      parent++;
      show(`parent ${parent}`, request.messages);
      if (parent === 1) {
        return {
          finishReason: "tool-calls",
          text: "",
          toolCalls: [{ id: "call_agent", name: "Agent", input: { description: "Look", prompt: "Say done.", subagent_type: "general-purpose" } }],
          usage,
        };
      }
      return { finishReason: "stop", text: "Done.", usage };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("child-date-probe"),
});
await app.submitPrompt("Use an agent.", {
  requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }),
});
await (app as { close?: () => Promise<void> }).close?.();
process.exit(0);
