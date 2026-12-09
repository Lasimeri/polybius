// What the original answers for lane t7's second batch: the CreateWorkflow display and the
// workflow observation displays (GetWorkflowRun, ListWorkflowRuns, EvalWorkflowSnippet,
// ListSavedWorkflows, ListModels, ResumeWorkflowRun). A rejected input prints zod's issues.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/batch2_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const C = `${P}/core/src`;
const contracts = await import(`${P}/contracts/src/index.ts`);
const cwd = await import(`${C}/tool/executor/create-workflow-display.ts`);
const wod = await import(`${C}/tool/executor/workflow-observation-display.ts`);

// Strings longer than 64 UTF-16 units print as <len=N tail=LAST16> (the Rust test compacts the
// same way).
const compact = (_key: string, value: unknown) =>
  typeof value === "string" && value.length > 64
    ? `<len=${value.length} tail=${value.slice(-16)}>`
    : value;
const show = (label: string, value: unknown) =>
  console.log(`${label}\t${JSON.stringify(value, compact)}`);
const check = (label: string, schema: { safeParse: (v: unknown) => { success: boolean; error?: { issues: unknown } } }, value: unknown) => {
  const parsed = schema.safeParse(value);
  if (!parsed.success) show(`REJECTED ${label}`, parsed.error?.issues);
};

console.log("# create workflow display");
const diagnostics = Array.from({ length: 101 }, (_, i) => ({
  code: 2304,
  column: i + 1,
  line: 2,
  message: i === 0 ? String.fromCodePoint(0xe9).repeat(2050) : `d${i}`,
}));
const created = {
  diagnostics,
  ok: false,
  response: "r",
  fill: { siteId: "hole#1", name: "n", line: 3 },
};
check("created", contracts.CreateWorkflowOutputSchema, created);
show("create wrong tool", cwd.createCreateWorkflowDisplay("Bash", created) ?? null);
show("create invalid", cwd.createCreateWorkflowDisplay("CreateWorkflow", { ok: true }) ?? null);
const retuned = {
  diagnostics: [],
  ok: true,
  response: "r",
  retuned: { runId: "run-1", maxConcurrency: 2, previous: 1, defaultConcurrency: 4 },
};
check("retuned", contracts.CreateWorkflowOutputSchema, retuned);
show("create retuned", cwd.createCreateWorkflowDisplay("CreateWorkflow", retuned) ?? null);
const fillDisplay = cwd.createCreateWorkflowDisplay("FillWorkflowHole", created);
show("create fill head", { ...fillDisplay, diagnostics: fillDisplay?.diagnostics.slice(0, 2) });
show("create fill diagnostics length", fillDisplay?.diagnostics.length);
show("create fill last", fillDisplay?.diagnostics[99]);
show("create amend ok", cwd.createCreateWorkflowDisplay("AmendWorkflow", { diagnostics: [{ code: 1, column: 2, line: 3, message: "m" }], ok: true, response: "x" }) ?? null);

console.log("# observation displays");
const run = {
  runId: "run-1",
  label: "label",
  labelSource: "name",
  status: "completed",
  ownedByThisSession: true,
  possiblyInterrupted: true,
  createdAt: 1,
  updatedAt: 2,
  spentTokens: 3,
};
const getRun = {
  ...Object.fromEntries(Object.entries(run).filter(([key]) => key !== "spentTokens")),
  stopReason: "provider",
  summary: "s",
  generatedAt: 10,
  usage: { spentTokens: 3, nodesObserved: 4, nodesRunning: 0, nodesCompleted: 4, nodesFailed: 0 },
  actors: Array.from({ length: 33 }, (_, i) => ({ siteId: `a${i}`, ordinal: i, name: `n${i}` })),
  logTail: Array.from({ length: 41 }, (_, i) => ({ sequence: i, message: i === 40 ? "x".repeat(1100) : `m${i}`, ...(i === 39 ? { at: 5 } : {}) })),
  subagents: [
    { siteId: "s1", ordinal: 0, name: "sub", state: "executing", phaseName: "p", currentAsk: { siteId: "s1", ordinal: 0, instructionsHead: "h", startedAt: 1, turn: 2, toolCalls: 3, lastTool: { name: "Read", target: "f", at: 6 } }, wait: { cause: "slot", retryAfterMs: 4, since: 5 }, parkedOn: "q", stepsSettled: 1, stepsFailed: 0, tokens: 9, lastProgressAt: 7 },
    { siteId: "s2", ordinal: 1, state: "done", stepsSettled: 2, stepsFailed: 1, tokens: 0 },
  ],
  phases: [],
  health: { lastProgressAt: 1, consecutiveFailures: 0, cachedSteps: 0, leftoverRunning: 1, pendingQuestionsKnown: true },
  result: "y".repeat(4100),
  error: { code: "E", message: "boom", providerStop: { kind: "other", reason: "why" } },
};
check("getRun", contracts.GetWorkflowRunOutputSchema, getRun);
show("get run", wod.createWorkflowObservationDisplay("GetWorkflowRun", getRun) ?? null);
const listRuns = { runs: [run], truncated: true };
check("listRuns", contracts.ListWorkflowRunsOutputSchema, listRuns);
show("list runs", wod.createWorkflowObservationDisplay("ListWorkflowRuns", listRuns) ?? null);
const evalSnippet = {
  ok: false,
  diagnostics: [{ code: 1, column: 2, line: 3, message: "m" }],
  logs: Array.from({ length: 42 }, (_, i) => `l${i}`),
  response: "resp",
  durationMs: 12,
};
check("evalSnippet", contracts.EvalWorkflowSnippetOutputSchema, evalSnippet);
show("eval snippet", wod.createWorkflowObservationDisplay("EvalWorkflowSnippet", evalSnippet) ?? null);
const saved = {
  workflows: [
    { name: "w", description: "d".repeat(2100), scope: "project", path: "/p/w.dwf.ts", args: { b: { type: "string" }, "10": { type: "string" }, a: { type: "string" }, "2": { type: "string" } } },
    { name: "v", description: "dv", scope: "global", path: "/u/v.dwf.ts" },
  ],
  invalid: [{ path: "/p/bad.dwf.ts", reason: "bad" }],
};
check("saved", contracts.ListSavedWorkflowsOutputSchema, saved);
show("saved list", wod.createWorkflowObservationDisplay("ListSavedWorkflows", saved) ?? null);
const models = {
  current: "a/b",
  models: Array.from({ length: 101 }, (_, i) => ({
    id: `p/m${i}`,
    providerId: "p",
    modelId: `m${i}`,
    ...(i === 0 ? { providerLabel: "L".repeat(2100), defaultReasoningLevel: "high", contextWindow: 1000, disabledReason: "off" } : {}),
    reasoningLevels: ["low", "high"],
  })),
};
check("models", contracts.ListModelsOutputSchema, models);
const modelsDisplay = wod.createWorkflowObservationDisplay("ListModels", models);
show("list models head", { ...modelsDisplay, models: modelsDisplay?.models.slice(0, 2) });
show("list models length", modelsDisplay?.models.length);
show("list models last", modelsDisplay?.models[99]);
const resume = { ok: true, status: "backgrounded", backgroundTaskId: "task-1", runId: "run-9", response: "resumed" };
check("resume", contracts.ResumeWorkflowRunOutputSchema, resume);
show("resume", wod.createWorkflowObservationDisplay("ResumeWorkflowRun", resume) ?? null);
show("unknown tool", wod.createWorkflowObservationDisplay("Read", resume) ?? null);
