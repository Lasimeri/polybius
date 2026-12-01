// The original's runtime task registry, notification text and notification policy
// (core/src/runtime-task/registry.ts, notification.ts, notification-policy.ts).
// Prints one line per registry step ("label<TAB>value") and, per notification case, its UTF-16
// length and FNV-1a 64 of its UTF-8 bytes; the short cases also in full (JSON quoted).
// Run: ./x js lanes/t2/runtime_task_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const R = await import(`${P}/core/src/runtime-task/registry.ts`);
const N = await import(`${P}/core/src/runtime-task/notification.ts`);
const Pol = await import(`${P}/core/src/runtime-task/notification-policy.ts`);

function fnv(s: string): string {
  let h = 0xcbf29ce484222325n;
  for (const b of new TextEncoder().encode(s)) {
    h ^= BigInt(b);
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h.toString(16).padStart(16, "0");
}
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${typeof value === "string" ? value : JSON.stringify(value)}`);

// ---------------------------------------------------------------- registry
const task = (taskId: string, extra: Record<string, unknown> = {}) => ({
  taskId, agentId: taskId, agentType: "local_bash", description: `d-${taskId}`,
  status: "running", startedAt: new Date(0), type: "local_bash", ...extra,
});
const r = new R.InMemoryRuntimeTaskRegistry();
let changes = 0;
const unsubscribe = r.subscribe(() => { changes += 1; });
r.setActiveBranchGeneration(3);
r.setOffPeakExecutionId("op-1");
r.register(task("b"));
out("b.stamp", [r.get("b").branchGeneration, r.get("b").offPeakExecutionId]);
r.register(task("own", { branchGeneration: 7, offPeakExecutionId: "mine" }));
out("own.stamp", [r.get("own").branchGeneration, r.get("own").offPeakExecutionId]);
r.setOffPeakExecutionId(undefined);
r.register(task("c"));
out("c.hasOffPeak", "offPeakExecutionId" in r.get("c"));
r.register(task("10"));
r.register(task("2"));
out("all.keys", Object.keys(r.all()));
out("changes.afterRegister", changes);
out("requestBackground.b", [r.requestBackground("b"), r.get("b").isBackgrounded]);
r.register(task("done", { status: "completed" }));
out("requestBackground.done", [r.requestBackground("done"), r.get("done").isBackgrounded ?? null]);
out("requestBackground.missing", r.requestBackground("missing"));
out("changes.afterRequest", changes);
const msg = (id: string) => ({ id, message: `m-${id}`, queuedAt: new Date(0) });
r.queueMessage("b", msg("m1"));
r.queueMessage("b", msg("m2"));
out("queue.len", r.get("b").pendingMessages.length);
out("queue.missing", r.queueMessage("missing", msg("m3")) ?? null);
out("drain.first", r.drainMessages("b").map((m: { id: string }) => m.id));
out("drain.second", r.drainMessages("b").map((m: { id: string }) => m.id));
out("drain.missing", r.drainMessages("missing"));
out("changes.afterMessages", changes);
out("update.missing", r.update("missing", (t: object) => t) ?? null);
const updated = r.update("c", (t: object) => ({ ...t, description: "new" }));
out("update.c", [updated.description, r.get("c").description]);
out("changes.afterUpdate", changes);
for (const status of ["running", "completed", "failed", "cancelled", "killed", "stopped", "lost", "pending"]) {
  out(`isTerminal.${status}`, R.isTerminalRuntimeTask({ status }));
}
out("hasRunningBackground.withB", R.hasRunningBackgroundRuntimeTask(r));
r.update("b", (t: object) => ({ ...t, status: "completed" }));
out("hasRunningBackground.afterB", R.hasRunningBackgroundRuntimeTask(r));

// Waiters.
const settle = async (p: Promise<unknown>) => {
  try {
    const v = (await p) as { status?: string; isBackgrounded?: boolean } | undefined;
    return v === undefined ? "undefined" : `${v.status}/${v.isBackgrounded ?? "-"}`;
  } catch (error) {
    return `rejected:${error instanceof Error ? error.message : String(error)}`;
  }
};
r.register(task("w1"));
const t1 = settle(r.waitForTerminal("w1"));
const b1 = settle(r.waitForBackgroundRequest("w1"));
r.update("w1", (t: object) => ({ ...t, status: "failed" }));
out("wait.w1", [await t1, await b1]);
r.register(task("w2"));
const b2 = settle(r.waitForBackgroundRequest("w2"));
r.requestBackground("w2");
out("wait.w2", await b2);
r.register(task("w3"));
const t3 = settle(r.waitForTerminal("w3"));
const b3 = settle(r.waitForBackgroundRequest("w3"));
r.remove("w3");
out("wait.w3.removed", [await t3, await b3, r.get("w3") ?? null]);
r.register(task("w4"));
const b4 = settle(r.waitForBackgroundRequest("w4"));
const t4 = settle(r.waitForTerminal("w4"));
r.register(task("w4", { status: "killed", isBackgrounded: true }));
out("wait.w4.reregistered", [await t4, await b4]);
r.register(task("w5"));
const b5 = settle(r.waitForBackgroundRequest("w5"));
r.update("w5", (t: object) => ({ ...t, isBackgrounded: true }));
out("wait.w5.updateBackgrounded", await b5);
out("wait.immediate", [
  await settle(r.waitForTerminal("done")),
  await settle(r.waitForTerminal("missing")),
  await settle(r.waitForBackgroundRequest("done")),
  await settle(r.waitForBackgroundRequest("w4")),
  await settle(r.waitForBackgroundRequest("w5")),
  await settle(r.waitForBackgroundRequest("missing")),
]);
r.register(task("w6"));
const aborted = new AbortController();
aborted.abort(new Error("gone"));
out("wait.preAborted", [
  await settle(r.waitForTerminal("w6", { signal: aborted.signal })),
  await settle(r.waitForTerminal("done", { signal: aborted.signal })),
]);
const later = new AbortController();
const t6 = settle(r.waitForTerminal("w6", { signal: later.signal }));
later.abort(new Error("later"));
out("wait.abortDuring", await t6);
r.update("w6", (t: object) => ({ ...t, status: "completed" }));
out("wait.afterAbortUpdate", r.get("w6").status);
unsubscribe();
const before = changes;
r.register(task("quiet"));
out("unsubscribed", changes === before);
const r2 = new R.InMemoryRuntimeTaskRegistry();
let calls = 0;
const listener = () => { calls += 1; };
const firstUnsubscribe = r2.subscribe(listener);
r2.subscribe(listener);
r2.register(task("x"));
const once = calls;
firstUnsubscribe();
r2.register(task("y"));
out("listener.twice", [once, calls]);

// ---------------------------------------------------------------- notification
const cases: Array<[string, Record<string, unknown>]> = JSON.parse(String.raw`[
["bash_full", {"taskId":"exec_1","taskType":"local_bash","toolUseId":"call_<1>","outputFile":"/o/a&b<c>.log","status":"completed","summary":"Background command \"x 'y'\" completed (exit code 0)","description":"ignored","result":"ignored","error":"ignored"}],
["bash_minimal", {"taskId":"t","taskType":"local_bash","status":"killed","summary":"s"}],
["agent_full", {"taskId":"a&1","taskType":"local_agent","toolUseId":"call_2","outputFile":"/o/x.output","status":"completed","summary":"Agent \"q\" done","result":"r<1>'\"","error":"e&","usage":{"totalTokens":10,"toolUseCount":2,"durationMs":1500.5}}],
["agent_model_tokens", {"taskId":"a","taskType":"local_agent","status":"failed","summary":"s","result":"","usage":{"modelUsage":{"totalTokens":42}}}],
["agent_usage_empty", {"taskId":"a","taskType":"local_agent","status":"failed","summary":"s","usage":{}}],
["agent_usage_duration", {"taskId":"a","taskType":"local_agent","status":"running","summary":"s","usage":{"durationMs":0}}],
["generic_full", {"taskId":"m1","taskType":"monitor_mcp","toolUseId":"c<3>","agentId":"ag","subagentType":"st","outputFile":"o","stdoutFile":"so","stderrFile":"se","status":"running","description":"de\"s","summary":"su","result":"","error":"x","usage":{"totalTokens":1,"toolUseCount":2,"durationMs":3,"modelUsage":{"inputTokens":4,"outputTokens":5,"cacheReadTokens":6,"cacheWriteTokens":7,"reasoningTokens":8}}}],
["generic_minimal", {"taskId":"d1","taskType":"local_dynamic_workflow","status":"completed","summary":"s","usage":{"modelUsage":{"totalTokens":9}}}],
["wf_completed", {"taskId":"run_1","taskType":"local_workflow","toolUseId":"c","outputFile":"of","status":"completed","runStatus":"completed","description":"des","summary":"Workflow \"w\" completed.","result":"{\"a\":1}","error":"ignored-not","reports":{"count":3,"preview":"a<b\nc","shown":2},"artifacts":{"count":1,"preview":"- x","shown":1},"deliveryGuidance":true}],
["wf_completed_plain", {"taskId":"run_1","taskType":"local_workflow","status":"completed","summary":"s","deliveryGuidance":true}],
["wf_user", {"taskId":"run_2","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"user","summary":"s","artifacts":{"count":2,"preview":"p","shown":2},"deliveryGuidance":true}],
["wf_model_script", {"taskId":"run_3","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"model","scriptPath":"w/s.ts","summary":"s","deliveryGuidance":true}],
["wf_model_plain", {"taskId":"run_3","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"model","summary":"s","artifacts":{"count":5,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_provider", {"taskId":"run_4","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"provider","summary":"s","error":"boom","failure":{"code":"ProviderStop","message":"m"},"deliveryGuidance":true}],
["wf_interrupted", {"taskId":"run_5","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"interrupted","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_superseded", {"taskId":"run_6","taskType":"local_workflow","status":"killed","runStatus":"stopped","stopReason":"superseded","summary":"s","deliveryGuidance":true}],
["wf_stopped", {"taskId":"run_7","taskType":"local_workflow","status":"killed","runStatus":"stopped","summary":"s","deliveryGuidance":true}],
["wf_errored_script", {"taskId":"run_8","taskType":"local_workflow","status":"failed","runStatus":"errored","scriptPath":"/abs/s.ts","summary":"s","error":"bad","deliveryGuidance":true}],
["wf_errored_plain", {"taskId":"run_8","taskType":"local_workflow","status":"failed","runStatus":"errored","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_fallback", {"taskId":"run_9","taskType":"local_workflow","status":"failed","summary":"s","artifacts":{"count":1,"preview":"p","shown":1},"deliveryGuidance":true}],
["wf_no_guidance", {"taskId":"run_10","taskType":"local_workflow","status":"killed","stopReason":"user","summary":"s","reports":{"count":0,"preview":"","shown":0}}]
]`);
const astral = String.fromCodePoint(0x1d11e);
cases.push(["trunc_agent_even", { taskId: "t", taskType: "local_agent", status: "completed", summary: "s", result: astral.repeat(60_000) }]);
cases.push(["trunc_agent_odd", { taskId: "t", taskType: "local_agent", status: "completed", summary: "s", result: `a${astral.repeat(60_000)}` }]);
cases.push(["trunc_generic", { taskId: "t", taskType: "monitor_mcp", status: "completed", summary: "s", result: "x".repeat(120_000) }]);
cases.push(["trunc_bash_never", { taskId: "t", taskType: "local_bash", status: "completed", summary: "y".repeat(130_000) }]);
const base = N.formatTaskNotification({ taskId: "t", taskType: "monitor_mcp", status: "completed", summary: "s", result: "" }).length;
out("trunc.base", base);
cases.push(["trunc_at_limit", { taskId: "t", taskType: "monitor_mcp", status: "completed", summary: "s", result: "z".repeat(120_000 - base) }]);
cases.push(["trunc_over_limit", { taskId: "t", taskType: "monitor_mcp", status: "completed", summary: "s", result: "z".repeat(120_001 - base) }]);
for (const [name, input] of cases) {
  const text = N.formatTaskNotification(input);
  out(`note.${name}`, `${text.length}\t${fnv(text)}${text.length < 700 ? `\t${JSON.stringify(text)}` : ""}`);
}
out("escapeXml", N.escapeXml(`<a href='x'>&"</a>`));
out("truncate.short", N.truncateTaskNotification("abc"));

// ---------------------------------------------------------------- policy
out("typeOf", [
  Pol.runtimeTaskTypeOf(undefined) ?? null,
  Pol.runtimeTaskTypeOf({ type: "local_bash" }),
  Pol.runtimeTaskTypeOf({ type: "local_bash", taskType: "local_agent" }),
]);
const rows: unknown[] = [];
for (const isSubagentChildRuntime of [false, true]) {
  for (const notificationSealed of [false, true]) {
    for (const toolName of [undefined, "Bash", "Agent"]) {
      for (const registryTask of [undefined, { type: "local_bash" }, { type: "local_agent", taskType: "local_bash" }, { type: "local_bash", taskType: "local_agent" }]) {
        rows.push(Pol.shouldSuppressSealedSubagentBashNotification({ isSubagentChildRuntime, notificationSealed, toolName, registryTask }) ? 1 : 0);
      }
    }
  }
}
out("suppress", rows.join(""));
