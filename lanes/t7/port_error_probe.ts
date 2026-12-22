// A failed port call inside submit_result: what the handler lets escape, and what
// createToolExecutor(..).execute turns it into.
// Run from lanes/t7/scratch: HOME=$PWD ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/port_error_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const sr = await import(`${C}/core/src/tool/handlers/submit-result.ts`);
const { createToolExecutor } = await import(`${C}/core/src/tool/executor/impl.ts`);
const { ToolRegistryImpl } = await import(`${C}/core/src/tool/registry.ts`);
const { PermissionService } = await import(`${C}/core/src/permission/service.ts`);

const port = { respond: async () => { throw new Error("port down"); } };
const base = { toolCallId: "c", sessionId: "s", traceId: "t", spanId: "sp", turnId: "u", workflowSubmitPort: port };
try {
  await sr.submitResultToolEntry.handler({ result: 1 }, base);
  console.log("handler\tresolved");
} catch (e: any) {
  console.log(`handler\t${JSON.stringify({ isError: e instanceof Error, name: e?.name, message: e?.message, type: e?.type ?? null, keys: Object.keys(e ?? {}) })}`);
}

const registry = new ToolRegistryImpl();
registry.register(sr.submitResultToolEntry, { silentDuplicateWarning: true });
const executor = createToolExecutor({
  registry, permissionService: new PermissionService(), sessionId: "s", turnId: "t",
  workingDirectory: "/w", mode: "build", workflowSubmitPort: port,
  emitEvent: async () => {},
});
const result: any = await executor.execute({ id: "c1", name: "submit_result", input: { result: 1 } });
console.log(`executor\t${JSON.stringify({ success: result.success, error: result.error, modelContent: result.modelContent, output: result.output ?? null })}`);
