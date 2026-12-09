// One tool call end to end through createToolExecutor(..).execute: events (type and payload,
// ids and times masked) in order, and the result.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/execute_e2e_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createToolExecutor } = await import(`${C}/core/src/tool/executor/impl.ts`);
const { ToolRegistryImpl } = await import(`${C}/core/src/tool/registry.ts`);
const { PermissionService } = await import(`${C}/core/src/permission/service.ts`);
const { z } = await import("zod");

const entry = {
  capability: "Echo the text",
  metadata: {
    name: "Echo", description: "Echo", readOnly: true, concurrentSafe: true, destructive: false,
    sideEffectScope: "none", riskLevel: "low", needsApproval: false,
  },
  inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"], additionalProperties: false },
  runtimeInputSchema: z.object({ text: z.string() }).strict(),
  outputSchema: {},
  runtimeOutputSchema: z.unknown(),
  permission: {
    permission: "echo", reason: "Echo", riskLevel: "low", sideEffectScope: "none", needsApproval: false,
    patternSources: ["toolName"], alwaysAllowPatternSources: ["toolName"], denyPriority: "beforeAsk",
  },
  timeout: { kind: "none" },
  cancellation: { supported: true, cleanup: "none", userVisibleMessage: "Tool call cancelled" },
  resultBudget: { maxInlineBytes: 100000, maxModelBytes: 100000, strategy: "truncate", preview: { maxBytes: 100000, direction: "head" } },
  trace: { required: true, propagateToAdapters: false, recordInput: "summary", recordOutput: "summary" },
  handler: async (input: { text: string }) => ({ echo: input.text }),
};
const registry = new ToolRegistryImpl();
registry.register(entry, { silentDuplicateWarning: true });
const events: unknown[] = [];
const executor = createToolExecutor({
  registry, permissionService: new PermissionService(), sessionId: "s", turnId: "t",
  workingDirectory: "/w", mode: "build",
  emitEvent: async (event: any) => {
    const payload = { ...event.payload };
    delete payload.startedAt;
    if (payload.duration !== undefined) payload.duration = "masked";
    events.push({ type: event.type, turnId: event.turnId, payload });
  },
});
const result = await executor.execute({ id: "c1", name: "Echo", input: { text: "hi" } });
for (const event of events) console.log(`event\t${JSON.stringify(event)}`);
const { startedAt, completedAt, durationMs, performance, ...rest } = result as any;
console.log(`result\t${JSON.stringify(rest)}`);
console.log(`perfkeys\t${JSON.stringify(Object.keys(performance ?? {}))}`);
const missing = await executor.execute({ id: "c2", name: "Nope", input: {} });
console.log(`missing\t${JSON.stringify({ success: missing.success, error: missing.error, modelContent: missing.modelContent })}`);
for (const event of events.slice(2)) console.log(`event2\t${JSON.stringify(event)}`);
