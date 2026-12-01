// The original's TaskOutput and TaskStop (handlers, model content, helpers) and its
// BackgroundTaskTracker end to end: background Bash calls on the original adapter, tracked into
// the original registry, with the events, registry states and notification texts it produces.
// Task ids are printed as exec_ID, the scratch directory as SCRATCH.
// Run: ./x js lanes/t2/task_tools_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const TO = await import(`${P}/core/src/tool/handlers/task-output.ts`);
const TP = await import(`${P}/core/src/tool/handlers/task-output-projection.ts`);
const TS = await import(`${P}/core/src/tool/handlers/task-stop.ts`);
const R = await import(`${P}/core/src/runtime-task/registry.ts`);
const { BackgroundTaskTracker } = await import(`${P}/core/src/tool/executor/background-tasks.ts`);
const { NodeExecutionAdapter } = await import(`${P}/adapters/src/exec/node-execution-adapter.ts`);
const { bashHandler } = await import(`${P}/core/src/tool/handlers/bash.ts`);

const SCRATCH = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch/task-tools-probe";
mkdirSync(`${SCRATCH}/ws`, { recursive: true });
const norm = (text: string) =>
  text.replaceAll(SCRATCH, "SCRATCH").replace(/exec_[0-9a-f-]{36}/g, "exec_ID");
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${norm(typeof value === "string" ? JSON.stringify(value) : JSON.stringify(value))}`);
const attempt = async (f: () => unknown) => {
  try {
    return await f();
  } catch (error) {
    const e = error as { message?: string; type?: string; code?: string; context?: unknown; recoverable?: boolean };
    return { thrown: e.message, type: e.type, context: e.context, recoverable: e.recoverable };
  }
};

// ------------------------------------------------------------ pure helpers
out("compactSize", [0, 1, 1023, 1024, 1536, 10239, 10240, 1048575, 1048576, 5767168, 1073741824, 1610612736, 1099511627776].map(TP.formatCompactFileSize));
out("outputLength", [undefined, "", "abc", "0", "-5", "100", "200000", "12.7", " 50", "7x"].map((v) => TO.resolveTaskOutputLength(v)));
out("truncate", [
  TO.truncateTaskOutput(`${"x".repeat(100)}END`, "/o/f", "60"),
  TO.truncateTaskOutput("short", "/o/f", "60"),
  TO.truncateTaskOutput(`a${String.fromCodePoint(0x1d11e).repeat(40)}`, "/o/f", "40"),
]);
const task = (extra: Record<string, unknown>) => ({ task_id: "exec_1", task_type: "local_bash", status: "completed", description: "d", output: "", ...extra });
const results: Array<[string, unknown]> = [
  ["running", { retrieval_status: "not_ready", task: task({ status: "running", output: "partial\n", exitCode: null }) }],
  ["exit0", { retrieval_status: "success", task: task({ output: "hello  \n\n", exitCode: 0, outputFile: "/o/x.log" }) }],
  ["blank", { retrieval_status: "success", task: task({ output: " \n\t", exitCode: 2 }) }],
  ["error", { retrieval_status: "success", task: task({ status: "failed", output: "", error: "boom" }) }],
  ["timeoutNull", { retrieval_status: "timeout", task: null }],
  ["long", { retrieval_status: "success", task: task({ output: `${"y".repeat(40_000)}TAIL\n`, outputFile: "/o/l.log" }) }],
  ["longNoFile", { retrieval_status: "success", task: task({ output: `${"y".repeat(40_000)}TAIL` }) }],
];
for (const [name, value] of results) {
  const text = TO.formatTaskOutputModelContent(value);
  out(`model.${name}`, text.length > 300 ? `${text.length}:${text.slice(0, 120)}...${text.slice(-40)}` : text);
}
out("stopModel", TS.taskStopToolEntry.formatModelContent({ command: "sleep 9", task_type: "local_bash", message: "m", task_id: "t" }));
out("stopModelNoCommand", TS.taskStopToolEntry.formatModelContent({ message: "m", task_id: "t", task_type: "background_task" }));

// ------------------------------------------------------------ TaskStop handler
const stopWith = (result: unknown, input: unknown, withPort = true) =>
  attempt(() => TS.taskStopToolEntry.handler(input, {
    toolCallId: "call_s",
    abortSignal: new AbortController().signal,
    ...(withPort ? { backgroundTaskControlPort: { stopBackgroundTask: async (taskId: string, options: unknown) => { out("stop.options", [taskId, options]); return result; } } } : {}),
  }));
out("stop.ok", await stopWith({ ok: true, taskId: "exec_1", type: "local_bash", command: "sleep 30", status: "cancelled" }, { task_id: "exec_1" }));
out("stop.okNoCommandNoType", await stopWith({ ok: true, taskId: "exec_1", status: "cancelled" }, { shell_id: "exec_1" }));
out("stop.notRunning", await stopWith({ ok: false, reason: "background_task_not_running", taskId: "exec_1", status: "completed", type: "local_bash" }, { task_id: "exec_1" }));
out("stop.notRunningNoStatus", await stopWith({ ok: false, reason: "background_task_not_running", taskId: "exec_1" }, { task_id: "exec_1" }));
out("stop.unsupported", await stopWith({ ok: false, reason: "background_task_cancel_not_supported", taskId: "w", status: "running", type: "local_workflow" }, { task_id: "w" }));
out("stop.notFound", await stopWith({ ok: false, reason: "background_task_not_found", taskId: "nope" }, { task_id: "nope" }));
out("stop.missingId", await stopWith({ ok: true, taskId: "x" }, {}));
out("stop.noPort", await stopWith(undefined, { task_id: "x" }, false));
out("stop.bothIds", await stopWith({ ok: true, taskId: "a", type: "local_bash" }, { task_id: "a", shell_id: "b" }));

// ------------------------------------------------------------ TaskOutput handler (fake snapshots)
const files = `${SCRATCH}/files`;
mkdirSync(files, { recursive: true });
writeFileSync(`${files}/run.log`, `${"r".repeat(29_998)}${String.fromCodePoint(0xe9)}tail-not-read`);
writeFileSync(`${files}/done.log`, "done output\n");
writeFileSync(`${files}/err.log`, "err output\n");
writeFileSync(`${files}/big.log`, Buffer.concat([Buffer.from("HEAD"), Buffer.alloc(9 * 1024 * 1024 - 8, 0x61), Buffer.from("TAIL")]));
const registry = new R.InMemoryRuntimeTaskRegistry();
const snapshots = new Map<string, unknown>();
const outputContext = (id: string, signal = new AbortController().signal) => ({
  toolCallId: id,
  sessionId: "s",
  abortSignal: signal,
  runtimeTaskRegistry: registry,
  executionPort: { getBackgroundTask: async (taskId: string) => snapshots.get(taskId) },
  emitEvent: async (event: { type: string; payload: unknown }) => out(`event.${id}`, [event.type, event.payload]),
});
const reg = (taskId: string, extra: Record<string, unknown>) =>
  registry.register({ taskId, agentId: taskId, agentType: "local_bash", description: `desc ${taskId}`, status: "running", startedAt: new Date(0), type: "local_bash", ...extra });
reg("t_run", { outputFile: `${files}/run.log` });
snapshots.set("t_run", { taskId: "t_run", status: "running", startedAt: new Date(0), outputPath: `${files}/run.log`, stdoutTail: "ignored" });
reg("t_done", { status: "completed", outputFile: `${files}/done.log`, exitCode: 4 });
snapshots.set("t_done", { taskId: "t_done", status: "completed", startedAt: new Date(0), outputPath: `${files}/done.log`, stderrPersistedOutputPath: `${files}/err.log`, result: { exitCode: 0, stdout: { text: "x" }, stderr: { text: "y" } } });
reg("t_same", { status: "failed", outputFile: `${files}/done.log` });
snapshots.set("t_same", { taskId: "t_same", status: "failed", startedAt: new Date(0), outputPath: `${files}/done.log`, stderrPersistedOutputPath: `${files}/done.log` });
reg("t_nosnap", { status: "completed", outputFile: `${files}/big.log`, exitCode: 1 });
reg("t_nofile", { status: "completed", outputFile: `${files}/missing.log` });
snapshots.set("t_nofile", { taskId: "t_nofile", status: "completed", startedAt: new Date(0), stdoutTail: "tail out", stderrTail: "tail err", result: { exitCode: 0, stdout: { text: "full out" }, stderr: { text: "" } } });
reg("t_wait", { outputFile: `${files}/done.log` });
const call = async (id: string, input: unknown, signal?: AbortSignal) => {
  const value = await attempt(() => TO.taskOutputToolEntry.handler(input, outputContext(id, signal)));
  const shown = value && typeof value === "object" && "task" in value && (value as { task: { output?: string } | null }).task
    ? { ...(value as object), task: { ...(value as { task: object }).task, output: summarize((value as { task: { output: string } }).task.output) } }
    : value;
  out(`output.${id}`, shown);
  return value;
};
const summarize = (text: string) => text.length > 200 ? `${text.length}:${text.slice(0, 60)}...${text.slice(-20)}` : text;
out("validate.empty", TO.taskOutputToolEntry.validateInput({ task_id: "" }, { runtimeTaskRegistry: registry }));
out("validate.missing", TO.taskOutputToolEntry.validateInput({ task_id: "zz" }, { runtimeTaskRegistry: registry }));
out("validate.noRegistry", TO.taskOutputToolEntry.validateInput({ task_id: "zz" }, {}));
await call("missing", { task_id: "zz", block: false });
await call("t_run", { task_id: "t_run", block: false });
out("notified.t_run", registry.get("t_run").notified ?? null);
await call("t_done", { task_id: "t_done", block: false });
out("notified.t_done", registry.get("t_done").notified ?? null);
await call("t_same", { task_id: "t_same", block: false });
await call("t_nosnap", { task_id: "t_nosnap", block: false });
await call("t_nofile", { task_id: "t_nofile", block: false });
await call("t_run_timeout", { task_id: "t_run", block: true, timeout: 250 });
setTimeout(() => registry.update("t_wait", (t: object) => ({ ...t, status: "completed", exitCode: 0 })), 250);
await call("t_wait", { task_id: "t_wait", block: true, timeout: 5000 });
out("notified.t_wait", registry.get("t_wait").notified ?? null);
const aborter = new AbortController();
setTimeout(() => aborter.abort(), 150);
await call("t_run_abort", { task_id: "t_run", block: true, timeout: 5000 }, aborter.signal);
setTimeout(() => registry.remove("t_run"), 150);
await call("t_run_removed", { task_id: "t_run", block: true, timeout: 5000 });
out("parse.defaults", await attempt(() => TO.taskOutputToolEntry.runtimeInputSchema.parse({ task_id: "a" })));

// ------------------------------------------------------------ BackgroundTaskTracker end to end
const adapter = new NodeExecutionAdapter({ outputRootDir: `${SCRATCH}/out`, bashOutputTempDir: `${SCRATCH}/tmp` });
const trackerRegistry = new R.InMemoryRuntimeTaskRegistry();
const events: Array<{ type: string; payload: Record<string, unknown>; turnId?: string }> = [];
const notifications: unknown[] = [];
const tracker = new BackgroundTaskTracker({
  sessionId: "probe-session",
  runtimeTaskRegistry: trackerRegistry,
  executionPort: adapter,
  emitEvent: async (event: { type: string; payload: Record<string, unknown>; turnId?: string }) => { events.push(event); },
  enqueueBackgroundTaskNotification: (n: unknown) => { notifications.push(n); },
});
const bashCall = async (id: string, input: Record<string, unknown>) => {
  const context = {
    executionPort: adapter, sessionId: "probe-session", toolCallId: id,
    workingDirectory: `${SCRATCH}/ws`, workspaceRoot: `${SCRATCH}/ws`,
    abortSignal: new AbortController().signal, setWorkingDirectory: () => undefined, emitEvent: async () => undefined,
  };
  const output = await bashHandler(input, context as never);
  await tracker.trackBackgroundTask({ id, name: "Bash", input }, output, { traceId: "trace-1" }, "turn-1");
  return (output as { backgroundTaskId: string }).backgroundTaskId;
};
const waitFor = async (predicate: () => boolean) => {
  for (let i = 0; i < 200 && !predicate(); i += 1) await new Promise((r) => setTimeout(r, 50));
};
const show = (taskId: string, label: string) => {
  const t = trackerRegistry.get(taskId);
  out(`reg.${label}`, t && {
    status: t.status, type: t.type, taskType: t.taskType, description: t.description, isBackgrounded: t.isBackgrounded,
    notified: t.notified, exitCode: t.exitCode ?? null, error: t.error ?? null, hasPid: typeof t.pid === "number",
    hasCompletedAt: t.completedAt instanceof Date, agentId: t.agentId, agentType: t.agentType, parentToolCallId: t.parentToolCallId,
    turnId: t.turnId, outputFile: t.outputFile, branchGeneration: t.branchGeneration,
  });
};
const failing = await bashCall("call_fail", { command: "echo hi; exit 3", run_in_background: true });
await waitFor(() => notifications.length >= 1);
show(failing, "fail");
const done = await bashCall("call_done", { command: "true", description: "Quick one", run_in_background: true });
await waitFor(() => notifications.length >= 2);
show(done, "done");
const slow = await bashCall("call_slow", { command: "sleep 30", run_in_background: true });
show(slow, "slow.running");
await adapter.cancelBackgroundTask(slow);
await waitFor(() => notifications.length >= 3);
show(slow, "slow.cancelled");
for (const [index, n] of notifications.entries()) out(`notification.${index}`, n);
for (const [index, e] of events.entries()) {
  const p = e.payload;
  out(`event.${index}`, [e.type, e.turnId, Object.keys(p).filter((k) => p[k] !== undefined), p.status, p.cancellable, p.command ?? null, p.description ?? null, p.taskKind, p.outputPath ?? null]);
}
await adapter.close?.();
