// Lane t18 run 8 item 2 (R-T18-15): one Bash call with `run_in_background: true` through the
// original's tool executor, once on its NodeExecutionAdapter (which supports the background
// lifecycle) and once on a wrapper that offers only the plain ExecutionPort methods. Prints the
// tool result, the events the executor emits, and the notification the executor enqueues when
// the command ends. Scratch paths are printed as SCRATCH, task ids as exec_ID.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/background_bash_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const fs = await import("node:fs");
const SCRATCH = path.resolve("lanes/t18/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const ROOT = path.join(SCRATCH, "background-bash-probe");
fs.mkdirSync(path.join(ROOT, "ws"), { recursive: true });
const { NodeExecutionAdapter } = await import(`${B}/adapters/src/exec/node-execution-adapter.ts`);
const { createToolExecutor } = await import(`${B}/core/src/tool/executor.ts`);
const { createToolRegistry } = await import(`${B}/core/src/tool/registry.ts`);
const { PermissionService, defaultPermissionConfig } = await import(`${B}/core/src/permission/service.ts`);
const { bashToolEntry } = await import(`${B}/core/src/tool/handlers/bash.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const norm = (value: unknown) =>
  JSON.stringify(value ?? null)
    .split(ROOT)
    .join("SCRATCH")
    .replace(/exec_[0-9a-f-]{36}/g, "exec_ID")
    .replace(/"(timestamp|startedAt|endedAt|durationMs|createdAt|updatedAt|eventId|id)":("[^"]*"|[0-9]+)/g, '"$1":"X"');

const run = async (label: string, lifecycle: boolean) => {
  const adapter = new NodeExecutionAdapter({
    outputRootDir: path.join(ROOT, `${label}-out`),
    bashOutputTempDir: path.join(ROOT, `${label}-tmp`),
    processEnv: { ...process.env, HOME: process.env.HOME },
  });
  const port = lifecycle
    ? adapter
    : {
        run: (...args: unknown[]) => (adapter as any).run(...args),
        runBash: (...args: unknown[]) => (adapter as any).runBash(...args),
      };
  const registry = createToolRegistry();
  registry.register(bashToolEntry, { silentDuplicateWarning: true });
  const events: string[] = [];
  let notified: (value: unknown) => void = () => {};
  const notice = new Promise((resolve) => (notified = resolve));
  const executor = createToolExecutor({
    emitEvent: async (event: unknown) => {
      events.push((event as any)?.type ?? "?");
    },
    mode: "build",
    permissionBroker: { async requestPermission() { return { decision: "allow_once" }; } },
    permissionService: new PermissionService({ ...defaultPermissionConfig, defaultMode: "yolo" }),
    registry,
    sessionId: createSessionId(SESSION),
    workingDirectory: path.join(ROOT, "ws"),
    workspaceRoot: path.join(ROOT, "ws"),
    executionPort: port,
    enqueueBackgroundTaskNotification: (n: unknown) => notified(n),
    traceContext: { traceId: "t", spanId: "p" },
  });
  const result = await executor.execute(
    { id: "call_bg", name: "Bash", input: { command: "echo done-bg", run_in_background: true, description: "echo" } },
    { traceContext: { traceId: "t", spanId: "p" } },
  );
  console.log(`${label} RESULT ${norm({ success: result.success, output: result.output, modelContent: result.modelContent, error: result.error })}`);
  const timeout = new Promise((resolve) => setTimeout(() => resolve("NO NOTICE within 5000 ms"), 5000));
  const n = (await Promise.race([notice, timeout])) as any;
  console.log(`${label} EVENTS ${events.join(",")}`);
  console.log(`${label} NOTICE ${norm(typeof n === "string" ? n : { taskId: n.taskId, toolName: n.toolName, originMeta: n.originMeta, text: n.text })}`);
  await (adapter as any).close?.();
};
await run("LIFECYCLE", true);
await run("PLAIN", false);
process.exit(0);
