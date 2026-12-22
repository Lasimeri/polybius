// Lane t18 run 10 item 3: the text and place of the original's agentsMd reminder. The real
// bootstrap app with a scripted model (the harness of compact_summary_role_probe.ts), HOME
// under lanes/t18/scratch holding .zcodium/AGENTS.md and CLAUDE.md with marker lines, and a
// git project with AGENTS.md. Printed: every message of the first request (role, position) and
// the whole text of each message holding a marker.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/agents_md_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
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

const home = homedir();
mkdirSync(`${home}/.zcodium`, { recursive: true });
writeFileSync(`${home}/.zcodium/AGENTS.md`, "MARKER-ZCODIUM-AGENTS\nZcodium rule.\n");
writeFileSync(`${home}/CLAUDE.md`, "MARKER-HOME-FILE\nHome rule.\n");
const dir = `${scratch}agents-md-probe/project`;
mkdirSync(`${dir}/.git`, { recursive: true });
writeFileSync(`${dir}/AGENTS.md`, "MARKER-PROJECT-AGENTS\nProject rule.\n");

const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) =>
  typeof m.content === "string"
    ? m.content
    : Array.isArray(m.content)
      ? (m.content as { text?: string }[]).map((p) => p.text ?? "").join("")
      : JSON.stringify(m.content);
let request = 0;
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const app = await createRegistryBackedTestApp({
  skipUserConfig: true,
  env: { HOME: home },
  permissionBroker: allow,
  eventStore: createInMemorySessionEventStore(),
  modelExecutor: {
    generateText: async (req: { messages: Msg[] }) => {
      request++;
      console.log(`REQUEST ${request}`);
      req.messages.forEach((m, i) => {
        const t = text(m);
        console.log(`  [${i}] ${m.role} ${JSON.stringify(t.slice(0, 60))}`);
        if (t.includes("MARKER-")) console.log(`  FULL [${i}] ${JSON.stringify(t)}`);
      });
      return { finishReason: "stop", text: "Hello there.", usage };
    },
  } as never,
  runtimeConfig: { workingDirectory: dir },
  sessionId: createSessionId("agents-md-probe"),
});
await app.submitPrompt("Say hello.", allow);
await (app as { close?: () => Promise<void> }).close?.();
process.exit(0);
