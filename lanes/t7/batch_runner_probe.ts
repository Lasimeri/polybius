// executeToolBatch (all at once, chunked with the options a chunk gets) and executeToolSchedule
// (events, an empty group, a turn stop that cancels the later groups, the error events and the
// returned results) with fake executeOne / executeBatch.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/batch_runner_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { executeToolBatch, executeToolSchedule } = await import(`${C}/core/src/tool/executor/batch-runner.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const call = (id: string) => ({ id, name: "Read", input: {} });
const ok = (tc: any, stop = false) => ({
  toolCallId: tc.id, toolName: tc.name, success: true, output: tc.id, durationMs: 0,
  ...(stop ? { turnControl: { stopTurnAfterResult: true } } : {}),
});
const events: any[] = [];
const deps: any = { sessionId: "s", maxConcurrency: 2, emitEvent: async (e: any) => events.push({ type: e.type, payload: e.payload }) };

const seen: any[] = [];
const one = async (tc: any, options: any) => { seen.push([tc.id, options === undefined ? "undefined" : Object.keys(options).sort()]); return ok(tc); };
show("batch-small", (await executeToolBatch(deps, one, [call("a"), call("b")])).map((r: any) => r.toolCallId));
show("batch-small-seen", seen.splice(0));
show("batch-chunked", (await executeToolBatch(deps, one, [call("a"), call("b"), call("c")], { maxConcurrency: 2, automationTurn: true })).map((r: any) => r.toolCallId));
show("batch-chunked-seen", seen.splice(0));

const batches: any[] = [];
const runBatch = async (tcs: any[], options: any) => {
  batches.push([tcs.map((t) => t.id), options.maxConcurrency]);
  return tcs.map((tc) => ok(tc, tc.id === "b"));
};
const schedule = { items: [], parallelGroups: [["zz"], ["a"], ["b", "c"], ["d"], ["e", "missing"]], executionOrder: [] };
const gen = executeToolSchedule(deps, runBatch, ["a", "b", "c", "d", "e"].map(call), schedule, { traceContext: { traceId: "t", spanId: "p", turnId: "turn-1" } });
const yielded: any[] = [];
let step = await gen.next();
while (!step.done) {
  const e: any = step.value;
  yielded.push(e.type === "batch_start" ? [e.type, e.parallelGroupIndex, e.toolCallIds] : [e.type, e.parallelGroupIndex, e.results.map((r: any) => r.toolCallId)]);
  step = await gen.next();
}
show("schedule-events", yielded);
show("schedule-batches", batches);
show("schedule-results", step.value.map((r: any) => [r.toolCallId, r.success, r.error?.type ?? null, r.error?.message ?? null]));
show("schedule-emitted", events.map((e) => [e.type, e.payload.toolCallId, e.payload.turnId ?? null, e.payload.error?.message ?? null]));
