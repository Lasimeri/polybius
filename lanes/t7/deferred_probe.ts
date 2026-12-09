// tool/deferred-call.ts resolveDeferredToolCall and handlers/deferred-tool-call.ts entry.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/deferred_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const dc = await import(`${C}/core/src/tool/deferred-call.ts`);
const h = await import(`${C}/core/src/tool/handlers/deferred-tool-call.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const e = h.deferredToolCallEntry;
show("entry", {
  name: e.metadata.name,
  readOnly: e.metadata.readOnly,
  concurrentSafe: e.metadata.concurrentSafe,
  needsApproval: e.metadata.needsApproval,
  permission: e.permission.permission,
  maxInlineBytes: e.resultBudget.maxInlineBytes,
  inputSchema: e.inputSchema,
});
let thrown = "";
try { await e.handler({}, {}); } catch (err) { thrown = (err as Error).message; }
show("handler", thrown);

const registry = { get: (name: string) => (name === "Later" || name === "Resident" || name === "ToolSearch" ? { metadata: { name } } : undefined) };
const search = (mode: string, enabled = true) => ({
  enabled, mode, discovered: new Set<string>(),
  catalog: [
    { name: "DeferredToolCall", deferred: false },
    { name: "Later", deferred: true },
    { name: "Resident", deferred: false },
    { name: "ToolSearch", deferred: false },
  ],
});
const cases: [string, unknown, unknown][] = [
  ["plain", { id: "c1", name: "Read", input: { a: 1 } }, search("local")],
  ["nosearch", { id: "c2", name: "DeferredToolCall", input: { name: "Later", input: {} } }, undefined],
  ["remote", { id: "c3", name: "DeferredToolCall", input: { name: "Later", input: {} } }, search("remote")],
  ["badinput", { id: "c4", name: "DeferredToolCall", input: { name: 3 } }, search("local")],
  ["missing", { id: "c5", name: "DeferredToolCall", input: { name: "Nope", input: {} } }, search("local")],
  ["resident", { id: "c6", name: "DeferredToolCall", input: { name: "Resident", input: {} } }, search("local")],
  ["toolsearch", { id: "c7", name: "DeferredToolCall", input: { name: "ToolSearch", input: {} } }, search("local")],
  ["ok", { id: "c8", name: "DeferredToolCall", input: { name: "Later", input: { x: [1, "y"] } } }, search("local")],
];
for (const [label, call, s] of cases) {
  const r = dc.resolveDeferredToolCall(call, s, registry);
  show(label, {
    call: r.call,
    error: r.error ? { type: r.error.type, message: r.error.message, recoverable: r.error.recoverable } : null,
  });
}
