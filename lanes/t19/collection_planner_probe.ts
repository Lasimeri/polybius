// workflow/scheduler/collection-planner.ts driven with scripted ports.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/collection_planner_probe.ts
// One row per case: [case, input, calls, result].
//   input: {over (keys over the "empty" snapshot of prompts_probe.out), executor (keys over
//     strategy.executor), ids (executable node ids), phase, planner: [script...] | null,
//     abort: bool, trace: bool}
//   A planner script entry: {throw: message} | {result: {...plannerResult}, session?: {...}}
//     (session: the onChildSessionStarted event sent before the result).
//   calls: the store, planner and event calls in order, each [name, ...summary]:
//     ["writeSnapshot", brief(snapshot)], ["record", record],
//     ["event", event], ["writeArtifact", relativePath, content], ["planner", {activityId,
//     collectionId, phase, runId, promptLength}] (the prompt text is proved by
//     expansion_probe.ts; here its length in UTF-16 units)
//   result: {addedNodeIds, plannersRan, snapshot: summary} | {error: message}
//   summary(snapshot) = brief(snapshot) plus artifacts (paths), nodes (ids), edges ("a->b")
// Clock: 2026-06-01T00:00:00.000Z plus one second per call of now(). Activity ids: act-1, ...
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const cp = await import(`${C}/core/src/workflow/scheduler/collection-planner.ts`);
const { WorkflowSchedulerEventLog } = await import(`${C}/core/src/workflow/scheduler/events.ts`);
const fs = await import("node:fs");
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const empty = fs.readFileSync(new URL("./prompts_probe.out", import.meta.url), "utf8").split("\n")
  .filter((line: string) => line.startsWith('["snapshot","empty"')).map((line: string) => JSON.parse(line)[2])[0];

// brief(snapshot): activities as [activityId, status, sessionId, model, traceId, turnId, error,
// artifactPath] (absent = null), collections as [collectionId, status, plannerRuns, errorCount,
// exhausted, analyzedNodeIds, nodeIds, lastCompletionAt, lastGraphChangeAt], updatedAt.
const n = (v: unknown) => v ?? null;
const brief = (s: any) => ({
  activities: s.activities.map((a: any) => [a.activityId, a.status, n(a.sessionId), n(a.model), n(a.traceId), n(a.turnId), n(a.error), n(a.artifactPath)]),
  collections: (s.graph.collections ?? []).map((c: any) => [c.collectionId, n(c.status), n(c.plannerRuns), n(c.errorCount), n(c.exhausted), n(c.analyzedNodeIds), n(c.nodeIds), n(c.lastCompletionAt), n(c.lastGraphChangeAt)]),
  updatedAt: s.updatedAt,
});
const summary = (s: any) => ({
  ...brief(s), artifacts: s.artifacts.map((a: any) => a.path), nodes: s.graph.nodes.map((x: any) => x.id),
  edges: s.graph.edges.map((e: any) => `${e.from}->${e.to}`),
});
const node = (id: string, status: string, extra: Record<string, unknown> = {}) =>
  ({ id, dependsOn: [], kind: "task", status, title: id.toUpperCase(), ...extra });

async function run(name: string, input: any) {
  const calls: unknown[] = [];
  let tick = 0;
  let ids = 0;
  const controller = new AbortController();
  if (input.abort) controller.abort(new Error("stop now"));
  const deps: any = {
    appendEvent: async (event: unknown) => { calls.push(["event", event]); },
    appendGraphRecord: async (_runId: string, record: unknown) => { calls.push(["record", record]); },
    createActivityId: () => `act-${++ids}`,
    now: () => new Date(Date.UTC(2026, 5, 1) + 1000 * tick++),
    runner: { run: async () => { throw new Error("unused"); } },
    writeArtifact: async (_runId: string, relativePath: string, content: string) => {
      calls.push(["writeArtifact", relativePath, content]);
      return { path: `/abs/${relativePath}`, relativePath };
    },
    writeSnapshot: async (s: any) => { calls.push(["writeSnapshot", brief(s)]); },
  };
  const script = input.planner ? [...input.planner] : null;
  const runtime = {
    createActivityId: deps.createActivityId,
    eventLog: new WorkflowSchedulerEventLog(deps),
    plannerRunner: script ? {
      run: async (plannerInput: any) => {
        calls.push(["planner", { activityId: plannerInput.activityId, collectionId: plannerInput.collection.collectionId,
          phase: plannerInput.phase, runId: plannerInput.runId, promptLength: plannerInput.prompt.length }]);
        const step = script.shift() ?? { throw: "script exhausted" };
        if (step.session) await plannerInput.onChildSessionStarted(step.session);
        if (step.throw) throw new Error(step.throw);
        return { response: `planner response ${plannerInput.activityId}`, sessionId: "ps-1", ...step.result };
      },
    } : undefined,
    writeArtifact: deps.writeArtifact,
    writeSnapshot: deps.writeSnapshot,
  };
  const snapshot = { ...empty, ...input.over, strategy: { ...empty.strategy, executor: { ...empty.strategy.executor, ...(input.executor ?? {}) } } };
  const options = {
    abortSignal: controller.signal, cwd: "/work/repo", phase: input.phase ?? "exec", snapshot,
    parentSessionId: "parent-1",
    ...(input.trace ? { traceContext: { traceId: "trace-9", spanId: "span-1", sessionId: "sess-9" } } : {}),
  };
  let result: unknown;
  try {
    const r = await cp.checkCollectionPlanners(snapshot, new Set(input.ids), options, runtime);
    result = { addedNodeIds: r.addedNodeIds, plannersRan: r.plannersRan, snapshot: summary(r.snapshot) };
  } catch (error) {
    result = { error: (error as Error).message };
  }
  row(name, input, calls, result);
}

const g = (collections: unknown[], nodes: unknown[], edges: unknown[] = []) => ({ graph: { collections, edges, nodes } });
const plain = g([{ collectionId: "c1", explorable: true, nodeIds: ["a"], goal: "Find" }], [node("a", "completed")]);
await run("expand", { over: plain, ids: ["a"], planner: [{ result: { nodes: [{ id: "x", title: "X", dependsOn: ["a"] }], edges: [], model: "pm", traceId: "pt", turnId: "pu" } }] });
await run("no-runner", { over: plain, ids: ["a"], planner: null });
await run("defer", { over: g([{ collectionId: "c1", explorable: true, nodeIds: ["a"] }], [node("a", "pending")]), ids: ["a"], planner: [] });
await run("frontier-full", { over: g([{ collectionId: "c1", explorable: true, nodeIds: ["a"], plannerRuns: 1, frontierTarget: 1 }], [node("a", "pending")]), ids: ["a"], planner: [] });
await run("max-runs", { over: g([{ collectionId: "c1", explorable: true, nodeIds: ["a"], plannerRuns: 2 }], [node("a", "completed")]), executor: { maxPlannerRuns: 2 }, ids: ["a"], planner: [] });
await run("max-errors", { over: g([{ collectionId: "c1", explorable: true, nodeIds: ["a"], errorCount: 3, analyzedNodeIds: ["a"] }], [node("a", "completed")]), ids: ["a"], planner: [] });
await run("planner-throws", { over: plain, ids: ["a"], planner: [{ throw: "planner broke", session: { sessionId: "cs-1", model: "cm", turnId: "ct" } }] });
await run("planner-throws-exhaust", { over: plain, executor: { maxConsecutiveErrors: 1 }, ids: ["a"], planner: [{ throw: "planner broke again" }] });
await run("bad-expansion", { over: plain, ids: ["a"], planner: [{ result: { nodes: [{ id: "a", title: "dup" }] } }] });
await run("session-linked", { over: plain, trace: true, ids: ["a"], planner: [{ session: { sessionId: "cs-2", model: "cm2", traceId: "ct2" }, result: { nodes: [], edges: [], exhausted: true, sessionId: "ps-2" } }] });
await run("aborted", { over: plain, abort: true, ids: ["a"], planner: [] });
await run("skips", { over: g([
  { collectionId: "c0", nodeIds: ["a"] },
  { collectionId: "c1", explorable: true, phase: "plan" },
  { collectionId: "c2", explorable: true, exhausted: true, nodeIds: ["a"] },
  { collectionId: "c3", explorable: true, nodeIds: ["b"] },
], [node("a", "completed"), node("b", "completed")]), ids: ["a", "b"], planner: [{ result: { nodes: [] } }] });
