// handlers/resolve-workflow-question.ts against scripted fake ports.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/resolve_question_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const h = await import(`${C}/core/src/tool/handlers/resolve-workflow-question.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const e = h.resolveWorkflowQuestionToolEntry;
const input = { question_id: "dwfq-1", answer: "yes" };
show("noPort", await e.handler(input, {}));
show("noMethod", await e.handler(input, { dynamicWorkflowRunPort: {} }));
const port = (r: unknown) => ({ dynamicWorkflowRunPort: { resolveQuestion: async () => r } });
show("ok", await e.handler(input, port({ ok: true, qid: "dwfq-1" })));
for (const reason of ["unknown_question", "already_resolved", "run_not_in_flight"]) {
  show(reason, await e.handler(input, port({ ok: false, reason, message: `m-${reason}` })));
}
show("fmt", e.formatModelContent({ ok: true, qid: "q", response: "r" }));
show("fmtBad", e.formatModelContent({}));
