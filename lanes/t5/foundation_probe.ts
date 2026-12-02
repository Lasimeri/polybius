// Prints what the original answers for the values pinned in lane t5's foundation files
// (runtime/model_selection.rs, types.rs, command_queue.rs, deps.rs).
// Run from lanes/t5/scratch: ../../../x js ../foundation_probe.ts
import path from "node:path";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime";
const { cloneModelSelection } = await import(`${SRC}/model-selection.ts`);
const types = await import(`${SRC}/types.ts`);
const { createRuntimeCommandQueue, createRuntimeCommandId } = await import(`${SRC}/command-queue.ts`);
const rcq = await import(`${SRC}/methods/runtime-command-queue.ts`);
const config = await import(`${SRC}/methods/config.ts`);

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);

// cloneModelSelection
out("clone.bare", cloneModelSelection({ providerId: "openai", modelId: "gpt-5" }));
out("clone.options", cloneModelSelection({ providerId: "anthropic", modelId: "claude", options: { reasoningLevel: "high" } }));

// constants
out("constants", [types.INLINE_TEXT_ATTACHMENT_MAX_BYTES, types.INLINE_MEDIA_ATTACHMENT_MAX_BYTES, types.MAX_IMAGE_ATTACHMENT_DIMENSION]);

// queue (the cases of tests/runtime-command-queue.test.ts plus one off-peak batch case)
const trace = (id: string) => ({ sessionId: "sess_runtime_command_queue", spanId: `span_${id}`, traceId: "trace_runtime_command_queue" });
const note = (id: string, priority: string, offPeakExecutionId?: string) => ({
  createdAt: new Date(`2026-06-29T00:00:0${id.at(-1) ?? "0"}.000Z`), id, mode: "task-notification", priority,
  source: "background_task", text: `<task-notification><task-id>${id}</task-id></task-notification>`, traceContext: trace(id),
  ...(offPeakExecutionId ? { offPeakExecutionId } : {}),
});
const prompt = (id: string, priority: string) => ({ createdAt: new Date("2026-06-29T00:01:00.000Z"), id, input: id, mode: "prompt", priority, reject: () => {}, resolve: () => {}, traceContext: trace(id) });
const ids = (xs: readonly { id: string }[]) => xs.map((x) => x.id);
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("later-1", "later"), note("next-1", "next"), note("now-1", "now"), note("next-2", "next")]) q.enqueue(c);
  out("queue.priority", [q.dequeue()?.id, q.dequeue()?.id, q.dequeue()?.id, q.dequeue()?.id, q.dequeue() === undefined]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("next-1", "next"), note("next-2", "next"), note("later-1", "later")]) q.enqueue(c);
  out("queue.batch", [ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch())]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("next-1", "next"), prompt("prompt-1", "next"), note("next-2", "next")]) q.enqueue(c);
  out("queue.acrossModes", [ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch())]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [prompt("prompt-next", "next"), note("notification-next-1", "next"), prompt("prompt-now", "now"), note("notification-next-2", "next"), note("notification-later", "later")]) q.enqueue(c);
  out("queue.noBatchPast", [ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch())]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("next-1", "next"), note("next-op", "next", "op_1"), note("next-2", "next")]) q.enqueue(c);
  out("queue.offPeakApart", [ids(q.dequeueNextBatch()), ids(q.dequeueNextBatch())]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("later-1", "later"), note("next-1", "next"), note("now-1", "now")]) q.enqueue(c);
  const removed = q.removeById("next-1");
  out("queue.remove", [removed?.id, q.size(), q.dequeue()?.id, q.dequeue()?.id]);
}
{
  const q = createRuntimeCommandQueue();
  for (const c of [note("later-1", "later"), note("next-1", "next"), note("now-1", "now"), note("next-2", "next"), note("later-2", "later")]) q.enqueue(c);
  const selected = q.getByMaxPriority("next");
  const before = q.size();
  for (const item of selected) q.removeById(item.id);
  out("queue.maxPriority", [ids(selected), before, q.size(), q.dequeue()?.id, q.dequeue()?.id, q.dequeue() === undefined, q.hasPending()]);
}
{
  const q = createRuntimeCommandQueue();
  const a = q.consumeCancelPending("next-1");
  q.markCancelPending("next-1");
  const b = q.consumeCancelPending("next-1");
  const c = q.consumeCancelPending("next-1");
  q.markCancelPending("next-1");
  q.clearCancelPending("next-1");
  out("queue.cancelPending", [a, b, c, q.consumeCancelPending("next-1")]);
}
out("queue.ids", [createRuntimeCommandId(), createRuntimeCommandId()]);

// shapes built by the original's methods (partial runtimes, as the original tests do)
const idleQueue = createRuntimeCommandQueue();
out("lease.acquired", rcq.acquireForegroundPromotionLease.call({ runtimeCommandQueue: idleQueue }, { leaseId: "lease_1", mode: "idle-only", promotedInputId: "in_1" }));
out("lease.again", rcq.acquireForegroundPromotionLease.call({ runtimeCommandQueue: idleQueue, foregroundPromotionLease: { leaseId: "lease_1", promotedInputId: "in_1" } }, { leaseId: "lease_1", mode: "idle-only", promotedInputId: "in_1" }));
out("lease.conflict", rcq.acquireForegroundPromotionLease.call({ runtimeCommandQueue: idleQueue, foregroundPromotionLease: { leaseId: "lease_2", promotedInputId: "in_2" } }, { leaseId: "lease_1", mode: "after-current", promotedInputId: "in_1" }));
const busyQueue = createRuntimeCommandQueue();
busyQueue.enqueue(note("next-1", "next"));
out("lease.busy", rcq.acquireForegroundPromotionLease.call({ runtimeCommandQueue: busyQueue }, { leaseId: "lease_1", mode: "idle-only", promotedInputId: "in_1" }));
out("stop.idle", rcq.stopActiveForegroundExecution.call({}, {}));
const active = () => ({ activeForegroundExecution: { controller: new AbortController(), disposeParentAbort: () => {}, foregroundExecutionId: "fg_1", preserveQueueAutoDrainOnCancel: false } });
out("stop.mismatch", rcq.stopActiveForegroundExecution.call(active(), { expectedForegroundExecutionId: "fg_2" }));
out("stop.stopped", rcq.stopActiveForegroundExecution.call(active(), {}));
out("activeTurnInfo", config.getActiveTurnInfo.call({ activeTurn: { kind: "compact", inputId: "input_1", pendingInputs: [{}, {}], steerable: false, turnId: "turn_1" } }));
out("activeTurnInfo.noInput", config.getActiveTurnInfo.call({ activeTurn: { kind: "regular", pendingInputs: [], steerable: true, turnId: "turn_2" } }));

// deps.ts trace helpers
const deps = await import(`${SRC}/deps.ts`);
const parent = { traceId: "trace_1", queryId: "query_parent", spanId: "span_parent" };
const child = deps.createChildTraceContext(parent, {});
out("trace.child", [child.traceId, child.queryId, child.parentSpanId]);
out("trace.childOwn", deps.createChildTraceContext(parent, { queryId: "query_own" }).queryId);
out("trace.log", deps.traceContextToLogContext(parent));
out("trace.logBare", deps.traceContextToLogContext({ traceId: "trace_2" }));
const q = deps.createQueryId();
out("trace.queryId", [q.startsWith("query_"), q.length]);

// node:path (POSIX)
out("path.basename", ["/a/b/c.txt", "/a/b/", "c", "/", ""].map((p) => path.basename(p)));
out("path.join", [["/a", "b", "c"], ["/a/", "/b/"], ["a", "..", ".."], ["", ""], ["/a", "../../x"], ["a/./b", "c//d"], ["./"]].map((ps) => path.join(...ps)));
out("path.resolve", [["/a/b", "c"], ["/a/b", "/x", "y/"], ["/a", "..", ".."], ["/a/b/./c/../d"]].map((ps) => path.resolve(...ps)));
