// Lane t18 run 9 item 5: the role and position of the compaction summary in the original's
// request after a `/compact`, with the model rule's `supportsMidConversationSystem` false (the
// registry-backed test model, as path B's rule since run 8). The real bootstrap app with a
// scripted model (the harness of child_date_probe.ts): turn 1 "Say one." -> "One.", then
// `/compact` -> "Summary of the talk.", then "Say two." -> "Two.". Printed: every request's
// messages (role, position, the first 160 characters), the system message shortened.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/compact_summary_role_probe.ts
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

const dir = `${scratch}compact-role-probe`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
let request = 0;
const answers = ["One.", "Summary of the talk.", "Two."];
const app = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  eventStore: createInMemorySessionEventStore(),
  modelExecutor: {
    generateText: async (req: { messages: Msg[] }) => {
      request++;
      console.log(`REQUEST ${request}`);
      req.messages.forEach((m, i) => {
        const t = text(m);
        const shown = m.role === "system" && i === 0 ? t.slice(0, 40) : t.slice(0, 160);
        console.log(`  [${i}] ${m.role} ${JSON.stringify(shown)}`);
      });
      return { finishReason: "stop", text: answers[request - 1] ?? "Extra.", usage };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("compact-role-probe"),
});
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
await app.submitPrompt("Say one.", allow);
const compacted = (await app.submitPrompt("/compact" as never, allow)) as Record<string, unknown>;
console.log("COMPACT RESULT keys", Object.keys(compacted ?? {}).join(","));
await app.submitPrompt("Say two.", allow);
await (app as { close?: () => Promise<void> }).close?.();
process.exit(0);
