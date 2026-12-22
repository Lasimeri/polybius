// workflow/expert/runtime.ts (ExpertWorkflowRuntime with run-loop, phase-runner,
// scheduled-phase, critic-loop, graph-artifacts, retry-state, runtime-context) driven whole
// with a scripted agent runner and a recording store.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/expert_probe.ts
// One row per case: [case, input, calls, results].
//   Definition: createExpertWorkflowDefinition() reduced to the phases arch_decompose (agent,
//   seeds exec, no gate), exec (scheduled_graph), final_critic (critic), complete, with
//   strategy.executor.maxConcurrentLoops = 1 (one node at a time).
//   input: {steps: [script entry...], ops: [operation...]}; an operation is "start", "resume",
//   "retry", "status", "cancel-status" (cancel after the run) or "events:<limit>".
//   A script entry (taken in call order): {response} | {throw} | {abort: true} (aborts the
//   operation's controller with Error("stop now"), then throws Error("aborted by script")),
//   each with an optional session (sent through onChildSessionStarted first). The runner settles
//   on a macrotask, so the original's scheduler waits for it (the Rust scheduler takes the
//   result when it waits).
//   calls: ["agent", phase, activityId, workflowKind, promptLength, parentSessionId, traceId],
//     ["writeSnapshot", status, currentPhase, activity count, sec(updatedAt)], ["event", type, nodeId, message, payload, phase, sec],
//     ["record", summary], ["writeArtifact", relativePath, content], ["writeReport", length],
//     ["readRun", runId], ["readLatestRun", cwd, kind], ["readEvents", runId] in order.
//   brief: [status, currentPhase, ["phase:status:error"], ["node:status:attempts"],
//     ["activityId:status:sessionId"], failure kind, pauseReason, sec(updatedAt)]
//   results: per operation {response: [length, last line], runId, status, reportPath, snapshot: brief} or
//     {events: [type...]} or {error}.
// Clock: 2026-06-01T00:00:00.000Z plus one second per call of now(). Ids: act-1..., run-1.
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { ExpertWorkflowRuntime } = await import(`${C}/core/src/workflow/expert/runtime.ts`);
const { createExpertWorkflowDefinition } = await import(`${C}/core/src/workflow/definition.ts`);
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const n = (v: unknown) => v ?? null;
const BASE = Date.UTC(2026, 5, 1);
const sec = (t: string | undefined) => (t === undefined ? null : (Date.parse(t) - BASE) / 1000);
const brief = (s: any) => [
  s.status, n(s.currentPhase),
  s.phases.map((p: any) => `${p.phase}:${p.status}:${p.error ?? ""}`),
  s.graph.nodes.map((x: any) => `${x.id}:${x.status}:${x.attempts ?? ""}`),
  s.activities.map((a: any) => `${a.activityId}:${a.status}:${a.sessionId ?? ""}`),
  n(s.failure?.kind), n(s.pauseReason), sec(s.updatedAt),
];
const recordSummary = (r: any) =>
  r.recordType === "op" ? ["op", r.type, n(r.nodeId), n(r.nodeIds), n(r.phase), n(r.status), n(r.payload), sec(r.timestamp)]
  : r.recordType === "node" ? ["node", r.node.id, r.node.status, n(r.node.phase), r.node.dependsOn, sec(r.timestamp)]
  : r.recordType === "edge" ? ["edge", `${r.edge.from}->${r.edge.to}`, sec(r.timestamp)]
  : r.recordType === "meta" ? ["meta", r.phaseOrder, n(r.definitionId), sec(r.createdAt)]
  : [r.recordType];

function definition() {
  const d = createExpertWorkflowDefinition();
  const keep = ["arch_decompose", "exec", "final_critic", "complete"];
  return {
    ...d,
    phaseOrder: keep,
    phases: d.phases.filter((p: any) => keep.includes(p.phase)).map((p: any) =>
      p.phase === "arch_decompose" ? { ...p, seedGraphFromArtifact: { targetPhase: "exec" } } : p),
    strategy: { ...d.strategy, executor: { ...d.strategy.executor, maxConcurrentLoops: 1 } },
  };
}

async function run(name: string, input: any) {
  const calls: unknown[] = [];
  let tick = 0;
  let ids = 0;
  let saved: any = null;
  const steps = JSON.parse(JSON.stringify(input.steps));
  let controller = new AbortController();
  const store: any = {
    appendEvent: async (e: any) => { calls.push(["event", e.type, n(e.nodeId), n(e.message), n(e.payload), n(e.phase), sec(e.timestamp)]); },
    appendGraphRecord: async (_runId: string, r: any) => { calls.push(["record", recordSummary(r)]); },
    listRuns: async () => [],
    readEvents: async (runId: string) => { calls.push(["readEvents", runId]); return ["run_started", "phase_started", "run_completed"].map((type) => ({ kind: "expert", runId, timestamp: new Date(BASE).toISOString(), type })); },
    readLatestRun: async (o: any) => { calls.push(["readLatestRun", n(o.cwd), n(o.kind)]); return saved; },
    readRun: async (runId: string) => { calls.push(["readRun", runId]); return saved; },
    writeArtifact: async (_runId: string, relativePath: string, content: string) => {
      calls.push(["writeArtifact", relativePath, content]);
      return { path: `/abs/${relativePath}`, relativePath };
    },
    writeReport: async (_runId: string, content: string) => {
      calls.push(["writeReport", content.length]);
      return { path: "/abs/report.md", relativePath: "report.md" };
    },
    writeSnapshot: async (s: any) => { calls.push(["writeSnapshot", s.status, n(s.currentPhase), s.activities.length, sec(s.updatedAt)]); saved = JSON.parse(JSON.stringify(s)); },
  };
  const runtime = new ExpertWorkflowRuntime({
    agentRunner: {
      run: async (i: any) => {
        calls.push(["agent", i.phase, i.activityId, n(i.workflowKind), i.prompt.length, n(i.parentSessionId), n(i.traceContext?.traceId)]);
        await new Promise((resolve) => setTimeout(resolve, 0));
        const step = steps.shift() ?? { throw: "script exhausted" };
        if (step.session) await i.onChildSessionStarted(step.session);
        if (step.abort) {
          controller.abort(new Error("stop now"));
          throw new Error("aborted by script");
        }
        if (step.throw) throw new Error(step.throw);
        return { response: step.response, sessionId: `s-${i.activityId}`, ...(step.model ? { model: step.model } : {}) };
      },
    },
    createActivityId: () => `act-${++ids}`,
    createRunId: () => "run-1",
    definition: definition(),
    now: () => new Date(BASE + 1000 * tick++),
    store,
  });
  const results: unknown[] = [];
  const summarize = (r: any) => ({ response: [r.response.length, r.response.split("\n").at(-1)], runId: n(r.runId), status: n(r.status), reportPath: n(r.reportPath), snapshot: r.snapshot ? brief(r.snapshot) : null });
  for (const op of input.ops) {
    controller = new AbortController();
    try {
      if (op === "start") results.push(summarize(await runtime.start({ abortSignal: controller.signal, cwd: "/work/repo", sessionId: "sess-1", task: "Build it" })));
      else if (op === "resume") results.push(summarize(await runtime.resume({ abortSignal: controller.signal, cwd: "/work/repo" })));
      else if (op === "retry") results.push(summarize(await runtime.retry({ abortSignal: controller.signal, cwd: "/work/repo", runId: "run-1" })));
      else if (op === "status") results.push(summarize(await runtime.status({ cwd: "/work/repo", runId: "run-1" })));
      else if (op === "cancel") results.push(summarize(await runtime.cancel({ cwd: "/work/repo", runId: "run-1" })));
      else if (op.startsWith("events:")) results.push({ events: (await runtime.events({ runId: "run-1", limit: Number(op.slice(7)) })).map((e: any) => e.type) });
    } catch (error) {
      results.push({ error: (error as Error).message });
    }
  }
  row(name, input, calls, results);
}

const seed = JSON.stringify({ nodes: [{ id: "x", title: "X", prompt: "do x" }, { id: "y", title: "Y", dependsOn: ["x"] }] });
const pass = JSON.stringify({ verdict: "pass", reasoning: "", acceptanceGaps: [] });
await run("plain", {
  steps: [{ response: seed, session: { sessionId: "cs-a", model: "m1", turnId: "t1" } }, { response: "x done", session: { sessionId: "cs-x" } }, { response: "y done" }, { response: pass }],
  ops: ["start", "status", "events:2", "events:0"],
});
await run("critic-revision", {
  steps: [{ response: seed }, { response: "x done" }, { response: "y done" },
    { response: JSON.stringify({ verdict: "fail", reasoning: "x is wrong", acceptanceGaps: ["gap"], reopenProposals: [{ nodeId: "x", reason: "redo x", severity: "major" }, { nodeId: "zz", reason: "no such" }] }) },
    { response: "x redone" }, { response: pass }],
  ops: ["start"],
});
await run("phase-failure-then-resume", {
  steps: [{ throw: "agent broke" }, { response: seed }, { response: "x done" }, { response: "y done" }, { response: pass }],
  ops: ["start", "resume"],
});
await run("node-failure-then-retry", {
  steps: [{ response: seed }, { throw: "x broke" }, { throw: "x broke again" }, { throw: "x broke thrice" }, { response: "x done" }, { response: "y done" }, { response: pass }],
  ops: ["start", "retry"],
});
await run("cancel-mid-run", {
  steps: [{ response: seed }, { abort: true, session: { sessionId: "cs-x" } }],
  ops: ["start", "cancel"],
});
