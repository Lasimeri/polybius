// workflow/lifecycle.ts: every exported function on fixed snapshots.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/lifecycle_probe.ts
// One row per case: [function, case, input, output].
//   input: {over (keys over the "empty" snapshot of prompts_probe.out), options, seed | updates}
//   output: {error: message} | the result with its snapshot replaced by brief(snapshot):
//     {nodes: [[id, status, error, reopenAttempts, title, prompt, description, phase,
//     dependsOn, collectionId, kind]], edges: ["a->b"], collections, phases, activities:
//     [[activityId, status, completedAt, error]], sessionLinks, status, completedAt, updatedAt}
//     (absent = null).
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const lc = await import(`${C}/core/src/workflow/lifecycle.ts`);
const fs = await import("node:fs");
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const empty = fs.readFileSync(new URL("./prompts_probe.out", import.meta.url), "utf8").split("\n")
  .filter((line: string) => line.startsWith('["snapshot","empty"')).map((line: string) => JSON.parse(line)[2])[0];
const n = (v: unknown) => v ?? null;
const brief = (s: any) => ({
  nodes: s.graph.nodes.map((x: any) => [x.id, x.status, n(x.error), n(x.reopenAttempts), x.title, n(x.prompt), n(x.description), n(x.phase), x.dependsOn, n(x.collectionId), x.kind]),
  edges: s.graph.edges.map((e: any) => `${e.from}->${e.to}`),
  collections: n(s.graph.collections),
  phases: s.phases,
  activities: s.activities.map((a: any) => [a.activityId, a.status, n(a.completedAt), n(a.error)]),
  sessionLinks: s.sessionLinks,
  status: s.status,
  completedAt: n(s.completedAt),
  updatedAt: s.updatedAt,
});
const node = (id: string, status: string, extra: Record<string, unknown> = {}) =>
  ({ id, dependsOn: [], kind: "task", status, title: id.toUpperCase(), ...extra });
const activity = (activityId: string, status: string, extra: Record<string, unknown> = {}) =>
  ({ activityId, inputArtifactPaths: [], kind: "agent_session", outputArtifactPaths: [], phase: "exec", startedAt: "2026-01-01T00:00:00.000Z", status, ...extra });
const T = "2026-06-01T00:00:00.000Z";

function run(fn: string, name: string, input: any) {
  const snapshot = { ...empty, ...input.over };
  let output: any;
  try {
    const r = fn === "applyWorkflowGraphSeed" ? lc[fn](snapshot, input.seed, input.options)
      : fn === "applyWorkflowNodePromptUpdates" ? lc[fn](snapshot, input.updates, input.options)
      : lc[fn](snapshot, input.options);
    output = { ...r, snapshot: brief(r.snapshot) };
  } catch (error) {
    output = { error: (error as Error).message };
  }
  row(fn, name, input, output);
}

const g = (nodes: any[], extra: Record<string, unknown> = {}) => ({
  graph: { collections: [], edges: [], nodes },
  ...extra,
});
const mixed = g([node("a", "active", { phase: "exec" }), node("b", "pending"), node("c", "active", { phase: "plan" })], {
  phases: [{ phase: "exec", status: "active", startedAt: "s" }, { phase: "plan", status: "active" }, { phase: "x", status: "pending" }],
  activities: [activity("act-1", "active", { nodeId: "a" }), activity("act-2", "active", { phase: "plan" }), activity("act-3", "completed", { nodeId: "b" }), activity("act-4", "active", { phase: "other", error: "kept" })],
});
run("reconcileWorkflowSnapshotForResume", "all", { over: mixed, options: { timestamp: T } });
run("reconcileWorkflowSnapshotForResume", "scoped", { over: mixed, options: { timestamp: T, nodeIds: ["a"], reason: "why" } });
run("reconcileWorkflowSnapshotForResume", "no-phases", { over: mixed, options: { timestamp: T, nodeIds: ["a", "c"], resetPhases: false } });
run("reconcileWorkflowSnapshotForResume", "no-activities", { over: mixed, options: { timestamp: T, resetActivities: false } });
run("reconcileWorkflowSnapshotForResume", "unchanged", { over: g([node("a", "pending")]), options: { timestamp: T } });
run("cancelWorkflowSnapshot", "running", { over: { ...mixed, completedAt: undefined }, options: { timestamp: T } });
run("cancelWorkflowSnapshot", "already", { over: g([node("a", "completed")], { phases: [], status: "cancelled", completedAt: T }), options: { timestamp: T } });
run("cancelWorkflowSnapshot", "reason", { over: g([node("a", "pending")], { phases: [{ phase: "exec", status: "pending", completedAt: "c", error: "e" }] }), options: { timestamp: T, reason: "user stop" } });
run("reopenWorkflowGraphNode", "ok", { over: g([node("a", "completed"), node("b", "failed", { reopenAttempts: 1 })]), options: { nodeId: "b", timestamp: T } });
run("reopenWorkflowGraphNode", "missing", { over: g([node("a", "completed")]), options: { nodeId: "z", timestamp: T } });
run("reopenWorkflowGraphNode", "bad-status", { over: g([node("a", "active")]), options: { nodeId: "a", timestamp: T } });
run("reopenWorkflowGraphNode", "max", { over: g([node("a", "skipped", { reopenAttempts: 3 })]), options: { nodeId: "a", timestamp: T, maxReopens: 3, reason: "r" } });
const base = g([node("a", "completed")], { graph: { collections: [{ collectionId: "c0" }], edges: [], nodes: [node("a", "completed")] } });
run("applyWorkflowGraphSeed", "ok", { over: base, options: { timestamp: T, phase: "exec" }, seed: {
  nodes: [{ id: "x", title: "X", dependsOn: ["a", "a", ""], collectionId: "c1" }, { id: "y", title: "Y", kind: "phase", phase: "plan", prompt: "p", description: "d", dependsOn: ["x"] }],
  edges: [{ from: "a", to: "y" }],
  collections: [{ collectionId: "c1", explorable: true, goal: "g", nodeIds: ["a"] }, { collectionId: "c2", phase: "plan", frontierTarget: 2 }],
} });
run("applyWorkflowGraphSeed", "empty", { over: base, options: { timestamp: T }, seed: {} });
run("applyWorkflowGraphSeed", "dup-node", { over: base, options: { timestamp: T }, seed: { nodes: [{ id: "a", title: "A" }] } });
run("applyWorkflowGraphSeed", "self-loop", { over: base, options: { timestamp: T }, seed: { nodes: [{ id: "x", title: "X" }], edges: [{ from: "x", to: "x" }] } });
run("applyWorkflowGraphSeed", "unknown-source", { over: base, options: { timestamp: T }, seed: { edges: [{ from: "q", to: "a" }] } });
run("applyWorkflowGraphSeed", "unknown-target", { over: base, options: { timestamp: T }, seed: { edges: [{ from: "a", to: "q" }] } });
run("applyWorkflowGraphSeed", "dup-edge", { over: { graph: { collections: [], edges: [{ from: "a", to: "b" }], nodes: [node("a", "completed"), node("b", "pending")] } }, options: { timestamp: T }, seed: { edges: [{ from: "a", to: "b" }] } });
run("applyWorkflowGraphSeed", "cycle", { over: { graph: { collections: [], edges: [{ from: "a", to: "b" }], nodes: [node("a", "completed"), node("b", "pending")] } }, options: { timestamp: T }, seed: { edges: [{ from: "b", to: "a" }] } });
run("applyWorkflowGraphSeed", "dup-collection", { over: base, options: { timestamp: T }, seed: { collections: [{ collectionId: "c0" }] } });
run("applyWorkflowGraphSeed", "unknown-member", { over: base, options: { timestamp: T }, seed: { collections: [{ collectionId: "c9", nodeIds: ["q"] }] } });
run("applyWorkflowGraphSeed", "zod", { over: base, options: { timestamp: T }, seed: { nodes: [{ id: "x" }] } });
const prompted = g([node("a", "pending", { phase: "exec", prompt: "old" }), node("b", "pending"), node("c", "pending", { phase: "plan" })]);
run("applyWorkflowNodePromptUpdates", "ok", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "a", prompt: "new" }, { id: "b", title: "Bee", description: "dd" }] });
run("applyWorkflowNodePromptUpdates", "none", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [] });
run("applyWorkflowNodePromptUpdates", "same", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "a", prompt: "old" }] });
run("applyWorkflowNodePromptUpdates", "dup", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "a", prompt: "x" }, { id: "a", title: "y" }] });
run("applyWorkflowNodePromptUpdates", "unknown", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "q", prompt: "x" }] });
run("applyWorkflowNodePromptUpdates", "phase", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "c", prompt: "x" }] });
run("applyWorkflowNodePromptUpdates", "zod", { over: prompted, options: { phase: "exec", timestamp: T }, updates: [{ id: "a" }] });
