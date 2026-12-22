// workflow/scheduler.ts (WorkflowGraphScheduler.run, with scheduler/node-runner.ts) driven
// whole with scripted ports.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/scheduler_probe.ts
// One row per case: [case, input, calls, result].
//   input: {over (keys over the "empty" snapshot of prompts_probe.out), executor (keys over
//     strategy.executor), ids (executableNodeIds, absent = every node), abort: bool,
//     trace: bool, runner: {nodeId: [attempt, ...]}}
//   An attempt: {rank, throw?, session?, abort?, model?, traceId?, turnId?}.
//   Release rule (fixes the order where the original races promises): the attempt of rank k
//   settles only once k - 1 node_completed / node_failed events have been appended, and only
//   when the scheduler waits (a macrotask: every port settles in microtasks). It first sends
//   `session` through onChildSessionStarted, then (abort) aborts the run's controller with
//   Error("stop now"), then throws Error(throw) or Error("aborted by script") or resolves
//   {response: "response <activityId>", sessionId: "s-<activityId>", model, traceId, turnId}.
//   calls: ["writeSnapshot", brief(snapshot)], ["record", recordType, type, nodeId, phase,
//     status, sec(timestamp), runId], ["event", type, nodeId, message, payload, phase,
//     sec(timestamp), kind, runId] (absent = null), ["writeArtifact", relativePath, content],
//     ["runner", {activityId, nodeId, phase, runId, promptLength, traceId}] in order. The key
//     order of serialized events and records is proved by collection_planner_probe.ts.
//   result: {reason, status, snapshot: brief} | {error: message}
// Clock: 2026-06-01T00:00:00.000Z plus one second per call of now(). Activity ids: act-1, ...
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { WorkflowGraphScheduler } = await import(`${C}/core/src/workflow/scheduler.ts`);
const fs = await import("node:fs");
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const empty = fs.readFileSync(new URL("./prompts_probe.out", import.meta.url), "utf8").split("\n")
  .filter((line: string) => line.startsWith('["snapshot","empty"')).map((line: string) => JSON.parse(line)[2])[0];

// brief(snapshot): nodes as [id, status, attempts, error], activities as [activityId, nodeId,
// status, sessionId, model, traceId, turnId, error, artifactPath], artifacts (paths),
// updatedAt (absent = null).
const n = (v: unknown) => v ?? null;
// sec(timestamp): the seconds past 2026-06-01T00:00:00.000Z (the probe's clock).
const sec = (t: string) => (Date.parse(t) - Date.UTC(2026, 5, 1)) / 1000;
const brief = (s: any) => [
  s.graph.nodes.map((x: any) => [x.id, x.status, n(x.attempts), n(x.error)]),
  s.activities.map((a: any) => [a.activityId, n(a.nodeId), a.status, n(a.sessionId), n(a.model), n(a.traceId), n(a.turnId), n(a.error), n(a.artifactPath)]),
  s.artifacts.map((a: any) => a.path),
  sec(s.updatedAt),
];
const node = (id: string, dependsOn: string[] = [], status = "pending") =>
  ({ id, dependsOn, kind: "task", status, title: id.toUpperCase() });

async function run(name: string, input: any) {
  const calls: unknown[] = [];
  let tick = 0;
  let ids = 0;
  let settled = 0;
  const controller = new AbortController();
  if (input.abort) controller.abort(new Error("stop now"));
  const pending: { rank: number; go: () => Promise<void> }[] = [];
  const pump = async () => {
    const index = pending.findIndex((entry) => entry.rank === settled + 1);
    if (index < 0) return;
    const [entry] = pending.splice(index, 1);
    await entry.go();
  };
  const script: Record<string, any[]> = JSON.parse(JSON.stringify(input.runner ?? {}));
  const deps: any = {
    appendEvent: async (event: any) => {
      calls.push(["event", event.type, n(event.nodeId), n(event.message), n(event.payload), n(event.phase), sec(event.timestamp), event.kind, event.runId]);
      if (event.type === "node_completed" || event.type === "node_failed") {
        settled++;
        setTimeout(pump, 0);
      }
    },
    appendGraphRecord: async (_runId: string, record: any) => {
      calls.push(["record", record.recordType, record.type, record.nodeId, record.phase, record.status, sec(record.timestamp), record.runId]);
    },
    createActivityId: () => `act-${++ids}`,
    now: () => new Date(Date.UTC(2026, 5, 1) + 1000 * tick++),
    runner: {
      run: (runInput: any) => {
        calls.push(["runner", { activityId: runInput.activityId, nodeId: runInput.node.id, phase: runInput.phase,
          runId: runInput.runId, promptLength: runInput.prompt.length, traceId: n(runInput.traceContext?.traceId) }]);
        const step = (script[runInput.node.id] ?? []).shift() ?? { rank: -1, throw: "script exhausted" };
        return new Promise((resolve, reject) => {
          pending.push({
            rank: step.rank,
            go: async () => {
              if (step.session) await runInput.onChildSessionStarted(step.session);
              if (step.abort) {
                controller.abort(new Error("stop now"));
                reject(new Error("aborted by script"));
                return;
              }
              if (step.throw) {
                reject(new Error(step.throw));
                return;
              }
              resolve({ response: `response ${runInput.activityId}`, sessionId: `s-${runInput.activityId}`,
                model: step.model, traceId: step.traceId, turnId: step.turnId });
            },
          });
          setTimeout(pump, 0);
        });
      },
    },
    writeArtifact: async (_runId: string, relativePath: string, content: string) => {
      calls.push(["writeArtifact", relativePath, content]);
      return { path: `/abs/${relativePath}`, relativePath };
    },
    writeSnapshot: async (s: any) => { calls.push(["writeSnapshot", brief(s)]); },
  };
  const snapshot = { ...empty, ...input.over, strategy: { ...empty.strategy, executor: { ...empty.strategy.executor, ...(input.executor ?? {}) } } };
  const options = {
    abortSignal: controller.signal, cwd: "/work/repo", phase: "exec", snapshot,
    parentSessionId: "parent-1",
    ...(input.ids ? { executableNodeIds: input.ids } : {}),
    ...(input.trace ? { traceContext: { traceId: "trace-9", spanId: "span-1", sessionId: "sess-9" } } : {}),
  };
  let result: unknown;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const watchdog = new Promise((resolve) => {
    timer = setTimeout(() => resolve({ probe: "run did not settle", pending: pending.map((e) => e.rank), settled }), 5000);
  });
  try {
    const r: any = await Promise.race([new WorkflowGraphScheduler(deps).run(options), watchdog]);
    result = r.probe ? r : { reason: r.reason, status: r.status, snapshot: brief(r.snapshot) };
  } catch (error) {
    result = { error: (error as Error).message };
  }
  clearTimeout(timer);
  row(name, input, calls, result);
}

const g = (nodes: any[], extra: Record<string, unknown> = {}) => ({
  graph: {
    collections: [],
    edges: nodes.flatMap((x) => x.dependsOn.map((from: string) => ({ from, to: x.id }))),
    nodes,
  },
  ...extra,
});
await run("plain", {
  over: g([node("a"), node("b"), node("c", ["a", "b"])]), trace: true,
  runner: { a: [{ rank: 1, model: "m-a", turnId: "u-a" }], b: [{ rank: 2, session: { sessionId: "cs-b", model: "cm", traceId: "ct", turnId: "cu" } }], c: [{ rank: 3 }] },
});
await run("retry", {
  over: g([node("a")]),
  runner: { a: [{ rank: 1, throw: "first try broke" }, { rank: 2 }] },
});
await run("dependency-fails", {
  over: g([node("a"), node("b", ["a"]), node("c")]), executor: { maxConsecutiveErrors: 2 },
  runner: { a: [{ rank: 1, throw: "a broke" }, { rank: 3, throw: "a broke again" }], b: [{ rank: 4 }], c: [{ rank: 2 }] },
});
await run("error-threshold", {
  over: g([node("a"), node("b"), node("c", ["b"])]), executor: { maxConsecutiveErrors: 1 },
  runner: { a: [{ rank: 1, throw: "a broke" }], b: [{ rank: 2 }] },
});
await run("cancel-mid-run", {
  over: g([node("a"), node("b")]), executor: { maxConcurrentLoops: 1 },
  runner: { a: [{ rank: 1 }], b: [{ rank: 2, session: { sessionId: "cs-b" }, abort: true }] },
});
await run("aborted-before", { over: g([node("a")]), abort: true, runner: {} });
await run("concurrency-limit", {
  over: g([node("a"), node("b"), node("c"), node("d")]), executor: { maxConcurrentLoops: 2 },
  runner: { a: [{ rank: 2 }], b: [{ rank: 1 }], c: [{ rank: 3 }], d: [{ rank: 4 }] },
});
await run("resume-repair", {
  over: g([node("a", [], "active"), node("b", ["a"]), node("z")], {
    activities: [{ activityId: "old-1", inputArtifactPaths: [], kind: "agent_session", nodeId: "a", outputArtifactPaths: [], phase: "exec", startedAt: "2026-01-01T00:00:00.000Z", status: "active" }],
  }),
  ids: ["a", "b"],
  runner: { a: [{ rank: 1 }], b: [{ rank: 2 }] },
});
