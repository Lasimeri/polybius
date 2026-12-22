// Probe (lane t14, run 5): the ORIGINAL resolveFillWorkflowHoleInput with a run port whose
// getTask throws, and the same call with getTask resolving undefined. Prints
// label TAB "resolved" TAB JSON(result) or label TAB "rejected" TAB error class TAB message.
// Writes nothing (the body is inline, so no fill file is read or written).
// Run: HOME=$PWD/lanes/t14/scratch ./x js lanes/t14/fill_resolve_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { resolveFillWorkflowHoleInput } = await import(
  `${R}/core/src/tool/handlers/fill-workflow-hole-resolve.ts`
);
const scratch = `${process.cwd()}/lanes/t14/scratch`;
const input = { run_id: "r1", hole_id: "h1", script: "return 1;" };
const ports: Record<string, Record<string, unknown>> = {
  throws: {
    getTask: async () => {
      throw new Error("port down");
    },
  },
  unknown: { getTask: async () => undefined },
};
for (const [label, port] of Object.entries(ports)) {
  try {
    const result = await resolveFillWorkflowHoleInput(input, {
      workingDirectory: scratch,
      sessionId: "s",
      dynamicWorkflowRunPort: port,
    });
    console.log(`${label}\tresolved\t${JSON.stringify(result)}`);
  } catch (error) {
    console.log(`${label}\trejected\t${(error as Error).constructor.name}\t${(error as Error).message}`);
  }
}
