// handlers/list-models.ts and model-reference.ts.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/list_models_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const lm = await import(`${C}/core/src/tool/handlers/list-models.ts`);
const mr = await import(`${C}/core/src/tool/handlers/model-reference.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const entries = [
  { providerId: "team", modelId: "GLM-5", providerLabel: "Team", reasoningLevels: ["low", "high"], defaultReasoningLevel: "high", contextWindow: 200000, current: true },
  { providerId: "personal", modelId: "glm-5", reasoningLevels: [], current: false },
  { providerId: "personal", modelId: "Flash", reasoningLevels: [], current: false },
  { providerId: "off", modelId: "Gone", reasoningLevels: [], current: false, disabledReason: "no API key" },
];
const e = lm.listModelsToolEntry;
show("noPort", await e.handler({}, {}));
const out = await e.handler({}, { modelCatalogPort: { listModels: () => entries } });
show("out", out);
show("fmt", e.formatModelContent(out));
show("fmt0", e.formatModelContent({ models: [] }));
show("fmtBad", e.formatModelContent({ nope: 1 }));
for (const text of ["glm-5", "GLM-5$LOW", "team/glm-5$max", "flash", "personal/flash", "gone", "nothing", "$high", "glm-5$"]) {
  const r = mr.resolveModelReference(text, entries);
  show(`r:${text}`, r.ok ? { canonical: r.canonical, selection: r.selection } : { reason: r.reason, message: r.message, n: r.candidates.length });
}
show("r:noCurrent", mr.resolveModelReference("glm-5", entries.map((x) => ({ ...x, current: false }))));
show("desc", mr.describeWorkflowSubagentModel("a/b"));
let thrown = "";
try { mr.parseWorkflowSubagentModel("nope"); } catch (err) { thrown = (err as Error).message; }
show("parseBad", thrown);
show("parseOk", mr.parseWorkflowSubagentModel("a/b$high"));
