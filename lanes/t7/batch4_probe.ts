// What the original answers for lane t7's hook runner files: hooks/runner.ts (InMemoryHookRunner
// lifecycle events and their payloads), hooks/configured-runner-callback.ts (the execution
// request, processHookExecutionResult through the callback) and hooks/configured-runner.ts
// (registrations, their order with workspace hooks, descriptors).
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/batch4_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const runnerMod = await import(`${C}/hooks/runner.ts`);
const callbackMod = await import(`${C}/hooks/configured-runner-callback.ts`);
const configuredMod = await import(`${C}/hooks/configured-runner.ts`);
const contracts = await import(`${C}/../../contracts/src/index.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const MASKED = new Set(["hookInvocationId", "hookRunId", "startedAt", "durationMs"]);
const mask = (payload: Record<string, unknown>) =>
  Object.fromEntries(Object.entries(payload).map(([k, v]) => [k, MASKED.has(k) ? `<${k}>` : v]));

const visible = {
  clientVisible: true,
  commandDisplay: "hook-command",
  executionMode: "foreground",
  executionType: "process",
  sourceKind: "user",
  sourcePath: "/cfg/config.json",
  timeoutMs: 60000,
};
const prompt = {
  cwd: "/workspace",
  hookEventName: "UserPromptSubmit",
  mode: "build",
  prompt: "hello",
  sessionId: "session-1",
  timestamp: "2026-08-06T00:00:00.000Z",
  traceId: "trace-1",
  turnId: "turn-1",
};

async function run(label: string, hooks: unknown[], options: Record<string, unknown> = {}, emitFail?: string) {
  const events: Array<{ type: string; payload: Record<string, unknown> }> = [];
  const runner = runnerMod.createInMemoryHookRunner({
    emitEvent: async (event: { type: string; payload: Record<string, unknown> }) => {
      events.push(event);
      if (emitFail && event.type === emitFail) throw new Error("emit failed");
    },
    hooks,
  });
  let result: unknown;
  try {
    result = await runner.run(prompt, options);
  } catch (error) {
    result = { thrown: (error as Error).message };
  }
  await new Promise((r) => setTimeout(r, 30));
  console.log(`# ${label}`);
  show("result", result);
  for (const event of events) show(event.type, mask(event.payload));
}

await run("groups", [
  { callback: async () => undefined, descriptor: visible, event: "UserPromptSubmit" },
  { callback: async () => ({ continue: false, reason: "blocked" }), descriptor: visible, event: "UserPromptSubmit", source: "s2", matcher: "m" },
]);
await run("timeout then later", [
  { callback: () => new Promise(() => {}), descriptor: { ...visible, timeoutMs: 1 }, event: "UserPromptSubmit", timeoutMs: 1 },
  { callback: async () => ({ additionalContext: "later" }), event: "UserPromptSubmit" },
]);
const aborted = new AbortController();
aborted.abort("user cancelled");
await run("cancelled", [{ callback: async () => undefined, descriptor: visible, event: "UserPromptSubmit" }], { signal: aborted.signal });
await run("admission", [
  { admission: () => ({ allowed: false, reasonCode: "workspace_hooks_feature_disabled", skipLifecycle: true }), callback: async () => undefined, descriptor: visible, event: "UserPromptSubmit" },
  { admission: () => ({ allowed: false, reasonCode: "workspace_hooks_pending_trust" }), callback: async () => undefined, descriptor: visible, event: "UserPromptSubmit" },
  { admission: () => ({ allowed: false }), callback: async () => undefined, event: "UserPromptSubmit" },
]);
await run("async", [{ async: true, callback: async () => ({ continue: false }), descriptor: { ...visible, executionMode: "background" }, event: "UserPromptSubmit" }]);
await run("async failing", [{ async: true, callback: async () => { throw new Error("bg boom"); }, event: "UserPromptSubmit" }]);
await run("diagnostics", [
  {
    callback: async () => ({ kind: "hookCallbackResult", output: { continue: false, reason: "r" }, diagnostics: { errorMessage: "  password=hunter2  ", stderrPreview: "   ", stdoutPreview: "x".repeat(4010) } }),
    event: "UserPromptSubmit",
  },
  {
    callback: async () => ({ kind: "hookCallbackResult", output: { additionalContext: "ok" }, diagnostics: { errorMessage: "e" } }),
    event: "UserPromptSubmit",
  },
  {
    callback: async () => ({ kind: "hookCallbackResult", output: { continue: false, stopReason: "sr" }, diagnostics: { errorMessage: "  " } }),
    event: "UserPromptSubmit",
  },
]);
await run("throws", [
  { callback: async () => { throw new Error("boom token=abc"); }, event: "UserPromptSubmit", source: "src", matcher: "mm" },
  { callback: async () => { throw contracts.createCoreError(contracts.CoreErrorType.ToolExecutionFailed, "Hook process failed", { cause: new Error("why") }); }, event: "UserPromptSubmit" },
  { callback: async () => ({ hookSpecificOutput: { hookEventName: "Stop" } }), event: "UserPromptSubmit" },
]);
await run("emit fails on completed", [{ callback: async () => undefined, event: "UserPromptSubmit" }], {}, "hook_run_completed");
await run("emit fails on started", [{ callback: async () => undefined, event: "UserPromptSubmit" }], {}, "hook_run_started");
{
  const events: Array<{ type: string; payload: Record<string, unknown> }> = [];
  const runner = runnerMod.createInMemoryHookRunner({
    emitEvent: async (event: { type: string; payload: Record<string, unknown> }) => { events.push(event); },
    hooks: [{ callback: async () => ({ hookSpecificOutput: { hookEventName: "PermissionRequest", decision: { behavior: "deny" } } }), event: "PermissionRequest" }],
  });
  const result = await runner.run({ ...prompt, prompt: undefined, agentName: "agent-a", hookEventName: "PermissionRequest", reason: "r", requestId: "q1", riskLevel: "low", toolCallId: "c1", toolInput: {}, toolName: "Bash" });
  console.log("# tool input fields");
  show("result", result);
  for (const event of events) show(event.type, mask(event.payload));
}

console.log("# configured callback");
const now = new Date("2026-08-06T00:00:00.000Z");
const execResult = (over: Record<string, unknown>) => ({
  status: "completed",
  exitCode: 0,
  stdout: { text: "", bytes: 0, truncated: false },
  stderr: { text: "", bytes: 0, truncated: false },
  durationMs: 1,
  timedOut: false,
  cancelled: false,
  startedAt: now,
  completedAt: now,
  ...over,
});
const stream = (text: string) => ({ text, bytes: text.length, truncated: false });
const inputs: Record<string, Record<string, unknown>> = {
  UserPromptSubmit: prompt,
  PreToolUse: { ...prompt, hookEventName: "PreToolUse", riskLevel: "low", toolCallId: "c1", toolInput: {}, toolName: "Bash", prompt: undefined },
  PermissionRequest: { ...prompt, hookEventName: "PermissionRequest", reason: "r", requestId: "q1", riskLevel: "low", toolCallId: "c1", toolInput: {}, toolName: "Bash", prompt: undefined },
  Stop: { ...prompt, hookEventName: "Stop", responsePreview: "", stopHookActive: false, toolCallCount: 0, prompt: undefined },
};
async function callback(label: string, event: string, result: Record<string, unknown>, hook: Record<string, unknown> = { type: "process", command: "check", args: ["a"] }) {
  let request: Record<string, unknown> | undefined;
  const port = { async run(req: Record<string, unknown>) { request = req; return result; } };
  const cb = callbackMod.createConfiguredHookCallback(
    { executionPort: port, getWorkingDirectory: () => "/wd", config: {} },
    event,
    hook,
    3,
    4,
    { maxOutputBytes: 1024, timeoutMs: 5000 },
  );
  try {
    show(`${label} returns`, await cb(inputs[event], { hookIndex: 0 }));
  } catch (error) {
    const e = error as { type?: string; message: string; context?: unknown; cause?: { message: string }; recoverable?: boolean };
    show(`${label} throws`, [e.type, e.message, e.context, e.cause?.message, e.recoverable]);
  }
  return request;
}
const req = await callback("ok json + stderr", "UserPromptSubmit", execResult({ stdout: stream(' {"continue":false,"reason":"x"} '), stderr: stream(" warn ") }));
show("process request", { ...req, stdin: typeof req?.stdin });
const shellReq = await callback("shell", "UserPromptSubmit", execResult({}), { type: "command", command: "echo ${ZCODE_PROJECT_DIR}", shell: "bash" });
show("shell request", { ...shellReq, stdin: typeof shellReq?.stdin });
await callback("plain stdout", "UserPromptSubmit", execResult({ stdout: stream("log line") }));
await callback("broken json", "UserPromptSubmit", execResult({ stdout: stream("{broken") }));
await callback("schema invalid", "UserPromptSubmit", execResult({ stdout: stream('{"continue":"no","decision":"maybe"}') }));
await callback("exit null completed", "UserPromptSubmit", execResult({ exitCode: undefined, stdout: stream('{"systemMessage":"m"}') }));
for (const event of ["PreToolUse", "PermissionRequest", "Stop", "UserPromptSubmit"]) {
  await callback(`exit 2 ${event}`, event, execResult({ status: "failed", exitCode: 2, stdout: stream(" out "), stderr: stream(" denied! ") }));
}
await callback("exit 2 empty", "UserPromptSubmit", execResult({ status: "completed", exitCode: 2 }));
await callback("exit 2 stdout only", "Stop", execResult({ exitCode: 2, stdout: stream("only out") }));
await callback("failed stderr", "UserPromptSubmit", execResult({ status: "failed", exitCode: 1, stderr: stream(" bad "), stdout: stream(" so ") }));
await callback("failed error", "UserPromptSubmit", execResult({ status: "spawn_error", exitCode: undefined, error: { type: "spawn_error", message: "spawn failed" } }));
await callback("failed plain", "UserPromptSubmit", execResult({ status: "timed_out", exitCode: undefined }));
await callback("long stderr", "UserPromptSubmit", execResult({ stderr: stream("e".repeat(4001)) }));

console.log("# configured runner");
const plugin = { dataPath: "/p/data", id: "policy@example", name: "Policy", rootPath: "/p/root", sourcePath: "/p/root/hooks/hooks.json" };
const snapshot = {
  sourceFiles: [{ canonicalPath: "/workspace/.zcode/config.json" }],
  hooks: [
    { reviewItemId: "item-0", event: "PreToolUse", matcherIndex: 0, hookIndex: 0, sourceFileIndex: 0, matcher: "Bash", type: "command", command: "echo project", async: true, shell: "bash", statusMessage: "Project check", resolvedTimeoutMs: 7000, resolvedMaxOutputBytes: 2048, hookDeclarationDigest: "a".repeat(64) },
    { reviewItemId: "item-1", event: "Stop", matcherIndex: 1, hookIndex: 2, sourceFileIndex: 5, matcher: null, type: "process", command: "check", args: ["--x"], resolvedTimeoutMs: 8000, resolvedMaxOutputBytes: 4096, hookDeclarationDigest: "b".repeat(64) },
  ],
};
const dispatches: unknown[] = [];
const runner = configuredMod.createConfiguredHookRunner({
  config: {
    enabled: true,
    events: {
      PreToolUse: [
        { matcher: "Bash", hooks: [
          { type: "command", command: "user-a", source: { kind: "user", path: "/u.json" }, timeout: 2 },
          { type: "process", command: "off", enabled: false },
          { type: "process", command: "internal-b" },
        ] },
        { hooks: [{ type: "command", command: "${ZCODE_PLUGIN_ROOT}/x.sh --token t", async: true, plugin }] },
      ],
      Stop: [{ hooks: [{ type: "process", command: "user-stop", source: { kind: "user" }, timeoutMs: 1500 }] }],
    },
    maxOutputBytes: 999,
    timeoutMs: 60000,
  },
  emitEvent: async () => {},
  executionPort: { async run() { throw new Error("not run"); } },
  getWorkingDirectory: () => "/wd",
  workspaceHookAdmission: { evaluateDispatch: (input: unknown) => { dispatches.push(input); return { allowed: false, reasonCode: "workspace_hooks_pending_trust" }; } },
  workspaceHookSnapshot: snapshot,
});
const pre = { ...inputs.PreToolUse };
for (const hook of (runner as unknown as { hooks: Array<Record<string, any>> }).hooks) {
  const descriptor = typeof hook.descriptor === "function" ? hook.descriptor(hook.event === "Stop" ? inputs.Stop : pre) : hook.descriptor;
  show("registration", {
    event: hook.event,
    matcher: hook.matcher,
    source: hook.source,
    sourceKind: hook.sourceKind,
    async: hook.async,
    timeoutMs: hook.timeoutMs,
    admission: hook.admission ? hook.admission(pre) : null,
    descriptor,
  });
}
show("dispatches", dispatches);
show("disabled config, no snapshot", configuredMod.createConfiguredHookRunner({ config: { enabled: false, events: { Stop: [{ hooks: [{ type: "process", command: "x" }] }] }, maxOutputBytes: 1, timeoutMs: 1 } }) ?? null);
