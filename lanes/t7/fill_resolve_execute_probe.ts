// FillWorkflowHole through createToolExecutor(..).execute when the run port's getTask throws
// new Error("port down") during resolveInput: does execute resolve or reject, with what, and
// which session events were emitted before. Writes nothing (the body is inline).
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/fill_resolve_execute_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const fwh = await import(`${C}/core/src/tool/handlers/fill-workflow-hole.ts`);
const { createToolExecutor } = await import(`${C}/core/src/tool/executor/impl.ts`);
const { ToolRegistryImpl } = await import(`${C}/core/src/tool/registry.ts`);
const { PermissionService } = await import(`${C}/core/src/permission/service.ts`);

const port = {
  getTask: async () => {
    throw new Error("port down");
  },
};
const registry = new ToolRegistryImpl();
registry.register(fwh.fillWorkflowHoleToolEntry, { silentDuplicateWarning: true });
const events: string[] = [];
const executor = createToolExecutor({
  registry, permissionService: new PermissionService(), sessionId: "s", turnId: "t",
  workingDirectory: process.cwd(), mode: "build", dynamicWorkflowRunPort: port,
  emitEvent: async (event: any) => { events.push(event.type); },
});
try {
  const result: any = await executor.execute({
    id: "c1", name: fwh.fillWorkflowHoleToolEntry.metadata.name,
    input: { run_id: "r1", hole_id: "h1", script: "return 1;" },
  });
  console.log(`execute\tresolved\t${JSON.stringify({ success: result.success, error: result.error })}`);
} catch (error) {
  const e = error as Error;
  console.log(`execute\trejected\t${JSON.stringify({ isError: e instanceof Error, name: e.name, message: e.message, keys: Object.keys(e) })}`);
}
console.log(`events\t${JSON.stringify(events)}`);
