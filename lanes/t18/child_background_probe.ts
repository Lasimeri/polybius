// Lane t18 run 9 item 3 (R-T18-17): a foreground general-purpose child agent that runs a Bash
// command in the background (`run_in_background: true`). Printed: every request of parent and
// child (roles, the tool result text, any task-notification), the session events the app
// stores (types, in order), and where the completion notice goes (a later request of the
// parent, of the child, or none). The real bootstrap app with a scripted model (the harness of
// child_date_probe.ts). Scratch paths are printed as SCRATCH, task ids as ID.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/child_background_probe.ts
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

// The command: `echo done-bg` (ends at once) or, with PROBE_SLOW=1, `sleep 1 && echo done-bg`
// (ends after the child's last request).
const COMMAND = process.env.PROBE_SLOW === "1" ? "sleep 1 && echo done-bg" : "echo done-bg";
console.log("COMMAND", COMMAND);
const dir = `${scratch}child-background-probe`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const norm = (t: string) =>
  t.split(scratch).join("SCRATCH/").replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, "ID").replace(/exec_\w+/g, "exec_ID");
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const show = (who: string, messages: Msg[]) =>
  messages.forEach((m, i) => {
    if (m.role === "system") return;
    const t = text(m);
    const keep = m.role === "tool" || t.includes("task-notification") || t.includes("SYSTEM NOTIFICATION");
    console.log(`${who} [${i}] ${m.role} ${JSON.stringify(norm(keep ? t : t.slice(0, 60))).slice(0, 700)}`);
  });

let parent = 0;
let child = 0;
const store = createInMemorySessionEventStore();
const app = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  eventStore: store,
  modelExecutor: {
    generateText: async (request: { messages: Msg[] }) => {
      if (isChild(request.messages)) {
        child++;
        show(`child ${child}`, request.messages);
        if (child === 1) {
          return {
            finishReason: "tool-calls",
            text: "",
            toolCalls: [{ id: "call_bg", name: "Bash", input: { command: COMMAND, run_in_background: true, description: "Echo in the background" } }],
            usage,
          };
        }
        return { finishReason: "stop", text: "Child done.", usage };
      }
      parent++;
      show(`parent ${parent}`, request.messages);
      if (parent === 1) {
        return {
          finishReason: "tool-calls",
          text: "",
          toolCalls: [{ id: "call_agent", name: "Agent", input: { description: "Run it", prompt: "Run echo in the background.", subagent_type: "general-purpose" } }],
          usage,
        };
      }
      return { finishReason: "stop", text: `Parent answer ${parent}.`, usage };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("child-background-probe"),
});
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
await app.submitPrompt("Use an agent.", allow);
console.log("FIRST TURN DONE: parent requests", parent, "child requests", child);
await new Promise((r) => setTimeout(r, 3000));
console.log("AFTER 3 s: parent requests", parent, "child requests", child);
await app.submitPrompt("Next.", allow);
console.log("SECOND TURN DONE: parent requests", parent, "child requests", child);
// Every session the store holds (the parent's and the child's), with its event types.
const sessions = (store as { sessions: Map<string, unknown> }).sessions;
for (const id of sessions.keys()) {
  const events = await (store as { getEvents: Function }).getEvents(id);
  const all = Array.isArray(events) ? events : (events?.events ?? []);
  console.log(`EVENTS ${norm(String(id))}:`, all.map((e: { type?: string }) => e.type).join(","));
  for (const e of all as { type?: string }[]) {
    if (String(e.type).startsWith("background_task")) console.log("  ", norm(JSON.stringify(e)).slice(0, 400));
  }
}
await (app as { close?: () => Promise<void> }).close?.();
process.exit(0);
