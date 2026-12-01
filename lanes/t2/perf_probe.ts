// R23: the `performance` field of a Bash result. Runs the original's Bash handler on its own
// execution adapter in a scratch workspace and prints, per command, what the call runner reads
// (`readToolExecutionTelemetry(output)`) and what it puts on the result
// (`mergeToolExecutionTelemetry(read, { permissionWaitMs, totalMs })`), with the three timing
// values masked as "T", plus the output's own `exitCode` (what the store reads without it).
// Refuses to run unless HOME is the scratch home (the adapter's shell sources HOME's files).
// Run: HOME=$PWD/lanes/t2/scratch/perf-home ./x js lanes/t2/perf_probe.ts
import { mkdirSync } from "node:fs";
const ROOT = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch";
const HOME = `${ROOT}/perf-home`;
if (process.env.HOME !== HOME) {
  console.log(`REFUSED: HOME must be ${HOME}`);
  process.exit(2);
}
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { NodeExecutionAdapter } = await import(`${P}/adapters/src/exec/node-execution-adapter.ts`);
const { bashHandler } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const perf = await import(`${P}/core/src/tool/handlers/tool-perf.ts`);

const SCRATCH = `${ROOT}/perf-probe`;
mkdirSync(`${SCRATCH}/ws/sub`, { recursive: true });
mkdirSync(HOME, { recursive: true });
const adapter = new NodeExecutionAdapter({
  outputRootDir: `${SCRATCH}/out`,
  bashOutputTempDir: `${SCRATCH}/tmp`,
});

const TIMING = new Set(["runMs", "firstOutputMs", "noOutputMs"]);
const mask = (value: unknown) =>
  JSON.stringify(value ?? null, (key, v) => (TIMING.has(key) && typeof v === "number" ? "T" : v));

async function run(label: string, input: Record<string, unknown>) {
  const controller = new AbortController();
  const context = {
    executionPort: adapter,
    sessionId: "probe-session",
    toolCallId: `call_${label}`,
    workingDirectory: `${SCRATCH}/ws`,
    workspaceRoot: `${SCRATCH}/ws`,
    abortSignal: controller.signal,
    setWorkingDirectory: () => undefined,
    emitEvent: async () => undefined,
  };
  const output = (await bashHandler(input, context as never)) as Record<string, unknown>;
  const read = perf.readToolExecutionTelemetry(output);
  console.log(`${label}\tread\t${mask(read)}`);
  console.log(`${label}\tmerged\t${mask(perf.mergeToolExecutionTelemetry(read, { permissionWaitMs: 7, totalMs: 42 }))}`);
  console.log(`${label}\tmerged-noperm\t${mask(perf.mergeToolExecutionTelemetry(read, { permissionWaitMs: undefined, totalMs: 42 }))}`);
  console.log(`${label}\toutput.exitCode\t${JSON.stringify(output.exitCode ?? null)}\tstatus\t${output.status}\tjson-has-perf\t${"perf" in JSON.parse(JSON.stringify(output))}`);
}

await run("echo", { command: "echo hello" });
await run("fail", { command: "echo out; echo boom >&2; exit 2" });
await run("blank", { command: "   " });
await run("printf", { command: "printf abc" });
await run("ls", { command: "ls -a sub" });
await run("compound", { command: "cd sub && echo ok" });
await run("dynamic", { command: "echo $PROBE_UNSET_VARIABLE" });
await run("npmtest", { command: "echo npm test" });
await run("timeout", { command: "sleep 5", timeout: 300 });
await run("background", { command: "sleep 1", run_in_background: true });
console.log(`none\tmerged\t${mask(perf.mergeToolExecutionTelemetry(perf.readToolExecutionTelemetry({ content: "x" }), { permissionWaitMs: undefined, totalMs: 5 }))}`);
await new Promise((resolve) => setTimeout(resolve, 1500));
console.log("END");
