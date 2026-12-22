// Probe (lane t14, runs 2 and 3): runs the ORIGINAL analyzeWorkflowScript on the scripts the Rust
// tests use and prints one line per script: label TAB JSON of the AnalyzeResult.
// Run from lanes/t14/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t14/analyze_probe.ts [label]
const D = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/dynamic-workflow/src";
const { analyzeWorkflowScript } = await import(`${D}/analysis/analyze.ts`);
const scripts: Record<string, string> = {
  bad: 'const x: number = "s";\n',
  models: 'const fast = model("fast");\nawait agent("hello", { model: fast });\n',
  phases:
    'phase("plan");\nconst a = agent("planner");\nconst p = await a.ask("make a plan");\nphase("build");\nconst b = agent("builder");\nconst r = await b.ask(`build ${p}`);\nconst d = await hole<string>("decide", `pick ${r}`);\nreturn d;\n',
  fanout:
    'phase("split");\nconst parts = await files.glob("*.ts");\nphase("work");\nconst outs = await Promise.all(parts.map((f) => agent().ask(`review ${f}`)));\nreturn outs.join("\\n");\n',
};
const only = process.argv[2];
for (const [label, text] of Object.entries(scripts)) {
  if (only !== undefined && only !== label) continue;
  console.log(`${label}\t${JSON.stringify(analyzeWorkflowScript(text))}`);
}
