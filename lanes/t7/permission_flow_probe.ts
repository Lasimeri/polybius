// resolveToolPermission with the default PermissionService, a fake broker and recorded events:
// Read in build (allowed, no question), Write in plan (denied by the service), Write in build
// with the broker allowing / denying / modifying, and a pre-cancelled signal.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/permission_flow_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { resolveToolPermission } = await import(`${C}/core/src/tool/executor/permission-flow.ts`);
const { PermissionService } = await import(`${C}/core/src/permission/service.ts`);
const { writeToolEntry } = await import(`${C}/core/src/tool/handlers/write.ts`);
const { readToolEntry } = await import(`${C}/core/src/tool/handlers/read.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const trace = { traceId: "t", spanId: "p", turnId: "turn-9" };
const cases: [string, any, string, any, boolean][] = [
  ["read-build", readToolEntry, "build", null, false],
  ["write-plan", writeToolEntry, "plan", null, false],
  ["write-allow", writeToolEntry, "build", { decision: "allow" }, false],
  ["write-deny", writeToolEntry, "build", { decision: "deny", reason: "no" }, false],
  ["write-modify", writeToolEntry, "build", { decision: "modify", modifiedInput: { file_path: "/w/b.txt", content: "y" } }, false],
  ["write-cancelled", writeToolEntry, "build", { decision: "allow" }, true],
];
for (const [label, entry, mode, answer, cancelled] of cases) {
  const events: string[] = [];
  const deps: any = {
    sessionId: "s", runtimeScope: "main", permissionService: new PermissionService(),
    getWorkingDirectory: () => "/w", getWorkspaceRoot: () => "/w",
    emitEvent: async (event: any) => { events.push(event.type); },
    permissionBroker: { requestPermission: async () => answer },
  };
  const call = { id: "c1", name: entry.name, input: entry.name === "Read" ? { file_path: "/w/a.txt" } : { file_path: "/w/a.txt", content: "x" } };
  const controller = new AbortController();
  if (cancelled) controller.abort();
  const result = await resolveToolPermission(deps, call, entry, call.input, { additionalContexts: [] }, mode, trace, controller.signal);
  const summary = result.allowed
    ? { allowed: true, executionInput: result.executionInput, waitIsNumber: typeof result.permissionWaitMs === "number", inputAdjustments: result.inputAdjustments ?? null }
    : { allowed: false, type: result.result.error?.type, message: result.result.error?.message, code: result.result.error?.code, detail: result.result.error?.detail };
  show(label, { ...summary, events });
}
