// Prints what the original answers for the values pinned in lane t5's substrate files
// (agent/turn_state.rs, agent/turn_machine.rs, tool/scheduler.rs, agent/message_history_usage.rs,
// agent/tool_part_order.rs, hooks/types.rs).
// Run from lanes/t5/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/substrate_probe.ts
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const ts = await import(`${SRC}/agent/turn-state.ts`);
const { TurnMachineImpl } = await import(`${SRC}/agent/turn-machine.ts`);
const { ToolScheduler, READ_ONLY_TOOLS } = await import(`${SRC}/tool/scheduler.ts`);
const { persistedTokenUsageBaseline } = await import(`${SRC}/agent/message-history-usage.ts`);
const { selectToolPartsForHistory } = await import(`${SRC}/agent/tool-part-order.ts`);

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);
const err = (section: string, f: () => unknown) => {
  try {
    out(section, { ok: f() });
  } catch (e: any) {
    out(section, { name: e.name, type: e.type, code: e.code, message: e.message, context: e.context, recoverable: e.recoverable, retryable: e.retryable });
  }
};

// turn-state
const phases = Object.values(ts.TurnPhase) as string[];
out("phases", phases);
out("transitions", phases.map((a) => phases.map((b) => (ts.canTransitionTo(a, b) ? "1" : "0")).join("")));
out("terminal", phases.map((p) => ts.isTerminalPhase(p)));
out("waiting", phases.map((p) => ts.isWaitingPhase(p)));
{
  const s = ts.createTurnState("turn_a", "sess_a", 3, "trace_a", "hi", [{ type: "file", path: "a.txt" }]);
  out("createTurnState.keys", Object.keys(s));
  out("createTurnState", { ...s, startedAt: typeof s.startedAt });
}

// scheduler
const sched = (opts: any, tools: any) => err(`schedule`, () => new ToolScheduler(opts).schedule(tools));
out("readOnlyTools", [...READ_ONLY_TOOLS]);
console.log("# empty"); sched(undefined, []);
console.log("# cycle"); sched(undefined, [{ toolCallId: "tool_1", dependsOn: ["tool_2"] }, { toolCallId: "tool_2", dependsOn: ["tool_1"] }]);
console.log("# mixed"); sched(undefined, [
  { toolCallId: "tool_read_1", toolName: "Read", dependsOn: [], readOnly: true, concurrentSafe: true, destructive: false, sideEffectScope: "none" },
  { toolCallId: "tool_write", toolName: "Write", dependsOn: [], readOnly: false, concurrentSafe: false, destructive: false, sideEffectScope: "workspace" },
  { toolCallId: "tool_read_2", toolName: "Grep", dependsOn: [], readOnly: true, concurrentSafe: true, destructive: false, sideEffectScope: "none" },
]);
console.log("# names"); sched(undefined, [
  { toolCallId: "a", toolName: "Read", dependsOn: [] },
  { toolCallId: "b", toolName: "Bash", dependsOn: [] },
  { toolCallId: "c", toolName: "Glob", dependsOn: ["a"] },
  { toolCallId: "d", toolName: "", dependsOn: ["a", "c"] },
  { toolCallId: "e", dependsOn: ["b"], sideEffectScope: "none" },
  { toolCallId: "f", toolName: "Edit", dependsOn: [], destructive: true, concurrentSafe: true },
]);
console.log("# custom readOnly set"); sched({ readOnlyTools: new Set(["Bash"]) }, [
  { toolCallId: "a", toolName: "Read", dependsOn: [] },
  { toolCallId: "b", toolName: "Bash", dependsOn: [] },
]);
console.log("# max 2"); sched({ maxConcurrency: 2 }, ["1", "2", "3", "4", "5"].map((i) => ({ toolCallId: `tool_${i}`, dependsOn: [] })));
console.log("# unknown dependency"); sched(undefined, [{ toolCallId: "a", dependsOn: ["zz"] }]);
console.log("# duplicate dependency"); sched(undefined, [{ toolCallId: "a", dependsOn: [] }, { toolCallId: "b", dependsOn: ["a", "a"] }]);
console.log("# duplicate id"); sched(undefined, [
  { toolCallId: "a", toolName: "Read", dependsOn: [] },
  { toolCallId: "b", dependsOn: ["a"] },
  { toolCallId: "a", toolName: "Bash", dependsOn: [] },
]);

// turn-machine
const T = TurnMachineImpl;
const created = T.create("sess_123", 1, "Hello", "trace_1", "turn_1");
out("tm.create", { ...created.state, startedAt: typeof created.state.startedAt });
err("tm.invalid", () => created.complete("test"));
err("tm.startModelRequest.idle", () => created.startModelRequest("claude", []));
const started = new T(created.start());
const waiting = new T(started.startModelRequest("claude", [{ role: "user", content: "x" }]));
out("tm.waiting.modelRequest", waiting.state.modelRequest);
err("tm.receive.twice", () => new T(waiting.receiveModelResponse("a")).receiveModelResponse("b"));
const streaming = new T(waiting.receiveModelResponse("ab"));
out("tm.streaming.content", streaming.state.streamingContent);
out("tm.next.streaming.text", streaming.getNextPhase());
const scheduled = new T(streaming.scheduleTools([{ id: "c1", name: "Read", input: { p: 1 } }, { id: "c2", name: "Bash", input: {} }], { items: [], parallelGroups: [["c1", "c2"]], executionOrder: ["c1", "c2"] }));
out("tm.scheduled.toolCalls", scheduled.state.toolCalls.map((c: any) => ({ ...c, scheduledAt: typeof c.scheduledAt })));
out("tm.next.scheduling", scheduled.getNextPhase());
const permission = new T(scheduled.requestPermission({ toolCallId: "c2", toolName: "Bash", riskLevel: "high", requestedAt: new Date(0) }));
out("tm.permission.statuses", permission.state.toolCalls.map((c: any) => c.status));
err("tm.permission.startToolExecution", () => permission.startToolExecution());
const resolved = new T(permission.resolvePermission("c2", "deny", null));
out("tm.resolved", { statuses: resolved.state.toolCalls.map((c: any) => c.status), inputs: resolved.state.toolCalls.map((c: any) => c.input), pending: resolved.state.pendingPermissions.length, resolved: resolved.state.resolvedPermissions.map((r: any) => ({ ...r, resolvedAt: typeof r.resolvedAt })) });
const modified = new T(scheduled.resolvePermission("c1", "modify", { p: 2 }));
out("tm.modified", { statuses: modified.state.toolCalls.map((c: any) => c.status), inputs: modified.state.toolCalls.map((c: any) => c.input) });
const executing = new T(scheduled.startToolExecution());
out("tm.executing", { phase: executing.state.phase, statuses: executing.state.toolCalls.map((c: any) => c.status), started: executing.state.toolCalls.map((c: any) => typeof c.startedAt) });
out("tm.next.executing.running", executing.getNextPhase());
const done1 = new T(executing.completeTool("c1", { success: true, content: "ok" }));
const done2 = new T(done1.completeTool("c2", { success: false, content: [{ type: "text", text: "boom" }, { type: "text", text: "!" }] }));
out("tm.done.toolResults", done2.state.toolResults);
out("tm.done.statuses", done2.state.toolCalls.map((c: any) => c.status));
out("tm.next.executing.done", done2.getNextPhase());
const aggregating = new T(done2.aggregateResults());
out("tm.next.aggregating.failed", aggregating.getNextPhase());
const queued = new T(aggregating.queuePendingInput({ id: "in_1", input: "more", queuedAt: new Date(0), traceId: "trace_1", turnId: "turn_1" }));
const drained = queued.drainPendingInputs();
out("tm.drained", { inputs: drained.inputs, after: drained.state.pendingInputs });
const completedState = new T(aggregating.state).complete("bye", "cancelled");
out("tm.complete", { phase: completedState.phase, finalResponse: completedState.finalResponse, resultType: completedState.resultType, completedAt: typeof completedState.completedAt });
const failed = streaming.fail({ type: "x", message: "m", recoverable: false });
out("tm.fail", { phase: failed.phase, error: failed.error, isComplete: new T(failed).isComplete() });
out("tm.isComplete.streaming", streaming.isComplete());

// message-history-usage
const usageCases: any[] = [
  undefined,
  { input: 100, output: 20, reasoning: 0, cache: { read: 5, write: 1 } },
  { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
  { total: 150, input: 0, output: 30, reasoning: 0, cache: { read: 0, write: 0 } },
  { total: 150, input: 100, output: 0, reasoning: 0, cache: { read: 3, write: 4 } },
  { total: 90, input: 100, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
  { input: 0, output: 0, reasoning: 0, cache: { read: 7, write: 2 } },
  { total: 10, input: 0, output: 40, reasoning: 0, cache: { read: 0, write: 0 } },
];
out("usage", usageCases.map((u) => persistedTokenUsageBaseline(u) ?? null));

// tool-part-order
const part = (id: string, callID: string, declarationIndex?: number) => ({ id, callID, ...(declarationIndex === undefined ? {} : { declarationIndex }) });
out("parts.sorted", selectToolPartsForHistory([part("p1", "c1", 2), part("p2", "c2", 0), part("p3", "c1", 1), part("p4", "c3", 1)] as any).map((p: any) => p.id));
out("parts.legacy", selectToolPartsForHistory([part("p1", "c1", 2), part("p2", "c2"), part("p3", "c3", 0)] as any).map((p: any) => p.id));
out("parts.empty", selectToolPartsForHistory([]));
