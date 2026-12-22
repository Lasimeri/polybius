// The workflow run tools of the original: handler outputs and model content.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/workflow_runs_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = `${C}/core/src/tool/handlers`;
const lwr = await import(`${H}/list-workflow-runs.ts`);
const out = (k: string, v: unknown) => console.log(`${k}\t${JSON.stringify(v)}`);

const runs = [
  { runId: "r1", label: "Build  the\nthing", labelSource: "name", status: "stopped", stopReason: "user",
    resumedFrom: "r0", ownedByThisSession: true, possiblyInterrupted: true,
    createdAt: 1700000000000, updatedAt: 1700000123456, spentTokens: 1234 },
  { runId: "r2", label: "a<b>&\"c\"", labelSource: "script", status: "running", supersededBy: "r3",
    ownedByThisSession: false, possiblyInterrupted: false,
    createdAt: 1, updatedAt: 2, spentTokens: 0 },
];
let seen: unknown = null;
const port = { listRuns: async (q: unknown) => { seen = q; return { runs, truncated: true }; } };
const base = { toolCallId: "c", sessionId: "s", traceId: "t", spanId: "sp", turnId: "u", workingDirectory: "work" };
const e = lwr.listWorkflowRunsToolEntry;
const o1 = await e.handler({ limit: 99, statuses: ["running"] }, { ...base, dynamicWorkflowRunPort: port });
out("lwrQuery", seen);
out("lwrOutput", o1);
out("lwrModel", e.formatModelContent(o1));
out("lwrEmpty", e.formatModelContent({ runs: [] }));
out("lwrInvalid", e.formatModelContent({ runs: 1 }));
out("lwrNoPort", await e.handler({}, base));
out("lwrNoMethod", await e.handler({}, { ...base, dynamicWorkflowRunPort: {} }));

// ResumeWorkflowRun.
const rwr = (await import(`${H}/resume-workflow-run.ts`)).resumeWorkflowRunToolEntry;
for (const answer of [{ ok: true, runId: "r1" }, { ok: false, reason: "not_found" },
  { ok: false, reason: "compile_failed", message: "d" }, { ok: false, reason: "superseded" }]) {
  const o = await rwr.handler({ run_id: "r1" }, { ...base, dynamicWorkflowRunPort: { resume: async () => answer } });
  out(`rwr_${answer.ok ? "ok" : answer.reason}`, o);
}

// GetWorkflowRun, generatedAt pinned.
const gwr = (await import(`${H}/get-workflow-run.ts`)).getWorkflowRunToolEntry;
const detail = {
  runId: "r1", label: "Build", labelSource: "name", status: "stopped",
  stopReason: "provider", ownedByThisSession: false, possiblyInterrupted: false,
  createdAt: 1000, updatedAt: 61000,
  usage: { spentTokens: 1234567, nodesObserved: 4, nodesRunning: 0, nodesCompleted: 2, nodesFailed: 1 },
  maxConcurrency: 3,
  actors: [{ siteId: "s1", ordinal: 0, name: "writer" }],
  logTail: [{ sequence: 1, message: "hello <x>", at: 2000 }],
  phases: [{ name: "draft", state: "done", rounds: 1, nodesSettled: 2, nodesRunning: 0, enteredAt: 1000, exitedAt: 31000 }],
  subagents: [
    { siteId: "s1", ordinal: 0, name: "writer", state: "done", stepsSettled: 2, stepsFailed: 1, tokens: 1500 },
    { siteId: "s2", ordinal: 1, state: "unfinished", stepsSettled: 0, stepsFailed: 0, tokens: 0,
      currentAsk: { siteId: "s2", ordinal: 1, actorSeq: 2, instructionsHead: "do the thing" } },
  ],
  health: { consecutiveFailures: 1, cachedSteps: 0, leftoverRunning: 0, pendingQuestionsKnown: false },
  result: { a: 1 },
  error: { code: "boom", message: "it <broke>" },
  holes: [{ siteId: "h1", ordinal: 0, name: "fix", type: "string", state: "waiting", since: 40000, line: 3 }],
};
const realNow = Date.now;
Date.now = () => 100000;
const g = await gwr.handler({ run_id: "r1" }, { ...base, dynamicWorkflowRunPort: { getRunDetail: async () => detail } });
Date.now = realNow;
out("gwrOutput", g);
out("gwrModel", gwr.formatModelContent(g));
out("gwrMissing", await gwr.handler({ run_id: "r9" }, { ...base, dynamicWorkflowRunPort: { getRunDetail: async () => undefined } }));
