// workflow/definition.ts and workflow/expert/prompts.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/prompts_probe.ts
// First line: JSON.stringify(createExpertWorkflowDefinition()) (written to definition_probe.out).
// Other lines: [name, input, output] (written to prompts_probe.out).
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const def = await import(`${C}/core/src/workflow/definition.ts`);
const prompts = await import(`${C}/core/src/workflow/expert/prompts.ts`);
const { WorkflowRunSnapshotSchema, WorkflowGraphNodeSchema, WorkflowDefinitionSchema } = await import(
  `${C}/contracts/src/index.ts`
);
const definition = def.createExpertWorkflowDefinition();
console.log(JSON.stringify(definition));
const row = (name: string, input: unknown, output: unknown) =>
  console.log(JSON.stringify([name, input, output]));

const graph = prompts.createPhaseGraph(definition);
const base = {
  activities: [],
  artifacts: [],
  createdAt: "2026-01-02T03:04:05.000Z",
  cwd: "/work/repo",
  graph,
  kind: "expert",
  phaseOrder: definition.phaseOrder,
  phases: definition.phaseOrder.map((phase: string) => ({ phase, status: "pending" })),
  runId: "run-1",
  schemaVersion: 1,
  status: "running",
  strategy: { ...definition.strategy, clarify: { ...definition.strategy.clarify, confidenceThreshold: 0.75 } },
  task: "Add a login page\nwith tests",
  updatedAt: "2026-01-02T03:05:00.000Z",
};
const empty = WorkflowRunSnapshotSchema.parse(base);
const full = WorkflowRunSnapshotSchema.parse({
  ...base,
  activities: [
    { activityId: "act-1", kind: "agent_session", phase: "exec", startedAt: "t0", status: "completed", nodeId: "n1", artifactPath: "artifacts/n1.md", sessionId: "s1", turnId: "u1" },
    { activityId: "act-2", kind: "actor_agent", phase: "exec", startedAt: "t1", status: "failed", error: "boom" },
    { activityId: "act-3", kind: "agent_session", phase: "clarify", startedAt: "t2", status: "active", nodeId: "" },
  ],
  artifacts: [
    { contentType: "text/markdown", createdAt: "t", label: "Clarify", path: "artifacts/01-clarify.md", phase: "clarify" },
    { contentType: "text/markdown", createdAt: "t", label: "Task Analysis", path: "artifacts/02-task-analysis.md" },
  ],
  graph: {
    ...graph,
    nodes: [
      ...graph.nodes,
      { id: "n1", kind: "task", phase: "exec", status: "completed", title: "Node one", attempts: 2 },
      { id: "n2", kind: "task", status: "failed", title: "Node two", attempts: 0, error: "bad" },
    ],
  },
  phases: definition.phaseOrder.map((phase: string, index: number) =>
    index === 0 ? { phase, status: "completed", artifactPath: "artifacts/01-clarify.md" } : { phase, status: "pending" }),
});
const phaseDef = (phase: string) => definition.phases.find((entry: { phase: string }) => entry.phase === phase);

// Shared inputs are printed once and named in the rows: ["snapshot", name, value].
row("snapshot", "empty", empty);
row("snapshot", "full", full);
for (const [name, snapshot] of [["empty", empty], ["full", full]] as const) {
  for (const phase of ["clarify", "arch_decompose", "exec"]) {
    row("phasePrompt", { case: `${name}-${phase}`, snapshot: name, definition: phase }, prompts.buildPhasePrompt(snapshot, phaseDef(phase)));
  }
  const nodes = [
    WorkflowGraphNodeSchema.parse({ id: "phase:exec", kind: "phase", phase: "exec", status: "pending", title: "Execute" }),
    WorkflowGraphNodeSchema.parse({ id: "n1", kind: "task", phase: "exec", status: "pending", title: "Node one", description: "do it", prompt: "carefully" }),
    WorkflowGraphNodeSchema.parse({ id: "n3", kind: "task", status: "pending", title: "Bare", description: "" }),
  ];
  for (const node of nodes) {
    row("nodePrompt", { case: `${name}-${node.id}`, snapshot: name, definition: "exec", node }, prompts.buildScheduledNodePrompt(snapshot, phaseDef("exec"), node));
  }
  for (const phase of ["exec", "clarify", "none"]) {
    row("summary", { case: `${name}-${phase}`, snapshot: name, phase }, prompts.buildScheduledPhaseSummary(snapshot, phase));
  }
  row("report", { case: name, snapshot: name }, prompts.buildReport(snapshot));
}

const res = (f: () => unknown) => {
  try {
    return { ok: f() };
  } catch (error) {
    return { err: (error as Error).message };
  }
};
row("phaseGraph", { case: "expert", definition: "expert" }, res(() => prompts.createPhaseGraph(definition)));
const single = WorkflowDefinitionSchema.parse({ ...definition, phaseOrder: ["clarify"], phases: [phaseDef("clarify")] });
row("phaseGraph", { case: "single", definition: single }, res(() => prompts.createPhaseGraph(single)));
const missing = { ...single, phaseOrder: ["clarify", "ghost"] };
row("phaseGraph", { case: "missing", definition: missing }, res(() => prompts.createPhaseGraph(missing)));
for (const [phase, status] of [["exec", "active"], ["ghost", "failed"], ["exec", null]] as const) {
  row("updateStatus", { case: `${phase}-${status}`, graph: "full", phase, status }, prompts.updateGraphNodeStatus(full.graph, phase, status ?? undefined));
}
