// Probe (lane t14, run 5): runs the ORIGINAL AmendWorkflow handler (path source, cwd "work", no
// run port, so nothing is written) and the original retune functions with a scripted port.
// Prints label TAB JSON (key order kept). Writes nothing.
// Run: HOME=$PWD/lanes/t14/scratch ./x js lanes/t14/amend_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = `${R}/core/src/tool/handlers`;
const { amendWorkflowToolEntry } = await import(`${H}/amend-workflow.ts`);
const retune = await import(`${H}/amend-workflow-retune.ts`);
const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const context = (port?: unknown) => ({
  workingDirectory: "work",
  sessionId: "session",
  toolCallId: "call",
  abortSignal: new AbortController().signal,
  ...(port === undefined ? {} : { dynamicWorkflowRunPort: port }),
});
const typeError = 'const x: number = "s";\n';
show("amendTypeError", await amendWorkflowToolEntry.handler({ run_id: "r", path: "work/flow.ts", script: typeError }, context()));
show("amendTypeErrorApproval", amendWorkflowToolEntry.prepareApproval({ run_id: "r", path: "work/flow.ts", script: typeError }));
show("unchanged44", retune.retuneUnchangedFailure("r", 4, 4));
show("unchanged1x4", retune.retuneUnchangedFailure("r", 1, 4));
show("unchangedNull4", retune.retuneUnchangedFailure("r", null, 4));
show("settled", retune.runSettledFailure("r"));
show("notRetunable", retune.notRetunableFailure("r"));
const create = await import(`${H}/create-workflow.ts`);
show("limitAbsent4", create.describeWorkflowConcurrencyLimit(undefined, 4));
show("limit1Absent", create.describeWorkflowConcurrencyLimit(1, undefined));
show("limit44", create.describeWorkflowConcurrencyLimit(4, 4));
const source = await import(`${H}/amend-workflow-source.ts`);
show("maxNull3", source.resolveAmendMaxConcurrency(null, 3));
show("maxAbsent3", source.resolveAmendMaxConcurrency(undefined, 3));
show("max04", source.resolveAmendMaxConcurrency(0.4, undefined));
show("maxAbsentAbsent", source.resolveAmendMaxConcurrency(undefined, undefined));
show("validateBoth", source.validateAmendWorkflowSource({ run_id: "r", script: "x", path: "p" }));
show("validateOne", source.validateAmendWorkflowSource({ run_id: "r", script: "x" }));
const answers: Record<string, unknown> = {
  ok2: { ok: true, maxConcurrency: 2, previous: 4, defaultConcurrency: 4 },
  okDefault: { ok: true, maxConcurrency: null, previous: 2, defaultConcurrency: 4 },
  unchanged: { ok: false, reason: "unchanged", current: 3 },
  notLive: { ok: false, reason: "not_live" },
};
for (const [label, answer] of Object.entries(answers)) {
  const port = { retuneConcurrency: async () => answer, defaultConcurrency: () => 4 };
  const max = label === "okDefault" ? null : 2;
  show(`retune_${label}`, await retune.runConcurrencyRetune({ run_id: "r", max_concurrency: max }, context(port)));
}
