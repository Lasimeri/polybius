// Lane t18 run 10 item 2: the original's switch of its own project memory. The real bootstrap
// app with a scripted model (the harness of compact_summary_role_probe.ts): one turn with a
// Read call, then the answer; counted: the memory extraction requests ("memory extraction
// subagent") and the files under HOME/.zcodium/cli/memories, for three runtime configurations:
// memory unset (the defaults: features.memory true, memory.use true), memory.enabled false
// (the CLI's `features.memory`), memory.use false.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/project_memory_switch_probe.ts
import { mkdirSync, readdirSync, statSync, writeFileSync } from "node:fs";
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

const walk = (dir: string): string[] => {
  let out: string[] = [];
  let names: string[] = [];
  try {
    names = readdirSync(dir);
  } catch {
    return out;
  }
  for (const name of names) {
    const path = `${dir}/${name}`;
    out.push(path);
    if (statSync(path).isDirectory()) out = out.concat(walk(path));
  }
  return out;
};

const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
type Msg = { role: string; content: unknown };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };

const variants: [string, Record<string, unknown> | undefined][] = [
  ["unset", undefined],
  ["enabled-false", { enabled: false }],
  ["use-false", { use: false }],
];
for (const [name, memory] of variants) {
  const dir = `${scratch}memory-switch-probe/${name}`;
  mkdirSync(dir, { recursive: true });
  writeFileSync(`${dir}/notes.txt`, "hello\n");
  let request = 0;
  let extraction = 0;
  const app = await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker: allow,
    eventStore: createInMemorySessionEventStore(),
    modelExecutor: {
      generateText: async (req: { messages: Msg[] }) => {
        if (req.messages.some((m) => text(m).includes("memory extraction subagent"))) {
          extraction++;
          return { finishReason: "stop", text: "Nothing to save.", usage };
        }
        request++;
        if (request === 1) {
          return {
            finishReason: "tool-calls",
            text: "",
            toolCalls: [{ id: "call_r", name: "Read", input: { file_path: `${dir}/notes.txt` } }],
            usage,
          };
        }
        return { finishReason: "stop", text: "It says hello.", usage };
      },
    } as never,
    runtimeConfig: { workingDirectory: dir, ...(memory ? { memory } : {}) },
    sessionId: createSessionId(`memory-switch-${name}`),
  });
  await app.submitPrompt("Read the notes.", allow);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  await (app as { close?: () => Promise<void> }).close?.();
  const files = walk(`${homedir()}/.zcodium/cli/memories`).filter((p) => p.includes(name) || true);
  console.log(`VARIANT ${name}: turn requests ${request}, extraction requests ${extraction}, memory entries ${files.length}`);
}
process.exit(0);
