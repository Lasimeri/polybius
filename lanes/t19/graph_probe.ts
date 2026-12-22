// workflow/scheduler/graph.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/graph_probe.ts
// Rows: [function, case, input, output]. A graph is printed once: ["graph", name, graph].
// Functions that return a snapshot are run on the "empty" snapshot of prompts_probe.out with
// `graph` (and the input's other keys) set over it; their output row holds only the keys the
// function can change: activities, artifacts, graph, sessionLinks, updatedAt.
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const g = await import(`${C}/core/src/workflow/scheduler/graph.ts`);
const { WorkflowGraphSchema } = await import(`${C}/contracts/src/index.ts`);
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));

const node = (id: string, status: string, extra: Record<string, unknown> = {}) =>
  ({ id, kind: "task", status, title: id.toUpperCase(), ...extra });
const graphs: Record<string, unknown> = {
  plain: {
    edges: [{ from: "a", to: "b" }, { from: "b", to: "c" }],
    nodes: [node("a", "completed"), node("b", "pending"), node("c", "pending"), node("d", "pending"), node("e", "failed")],
  },
  explore: {
    collections: [
      { collectionId: "c1", explorable: true, nodeIds: ["x1", "x2", "x3"] },
      { collectionId: "c2", explorable: true },
      { collectionId: "c3", explorable: true, exhausted: true, nodeIds: ["z1"] },
      { collectionId: "c4", nodeIds: ["w1"] },
    ],
    edges: [],
    nodes: [
      node("e1", "pending"), node("x1", "pending"), node("y1", "pending", { collectionId: "c2" }),
      node("x2", "pending"), node("y2", "pending", { collectionId: "c2" }), node("x3", "completed"),
      node("z1", "pending"), node("w1", "pending"), node("e2", "pending", { dependsOn: ["e1"] }),
    ],
  },
  done: {
    collections: [
      { collectionId: "k1", explorable: true, nodeIds: ["n1"], status: "exhausted" },
      { collectionId: "k2", explorable: true, nodeIds: ["n2"] },
      { collectionId: "k3", explorable: true },
      { collectionId: "k4", explorable: false, nodeIds: ["n1"] },
    ],
    edges: [],
    nodes: [node("n1", "completed"), node("n2", "skipped"), node("n3", "cancelled"), node("n4", "failed")],
  },
  phased: {
    collections: [
      { collectionId: "p1", phase: "exec", nodeIds: ["q1"] },
      { collectionId: "p2", phase: "plan" },
      { collectionId: "p3", nodeIds: ["q1", "q2"] },
      { collectionId: "p4" },
      { collectionId: "p5", nodeIds: ["q3"] },
    ],
    edges: [],
    nodes: [node("q1", "active", { collectionId: "p3" }), node("q2", "pending", { collectionId: "p1" }), node("q3", "completed")],
  },
};
for (const [name, graph] of Object.entries(graphs)) {
  graphs[name] = WorkflowGraphSchema.parse(graph);
  row("graph", name, graphs[name]);
}
const sets: [string, string[]][] = [
  ["all", ["a", "b", "c", "d", "e", "e1", "e2", "x1", "x2", "x3", "y1", "y2", "z1", "w1", "n1", "n2", "n3", "n4", "q1", "q2", "q3"]],
  ["some", ["b", "d", "x1", "y2", "w1", "n1", "n2", "q2"]],
  ["none", []],
];
// ["set", name, ids] once; then one "executable" row per graph and set:
// {ready, ordered (node ids), blocked, complete: [waits=false, waits=true],
//  inPhase: {exec: [per collection], plan: [per collection]}}.
for (const [setName, ids] of sets) row("set", setName, ids);
for (const name of Object.keys(graphs)) {
  const graph = graphs[name] as any;
  for (const [setName, ids] of sets) {
    const set = new Set(ids);
    const inPhase = (phase: string) =>
      (graph.collections ?? []).map((c: any) => g.isCollectionInPhase(c, graph, set, phase));
    row("executable", `${name}/${setName}`, { graph: name, set: setName }, {
      ready: g.readyExecutableNodes(graph, set).map((n: any) => n.id),
      ordered: g.orderedReadyExecutableNodes(graph, set).map((n: any) => n.id),
      blocked: g.blockedExecutableNodes(graph, set),
      complete: [g.areExecutableNodesComplete(graph, set, false), g.areExecutableNodesComplete(graph, set, true)],
      inPhase: { exec: inPhase("exec"), plan: inPhase("plan") },
    });
  }
  row("collections", name, { graph: name }, g.graphCollections(graph));
  row("collectionNodeIds", name, { graph: name }, (graph.collections ?? []).map((c: any) => g.collectionNodeIdsForGraph(c, graph)));
  row("frontier", name, { graph: name }, (graph.collections ?? []).map((c: any) => g.collectionFrontier(graph, c)));
  row("nodeById", name, { graph: name }, ["a", "x2", "zz"].map((id) => g.nodeById(graph, id) ?? null));
}
row("edgeId", "plain", { from: "a", to: "b" }, g.edgeId({ from: "a", to: "b" }));
row("compact", "mixed", null, g.compactWorkflowPayload({ a: 1, b: undefined, c: null, d: "x", e: false }));

const base = { activities: [], artifacts: [], runId: "run-1", updatedAt: "old" };
// Each snapshot row prints only what its function changes (the rest is passed through):
// updateNode: graph.nodes (collections and edges are the input's); updateCollection:
// {collections, updatedAt}; upsertActivity: {activities, sessionLinks, updatedAt};
// addArtifact: {artifacts, updatedAt}.
const nodeCases: [string, string, string, Record<string, unknown>][] = [
  ["active", "plain", "b", { error: undefined, status: "active" }],
  ["complete", "plain", "e", { attempts: 3, error: undefined, status: "completed" }],
  ["failed", "plain", "b", { attempts: 1, error: "boom", status: "failed" }],
  ["attempts-undefined", "explore", "x1", { attempts: undefined, error: undefined, status: "completed" }],
  ["missing", "plain", "zz", { status: "active" }],
];
for (const [name, graphName, nodeId, patch] of nodeCases) {
  const snapshot = { ...base, graph: graphs[graphName] };
  row("updateNode", name, { graph: graphName, nodeId, patch: Object.fromEntries(Object.entries(patch).map(([k, v]) => [k, v === undefined ? "<undefined>" : v])) },
    g.updateGraphNode(snapshot, nodeId, patch).graph.nodes);
}
const collectionCases: [string, string, string, Record<string, unknown>][] = [
  ["existing-status", "explore", "c1", { status: "active" }],
  ["existing-last", "explore", "c2", { lastCompletionAt: "2026-01-01T00:00:00.000Z" }],
  ["exhaust", "done", "k2", { collectionId: "k2", explorable: true, nodeIds: ["n2"], exhausted: true, status: "exhausted", errorCount: 2, plannerRuns: 4, analyzedNodeIds: ["n2"] }],
  ["new", "explore", "c9", { goal: "find", explorable: true }],
  ["no-collections", "plain", "n", { status: "draining" }],
  ["other-id", "explore", "c1", { collectionId: "zz", title: "T" }],
];
for (const [name, graphName, collectionId, patch] of collectionCases) {
  const snapshot = { ...base, graph: graphs[graphName] };
  const next = g.updateGraphCollection(snapshot, collectionId, patch, "2026-02-02T00:00:00.000Z");
  row("updateCollection", name, { graph: graphName, collectionId, patch },
    { collections: next.graph.collections, updatedAt: next.updatedAt });
}
const act = (id: string, extra: Record<string, unknown> = {}) =>
  ({ activityId: id, inputArtifactPaths: [], kind: "agent_session", outputArtifactPaths: [], phase: "exec", startedAt: "t", status: "active", ...extra });
const activitiesBefore = [act("a1", { sessionId: "s1" }), act("a2", { nodeId: "n", sessionId: "s2", status: "completed", completedAt: "t2" })];
const upserts: [string, unknown][] = [
  ["append", act("a3", { sessionId: "s3", traceId: "tr", turnId: "u" })],
  ["replace", act("a1", { sessionId: "s1", status: "failed", error: "x" })],
  ["no-session", act("a4")],
];
row("activitiesBefore", activitiesBefore);
for (const [name, activity] of upserts) {
  const snapshot = { ...base, activities: activitiesBefore, graph: graphs.plain };
  const next = g.upsertActivity(snapshot, activity, "2026-03-03T00:00:00.000Z");
  row("upsertActivity", name, activity,
    { activities: next.activities, sessionLinks: next.sessionLinks, updatedAt: next.updatedAt });
}
const art = (path: string, label: string) => ({ contentType: "text/markdown", createdAt: "t", label, path });
const artifactsBefore = [art("a.md", "A"), art("b.md", "B")];
for (const [name, artifact] of [["append", art("c.md", "C")], ["replace", art("a.md", "A2")]] as const) {
  const snapshot = { ...base, artifacts: artifactsBefore, graph: graphs.plain };
  const next = g.addArtifact(snapshot, artifact, "2026-04-04T00:00:00.000Z");
  row("addArtifact", name, { artifacts: artifactsBefore, artifact },
    { artifacts: next.artifacts, updatedAt: next.updatedAt });
}
