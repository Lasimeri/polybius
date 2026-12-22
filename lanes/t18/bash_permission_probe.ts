// Lane t18 run 3, item 3: does the original's assembled app ask before `echo hi` (Bash) with the
// configuration path B builds (skipUserConfig, no permission settings, the default mode)?
// A scripted model calls Bash, then answers. Printed per mode: every permission request the
// broker received (tool, risk, rule), the permission events, the tool result.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/bash_permission_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const commands = (process.env.COMMANDS ?? "echo hi|ls|cat notes.txt|rm -f x.txt|git status").split("|");
const modes = (process.env.MODES ?? "default|build|edit|guarded").split("|");
for (const mode of modes) {
  for (const command of commands) {
    const dir = `${scratch}bash-${Date.now()}/project`;
    mkdirSync(dir, { recursive: true });
    let n = 0;
    const asked: string[] = [];
    const lines: string[] = [];
    const app = (await createRegistryBackedTestApp({
      skipUserConfig: true,
      env: {},
      permissionBroker: {
        requestPermission: async (request: Record<string, unknown>) => {
          const r = request as Record<string, any>;
          asked.push(JSON.stringify({ tool: r.toolName ?? r.tool?.name, risk: r.riskLevel ?? r.capability?.riskLevel, reason: r.reason ?? r.decision?.reason, rule: r.ruleId ?? r.decision?.ruleId, keys: Object.keys(r) }).slice(0, 400));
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
    if (mode !== "default") await app.setMode(mode as never);
    const onEvent = (event: Record<string, unknown>) => {
      const t = String(event.type);
      if (/permission|tool_call_result|tool_call_error/.test(t)) lines.push(`${t} ${JSON.stringify(event.payload ?? {}).slice(0, 260)}`);
    };
    await app.submitPrompt("Run it." as never, { onEvent } as never);
    console.log(`== mode ${mode} (getMode ${String((app as any).getMode?.())}) command ${JSON.stringify(command)}: asked ${asked.length}`);
    for (const a of asked) console.log(`  asked ${a}`);
    for (const l of lines) console.log(`  ${l}`);
  }
}
process.exit(0);
