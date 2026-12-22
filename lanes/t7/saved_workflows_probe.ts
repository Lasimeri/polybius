// ListSavedWorkflows / SaveWorkflow / EvalWorkflowSnippet / FillWorkflowHole of the original.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/saved_workflows_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = `${C}/core/src/tool/handlers`;
const out = (k: string, v: unknown) => console.log(`${k}\t${JSON.stringify(v)}`);

const lsw = (await import(`${H}/list-saved-workflows.ts`)).listSavedWorkflowsToolEntry;
out("lswModel", lsw.formatModelContent({
  workflows: [{
    name: "a\"b", description: "Does it.", whenToUse: "Often.",
    args: { n: { type: "number", required: true, default: 3, description: "how many" }, s: { type: "string" } },
    scope: "project", path: "p/a.ts",
  }],
  invalid: [{ path: "x<y.ts", reason: "bad <meta>" }],
}));
out("lswEmpty", lsw.formatModelContent({ workflows: [] }));
out("lswInvalid", lsw.formatModelContent({ workflows: 1 }));

const sw = (await import(`${H}/save-workflow.ts`)).saveWorkflowToolEntry;
const swBase = { name: "flow", description: "d", scope: "project" };
out("swValidateName", sw.validateInput({ ...swBase, name: "a b", script: "x" }));
out("swValidateSource", sw.validateInput(swBase));
out("swValidateSentinel", sw.validateInput({ ...swBase, script: "  /* zcode-workflow\n*/" }));
out("swValidateOk", sw.validateInput({ ...swBase, script: "x" }));

const ews = (await import(`${H}/eval-workflow-snippet.ts`)).evalWorkflowSnippetToolEntry;
const ctx = { toolCallId: "c", sessionId: "s", traceId: "t", spanId: "sp", turnId: "u", workingDirectory: "work" };
const pin = (o: any) => ({ ...o, durationMs: 0 });
out("ewsNoPort", pin(await ews.handler({ code: "x" }, ctx)));
for (const answer of [
  { kind: "diagnostics", diagnostics: [{ code: 2304, column: 3, line: 2, message: "Cannot find name 'y'." }] },
  { kind: "failed", error: { code: "E", message: "bad" }, logs: ["a"], logsTruncated: true },
  { kind: "completed", artifact: { n: 1 }, logs: [], logsTruncated: false },
]) {
  const port = { evalSnippet: async () => answer };
  out(`ews_${answer.kind}`, pin(await ews.handler({ code: "x" }, { ...ctx, dynamicWorkflowSnippetPort: port })));
}

const fwh = (await import(`${H}/fill-workflow-hole.ts`)).fillWorkflowHoleToolEntry;
const fwhInput = { run_id: "r1", hole_id: "h1", script: "return 1;", path: "work/fill.ts",
  hole: { name: "fix", type: "number", draft_path: "work/.zcode/workflow-drafts/flow.dwf.ts", line: 4, owned_by_this_session: true } };
for (const answer of [
  { ok: true, phasesAdded: ["a", "b"], scriptText: "x" },
  { ok: false, reason: "fill_ids_unstable", message: "ids moved." },
  { ok: false, reason: "compile_failed", message: "no.", diagnostics: [
    { line: 1, column: 2, message: "bad", code: 1, inFill: true },
    { line: 9, column: 1, message: "worse", code: 2, inFill: false }] },
]) {
  const port = { fillHole: async () => answer, getTask: async () => undefined };
  const o: any = await fwh.handler(fwhInput, { ...ctx, dynamicWorkflowRunPort: port });
  if (o.causalityGraph !== undefined) delete o.causalityGraph;
  out(`fwh_${answer.ok ? "ok" : answer.reason}`, o);
}
