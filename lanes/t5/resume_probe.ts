// Lane t5 run 23 (copy of lanes/t18/resume_probe.ts, scratch moved to lanes/t5, full message
// text printed as JSON): what the original's runtime sends after a reopen. Turn 1 on an app
// saving into a scratch SQLite database; a second app on the same session with `resume: true`;
// turn 2. Printed: every non-system message of each request.
// Run (repository root): HOME=$PWD/lanes/t5/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t5/resume_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t5/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t5/scratch");
}
const root = `${scratch}resume-${Date.now()}`;
const dir = `${root}/project`;
mkdirSync(dir, { recursive: true });
mkdirSync(`${root}/db`, { recursive: true });
const store = await storage.SqliteSessionStore.openStartup({ dbPath: `${root}/db/db.sqlite` });
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const textOf = (m: { content: unknown }): string =>
  typeof m.content === "string" ? m.content : Array.isArray(m.content) ? (m.content as Array<Record<string, unknown>>).map((b) => String(b.text ?? `[${String(b.type)}]`)).join(" | ") : JSON.stringify(m.content);
let n = 0;
const answers = ["First answer.", "Second answer."];
const modelExecutor = {
  generateText: async (request: Record<string, unknown>) => {
    n += 1;
    const messages = request.messages as Array<{ role: string; content: unknown }>;
    console.log(`request ${n}:`);
    for (const m of messages.filter((m) => m.role !== "system")) console.log(`  ${m.role}: ${JSON.stringify(textOf(m).slice(0, Number(process.env.CHARS ?? 100)))}`);
    return { finishReason: "stop", text: answers[n - 1] ?? "?", usage };
  },
};
const sessionId = createSessionId("resume");
const make = async (resume: boolean) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
    modelExecutor: modelExecutor as never,
    sessionStore: store as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId,
    ...(resume ? { resume: true } : {}),
  })) as Record<string, (...args: never[]) => Promise<unknown>>;
const one = await make(false);
await one.submitPrompt("First prompt." as never);
if (process.env.DUMP) {
  for (const m of (await store.getMessages(sessionId)) as Array<Record<string, any>>) {
    console.log(`stored ${m.info?.role ?? m.role} ${JSON.stringify(m.info?.metadata ?? m.metadata ?? {}).slice(0, 300)} parts ${JSON.stringify((m.parts ?? []).map((p: any) => [p.type, p.synthetic, p.metadata, String(p.text ?? "").slice(0, 40)])).slice(0, 600)}`);
  }
}
await (one as any).dispose?.();
const two = await make(true);
await two.submitPrompt("Second prompt." as never);
process.exit(0);
