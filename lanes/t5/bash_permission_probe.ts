// Lane t5 run 23 (copy of lanes/t18/bash_permission_probe.ts, scratch moved to lanes/t5):
// does the original's assembled app ask before Bash commands, per mode?
// Printed per mode and command: how often the broker was asked.
// Run (repository root): HOME=$PWD/lanes/t5/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t5/bash_permission_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t5/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t5/scratch");
}
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const commands = (process.env.COMMANDS ?? "echo hi|ls|cat notes.txt|rm -f x.txt|git status").split("|");
const modes = (process.env.MODES ?? "build|edit|guarded").split("|");
for (const mode of modes) {
  for (const command of commands) {
    const dir = `${scratch}bash-${Date.now()}/project`;
    mkdirSync(dir, { recursive: true });
    let n = 0;
    const asked: string[] = [];
    const app = (await createRegistryBackedTestApp({
      skipUserConfig: true,
      env: {},
      permissionBroker: {
        requestPermission: async (request: Record<string, unknown>) => {
          const r = request as Record<string, any>;
          asked.push(String(r.toolName ?? r.tool?.name));
          return { decision: "allow", resolvedAt: new Date() };
        },
      } as never,
      modelExecutor: {
        generateText: async () => {
          n += 1;
          if (n === 1) return { finishReason: "tool-calls", text: "", toolCalls: [{ id: "call_b", name: "Bash", input: { command, description: "Run it" } }], usage };
          return { finishReason: "stop", text: "Done.", usage };
        },
      } as never,
      runtimeConfig: { workingDirectory: dir },
      sessionId: createSessionId("bash"),
    })) as Record<string, (...args: never[]) => Promise<unknown>>;
    await app.setMode(mode as never);
    await app.submitPrompt("Run it." as never, {} as never);
    console.log(`mode ${mode} command ${JSON.stringify(command)} asked ${asked.length}`);
  }
}
process.exit(0);
