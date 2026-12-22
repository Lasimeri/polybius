// Probe (lane t14, run 3): runs the ORIGINAL analyzeWorkflowScript then boundCausalityGraph on the
// scripts of zc_dwf::index::ANALYZE_PROBE_GRAPHS and prints label TAB JSON of the bounded graph.
// Writes nothing. Run from lanes/t14/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t14/graph_bounds_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { analyzeWorkflowScript } = await import(`${R}/dynamic-workflow/src/analysis/analyze.ts`);
const { boundCausalityGraph } = await import(`${R}/core/src/tool/handlers/create-workflow-graph-bounds.ts`);
const scripts: Record<string, string> = {
  phases:
    'phase("plan");\nconst a = agent("planner");\nconst p = await a.ask("make a plan");\nphase("build");\nconst b = agent("builder");\nconst r = await b.ask(`build ${p}`);\nconst d = await hole<string>("decide", `pick ${r}`);\nreturn d;\n',
  fanout:
    'phase("split");\nconst parts = await files.glob("*.ts");\nphase("work");\nconst outs = await Promise.all(parts.map((f) => agent().ask(`review ${f}`)));\nreturn outs.join("\\n");\n',
};
for (const [label, text] of Object.entries(scripts)) {
  const a = analyzeWorkflowScript(text);
  console.log(`${label}\t${JSON.stringify(boundCausalityGraph(a.causality, a.flow, a.handoff))}`);
}
