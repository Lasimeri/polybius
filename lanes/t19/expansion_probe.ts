// workflow/scheduler/prompts.ts and workflow/scheduler/planner-expansion.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/expansion_probe.ts
// Snapshots are the "empty" snapshot of prompts_probe.out with the row's `over` keys set over it.
// Rows:
//   ["safeName", input, output]
//   ["nodePrompt", case, {over, node, phase}, output]
//   ["plannerPrompt", case, {over, collection, phase}, output]
//   ["expand", case, {over, collection, raw, unseen}, {addedEdges, addedNodes, collection,
//     collections, edges, nodes, updatedAt} | {error}]   (timestamp "2026-05-05T00:00:00.000Z")
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const prompts = await import(`${C}/core/src/workflow/scheduler/prompts.ts`);
const expansion = await import(`${C}/core/src/workflow/scheduler/planner-expansion.ts`);
const graph = await import(`${C}/core/src/workflow/scheduler/graph.ts`);
const fs = await import("node:fs");
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));
const empty = fs.readFileSync(new URL("./prompts_probe.out", import.meta.url), "utf8").split("\n")
  .filter((line: string) => line.startsWith('["snapshot","empty"')).map((line: string) => JSON.parse(line)[2])[0];
const snap = (over: Record<string, unknown>) => ({ ...empty, ...over });

for (const input of ["", "abc", "a b/c", "x".repeat(120), "\u00e9\ud83d\ude00z", "A-Z_0.9", "///"]) {
  row("safeName", input, prompts.safeArtifactName(input));
}

const node = (id: string, status: string, extra: Record<string, unknown> = {}) =>
  ({ id, dependsOn: [], kind: "task", status, title: id.toUpperCase(), ...extra });
const art = (path: string, label: string) => ({ contentType: "text/markdown", createdAt: "t", label, path });
const nodeCases: [string, Record<string, unknown>, Record<string, unknown>, string][] = [
  ["bare", {}, node("n1", "pending"), "exec"],
  ["full", { artifacts: [art("artifacts/a.md", "A"), art("artifacts/b.md", "B")] },
    node("n2", "active", { description: "Do it", prompt: "Exactly so" }), "plan"],
  ["empty-strings", {}, node("n3", "pending", { description: "", prompt: "" }), "exec"],
];
for (const [name, over, n, phase] of nodeCases) {
  row("nodePrompt", name, { over, node: n, phase }, prompts.buildDefaultNodePrompt(snap(over), n, phase));
}
const g1 = {
  collections: [{ collectionId: "c1", nodeIds: ["a", "zz"] }],
  edges: [],
  nodes: [node("a", "completed", { description: "first" }), node("b", "pending", { collectionId: "c1" }), node("c", "pending")],
};
const plannerCases: [string, Record<string, unknown>, Record<string, unknown>, string][] = [
  ["bare", {}, { collectionId: "c0" }, "exec"],
  ["full", { graph: g1 }, { collectionId: "c1", title: "Coll", goal: "Find bugs", metric: "count", nodeIds: ["a", "zz"] }, "exec"],
  ["empty-title", { graph: g1 }, { collectionId: "c1", title: "", goal: "", metric: "" }, "plan"],
];
for (const [name, over, collection, phase] of plannerCases) {
  row("plannerPrompt", name, { over, collection, phase }, prompts.buildDefaultPlannerPrompt(snap(over), collection, phase));
}

const g2 = {
  collections: [
    { collectionId: "c1", explorable: true, nodeIds: ["a"] },
    { collectionId: "c2", explorable: true, status: "draining" },
  ],
  edges: [{ from: "a", to: "b" }],
  nodes: [node("a", "completed"), node("b", "pending")],
};
const g3 = {
  collections: [{ collectionId: "c1", explorable: true, nodeIds: ["a"] }],
  edges: [],
  nodes: [node("a", "completed")],
};
const pn = (id: string, extra: Record<string, unknown> = {}) => ({ id, title: `T ${id}`, ...extra });
const extra = { model: "m", response: "r", sessionId: "s", traceId: "tr", turnId: "u" };
const expandCases: [string, Record<string, unknown>, string, Record<string, unknown>, string[]][] = [
  ["add-two", { graph: g2 }, "c1", { nodes: [pn("x", { dependsOn: ["a"], description: "d", prompt: "p" }), pn("y", { dependsOn: ["x"], kind: "phase", phase: "exec", collectionId: "other" })], edges: [] }, []],
  ["explicit-edges", { graph: g2 }, "c1", { nodes: [pn("x"), pn("y")], edges: [{ from: "x", to: "y" }, { from: "b", to: "x" }], collectionNodeIds: ["y"], reasoning: "why" }, ["a"]],
  ["exhausted", { graph: g2 }, "c1", { nodes: [], edges: [], exhausted: true }, []],
  ["draining", { graph: g3 }, "c1", { nodes: [], edges: [] }, []],
  ["draining-to-exhausted", { graph: g2 }, "c2", { nodes: [], edges: [] }, []],
  ["unseen-active", { graph: g3 }, "c1", { nodes: [], edges: [] }, ["a", "a", "q"]],
  ["frontier-active", { graph: g2 }, "c1", { nodes: [], edges: [], collectionNodeIds: ["b"] }, []],
  ["dup-node", { graph: g2 }, "c1", { nodes: [pn("a")] }, []],
  ["dup-new-node", { graph: g2 }, "c1", { nodes: [pn("x"), pn("x")] }, []],
  ["self-loop", { graph: g2 }, "c1", { nodes: [pn("x")], edges: [{ from: "x", to: "x" }] }, []],
  ["unknown-source", { graph: g2 }, "c1", { nodes: [pn("x")], edges: [{ from: "q", to: "x" }] }, []],
  ["unknown-target", { graph: g2 }, "c1", { nodes: [pn("x")], edges: [{ from: "x", to: "q" }] }, []],
  ["dup-edge", { graph: g2 }, "c1", { nodes: [], edges: [{ from: "a", to: "b" }] }, []],
  ["dup-edge-new", { graph: g2 }, "c1", { nodes: [pn("x")], edges: [{ from: "a", to: "x" }, { from: "a", to: "x" }] }, []],
  ["cycle", { graph: g2 }, "c1", { nodes: [], edges: [{ from: "b", to: "a" }] }, []],
  ["cycle-new", { graph: g2 }, "c1", { nodes: [pn("x", { dependsOn: ["b"] })], edges: [{ from: "x", to: "a" }] }, []],
  ["dependency-unknown", { graph: g2 }, "c1", { nodes: [pn("x", { dependsOn: ["nope"] })] }, []],
];
for (const [name, over, collectionId, raw, unseen] of expandCases) {
  const snapshot = snap(over);
  const collection = graph.graphCollections(snapshot.graph).find((c: any) => c.collectionId === collectionId);
  let out: unknown;
  try {
    const r = expansion.applyPlannerExpansion(snapshot, collection, { ...raw, ...extra }, unseen, "2026-05-05T00:00:00.000Z");
    out = {
      addedEdges: r.addedEdges, addedNodes: r.addedNodes, collection: r.collection,
      collections: r.snapshot.graph.collections, edges: r.snapshot.graph.edges, nodes: r.snapshot.graph.nodes,
      updatedAt: r.snapshot.updatedAt,
    };
  } catch (error) {
    out = { error: (error as Error).message };
  }
  row("expand", name, { over, collectionId, raw, unseen }, out);
}
