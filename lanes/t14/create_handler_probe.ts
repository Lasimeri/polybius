// Probe (lane t14, run 5): runs the ORIGINAL CreateWorkflow handler and approval on the scripts
// of zc_dwf::ANALYZE_PROBE_ANSWERS / ANALYZE_PROBE_GRAPHS, with the `path` source (post-resolution
// form: path and script both present, so no draft file is written), working directory "work",
// and either no run port or a scripted fake port. Prints label TAB JSON(output) (key order kept).
// Run: HOME=$PWD/lanes/t14/scratch ./x js lanes/t14/create_handler_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createWorkflowToolEntry } = await import(`${R}/core/src/tool/handlers/create-workflow.ts`);
const scripts: Record<string, string> = {
  typeError: 'const x: number = "s";\n',
  unboundModel: 'const fast = model("fast");\nawait agent("hello", { model: fast });\n',
  phases:
    'phase("plan");\nconst a = agent("planner");\nconst p = await a.ask("make a plan");\nphase("build");\nconst b = agent("builder");\nconst r = await b.ask(`build ${p}`);\nconst d = await hole<string>("decide", `pick ${r}`);\nreturn d;\n',
};
const submitted: unknown[] = [];
const port = {
  submit: async (request: unknown) => {
    submitted.push(request);
    return { runId: "run-1" };
  },
  defaultConcurrency: () => 4,
  getTask: async () => undefined,
};
const context = (withPort: boolean) => ({
  workingDirectory: "work",
  sessionId: "session",
  toolCallId: "call",
  abortSignal: new AbortController().signal,
  ...(withPort ? { dynamicWorkflowRunPort: port } : {}),
});
for (const [label, script] of Object.entries(scripts)) {
  const input = { path: "work/flow.ts", script };
  for (const withPort of [false, true]) {
    try {
      const output = await createWorkflowToolEntry.handler(input, context(withPort));
      console.log(`${label}${withPort ? "Port" : ""}\t${JSON.stringify(output)}`);
    } catch (error) {
      console.log(`${label}${withPort ? "Port" : ""}\tthrew\t${(error as Error).message}`);
    }
  }
  console.log(`${label}Approval\t${JSON.stringify(createWorkflowToolEntry.prepareApproval(input))}`);
}
console.log(`submitted\t${JSON.stringify(submitted)}`);
