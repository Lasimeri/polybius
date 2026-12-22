// The parsers of workflow/expert/parsers/*.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/parsers_probe.ts
// Rows: ["json", case, input, {ok|err}], ["seed", case, input, phase, output|null],
// ["gate", case, seed, gate, output], ["planner", case, input, phase, {ok|err}],
// ["prompts", case, input, output|null], ["critic", case, input, {ok|err}].
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const P = `${C}/core/src/workflow/expert/parsers`;
const json = await import(`${P}/json.ts`);
const seed = await import(`${P}/graph-seed.ts`);
const planner = await import(`${P}/planner-result.ts`);
const prompts = await import(`${P}/node-prompts.ts`);
const critic = await import(`${P}/critic.ts`);
const row = (r: unknown[]) => console.log(JSON.stringify(r));
const res = (f: () => unknown) => {
  try {
    return { ok: f() };
  } catch (error) {
    return { err: (error as Error).message };
  }
};
const S = JSON.stringify;

const jsonCases: Record<string, string> = {
  object: '{"a":1}',
  padded: '  \n{"a":[1,2]}\n ',
  fenced: 'Here:\n```json\n{"b":2}\n```\nok',
  fencedPlain: "```\n[1,2]\n```",
  fencedEmpty: "``````",
  braces: 'text {"c":3} trailing',
  bracesBad: "x { nope } y",
  none: "no json at all",
  reversed: "} {",
  bad: "{bad",
  float: '{"n":1.0,"m":2.5}',
  nested: 'a ```json {"x":{"y":"z"}} ``` b ```c```',
};
for (const [name, input] of Object.entries(jsonCases)) {
  row(["json", name, input, res(() => json.parsePlannerJson(input))]);
}

const seedCases: Record<string, string> = {
  plain: S({ nodes: [{ id: "a", title: "A" }, { name: "b", depends_on: ["a"] }], edges: [{ from: "a", to: "b" }] }),
  loose: S({ New_Nodes: [{ node_name: " x ", summary: "S", goal: "G", instructions: "do", collection: "c1", kind: "phase", phase: "p2" }] }),
  arrayNodes: S([{ id: "a" }, { description: "d", name: "b" }]),
  arrayEdges: S([{ from: "a", to: "b" }, { source: "b", target: "c" }]),
  arrayCollections: S([{ collectionId: "c", nodeIds: ["a"], frontierTarget: 3, explorable: true }]),
  selfCollection: S({ name: "col", goal: "g", metric: "m", frontier_target: 2.0, nodes: [{ id: "n" }] }),
  badFrontier: S({ collections: [{ id: "c", frontierTarget: 1.5 }, { id: "d", frontierTarget: -1 }] }),
  reasoning: S({ nodes: [], reasoning: "  why  " }),
  mixedArray: S([{ id: "a" }, 5]),
  nonObject: "42",
  notJson: "nothing",
  emptyId: S({ nodes: [{ id: "  " }, { id: "ok" }] }),
  edgesBad: S({ edges: [{ from: "a" }, { from: "x", to: "y" }, "z"] }),
};
for (const [name, input] of Object.entries(seedCases)) {
  row(["seed", name, input, "plan", seed.parseWorkflowGraphSeed(input, "plan")]);
}

const gateSeeds: Record<string, unknown> = {
  roots: { collections: [], edges: [{ from: "a", to: "b" }], nodes: [{ id: "a", title: "A", dependsOn: [], kind: "task" }, { id: "b", title: "B", dependsOn: [], kind: "task" }, { id: "c", title: "C", dependsOn: ["x"], kind: "task" }] },
  noRoots: { collections: [], edges: [], nodes: [{ id: "a", title: "A", dependsOn: ["z"], kind: "task" }] },
  existingEdge: { collections: [], edges: [{ from: "g", to: "a" }, { from: "q", to: "r" }], nodes: [{ id: "r", title: "R", dependsOn: [], kind: "task" }] },
  dupNodes: { collections: [], edges: [], nodes: [{ id: "a", title: "A", dependsOn: [], kind: "task" }, { id: "a", title: "A2", dependsOn: [], kind: "task" }] },
};
// A seed reaches gateRootSeedNodes from WorkflowGraphSeedSchema, so its keys come in schema
// order: the inputs are parsed by the schema first.
const { WorkflowGraphSeedSchema } = await import(`${C}/contracts/src/index.ts`);
for (const [name, input] of Object.entries(gateSeeds)) {
  const parsed = WorkflowGraphSeedSchema.parse(input);
  row(["gate", name, parsed, "g", seed.gateRootSeedNodes(parsed, "g")]);
}

const plannerCases: Record<string, string> = {
  direct: S({ nodes: [{ id: "a", title: "A" }], exhausted: true, reasoning: "r" }),
  loose: S({ new_nodes: [{ name: "x" }], collection_updates: ["x", 3], Exhausted: false, reasoning: " r " }),
  collections: S({ collections: [{ id: "c", nodeIds: ["a", "b"] }], nodes: "bad" }),
  arrayRaw: S([{ id: "a" }]),
  notJson: "nope",
  emptyObj: "{}",
  badReasoning: S({ reasoning: 5, nodes: [{ id: "n", title: 3 }] }),
};
for (const [name, input] of Object.entries(plannerCases)) {
  row(["planner", name, input, "plan", res(() => planner.parseWorkflowPlannerResult(input, "plan"))]);
}

const promptCases: Record<string, string> = {
  direct: S({ nodes: [{ id: "a", prompt: "p" }], reasoning: "r" }),
  array: S([{ node_id: "a", instructions: "i" }, { name: "b", goal: "g", title: "T" }]),
  keyed: S({ nodePrompts: { a: "pa", b: { description: "db" }, c: 3, "1": "one" } }),
  keyedOverride: S({ prompts: { a: { id: "z", prompt: "p" } } }),
  emptyDirect: S({ nodes: [] }),
  invalid: S({ nodes: [{ id: "a" }] }),
  notJson: "x",
  scalar: "5",
  reasoningOnly: S({ reasoning: "r" }),
};
for (const [name, input] of Object.entries(promptCases)) {
  row(["prompts", name, input, prompts.parseWorkflowNodePromptUpdateSet(input)]);
}

const criticCases: Record<string, string> = {
  direct: S({ verdict: "pass", reasoning: "fine" }),
  directFull: S({ verdict: "fail", reasoning: "r", acceptanceGaps: ["g"], reopenProposals: [{ nodeId: "a", reason: "x", severity: "major" }] }),
  passed: S({ passed: false, summary: "s", reopenNodes: ["a", 3, "b"] }),
  overall: S({ overallVerdict: "conditionallyApproved", acceptance_gaps: [" g ", 1, ""] }),
  overallFail: S({ overallVerdict: "rejected", reopen_proposals: [{ node_name: "n", issue: "i", severity: "huge" }, { nodeId: "m" }] }),
  verdictOnly: S({ verdict: "fail", reopenNodes: ["x"] }),
  noVerdict: S({ reasoning: "r" }),
  badVerdict: S({ verdict: "maybe" }),
  notJson: "nothing",
  array: "[1]",
  emptyReopen: S({ verdict: "fail", reopenNodes: ["x"], reasoning: "" }),
};
for (const [name, input] of Object.entries(criticCases)) {
  row(["critic", name, input, res(() => critic.parseCriticResult(input))]);
}
