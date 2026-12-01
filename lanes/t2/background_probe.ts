// The original's Bash tool end to end on its own execution adapter, for background runs:
// `run_in_background` and the move to the background when a command overruns its time limit.
// Prints the BashOutput (status, backgroundTaskId shape, flags) and the model content, with the
// task id replaced by exec_ID and the scratch directory by SCRATCH.
// Run: ./x js lanes/t2/background_probe.ts
import { mkdirSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { NodeExecutionAdapter } = await import(`${P}/adapters/src/exec/node-execution-adapter.ts`);
const { bashHandler } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const { formatBashModelContent } = await import(`${P}/core/src/tool/handlers/bash-model-content.ts`);

const SCRATCH = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch/background-probe";
mkdirSync(`${SCRATCH}/ws`, { recursive: true });
const adapter = new NodeExecutionAdapter({ outputRootDir: `${SCRATCH}/out`, bashOutputTempDir: `${SCRATCH}/tmp` });

function normalise(text: string): string {
  return text.replaceAll(SCRATCH, "SCRATCH").replace(/exec_[0-9a-f-]{36}/g, "exec_ID");
}

async function call(id: string, input: Record<string, unknown>) {
  const controller = new AbortController();
  const context = {
    executionPort: adapter,
    sessionId: "probe-session",
    toolCallId: id,
    workingDirectory: `${SCRATCH}/ws`,
    workspaceRoot: `${SCRATCH}/ws`,
    abortSignal: controller.signal,
    setWorkingDirectory: () => undefined,
    emitEvent: async () => undefined,
  };
  const output = await bashHandler(input, context as never);
  const o = output as Record<string, unknown>;
  console.log(`${id}\tstatus=${o.status} interrupted=${o.interrupted} backgroundTaskId=${normalise(String(o.backgroundTaskId))} assistantAutoBackgrounded=${o.assistantAutoBackgrounded} backgroundedByUser=${o.backgroundedByUser}`);
  console.log(`${id}\tmodel=${JSON.stringify(normalise(JSON.stringify(formatBashModelContent(output))))}`);
  return o;
}

const explicit = await call("call_explicit", { command: "sleep 30", run_in_background: true });
const auto = await call("call_auto", { command: "echo part; sleep 5", timeout: 300 });
for (const o of [explicit, auto]) {
  const id = String(o.backgroundTaskId);
  const snap = await adapter.getBackgroundTask(id);
  console.log(`snapshot\t${normalise(id)}\tstatus=${snap?.status} pid=${typeof snap?.pid}`);
  const cancelled = await adapter.cancelBackgroundTask(id);
  console.log(`cancel\t${normalise(id)}\tstatus=${cancelled?.status}`);
}
await adapter.close?.();
