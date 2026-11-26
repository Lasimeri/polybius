// Prints what the original answers for the approval of a tool call on the TUI: the permission
// decision of the default (build) mode for the screen's tools, the broker request the executor
// builds from it, the approval panel's rows, the keys, the results of the three decisions, the
// status texts, and the text the model reads after a denial. Pinned in zc-tui app_approval.rs,
// app_approval_panel.rs, app_permission.rs and polybius chat_approval.rs / chat_tools.rs.
// Run: ./x js lanes/t3/approval_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const approval = await import(`${P}/tui/src/app-approval.ts`);
const panel = await import(`${P}/tui/src/app-approval-panel.tsx`);
const permission = await import(`${P}/tui/src/app-permission.ts`);
const { palette } = await import(`${P}/tui/src/app-model.ts`);
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const { buildDefaultPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-suggestions.ts`);
const { createPermissionErrorResult, createErrorResult } = await import(`${P}/core/src/tool/executor/errors.ts`);
const { stringifyToolResultOutput } = await import(`${P}/core/src/runtime/helpers/tool-result.ts`);
const { createCoreError, CoreErrorType } = await import(`${P}/contracts/src/index.ts`);
const { readToolEntry } = await import(`${P}/core/src/tool/handlers/read.ts`);
const { writeToolEntry } = await import(`${P}/core/src/tool/handlers/write.ts`);
const { editToolEntry } = await import(`${P}/core/src/tool/handlers/edit.ts`);
const { bashToolEntry } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const { todoWriteToolEntry, todoReadToolEntry } = await import(`${P}/core/src/tool/handlers/todo.ts`);
const { webFetchToolEntry } = await import(`${P}/core/src/tool/handlers/webfetch.ts`);

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value));

// 1. The default mode's decision for each tool (no project rules), as the executor asks it.
const service = new PermissionService();
const context = { workingDirectory: "/w", workspaceRoot: "/w" };
const calls: [string, any, unknown][] = [
  ["Read", readToolEntry, { file_path: "/w/a.txt" }],
  ["Write", writeToolEntry, { file_path: "/w/a.txt", content: "x" }],
  ["Edit", editToolEntry, { file_path: "/w/a.txt", old_string: "x", new_string: "y" }],
  ["Bash", bashToolEntry, { command: "make test", description: "Run the tests" }],
  ["Bash", bashToolEntry, { command: "ls -la" }],
  ["TodoWrite", todoWriteToolEntry, { todos: [] }],
  ["TodoRead", todoReadToolEntry, {}],
  ["WebFetch", webFetchToolEntry, { url: "https://example.com/x", prompt: "p" }],
];
for (const [name, entry, input] of calls) {
  const capability = resolveRuntimePermissionCapability(entry, input, context);
  const decision = service.checkPermission(
    { toolName: name, input, riskLevel: entry.metadata.riskLevel, mode: "build", workingDirectory: "/w" },
    capability,
    null,
  );
  out(`decision ${name} ${JSON.stringify(input)}`, decision);
  out(`suggested ${name}`, buildDefaultPermissionUpdates(name, input, entry.permissionCapabilityGroup));
}

for (const input of [{ command: "   ", path: "/p" }, "raw", "  ", 5]) {
  out(`suggested edge ${JSON.stringify(input)}`, buildDefaultPermissionUpdates("Mystery", input));
}

// 2. Project rules after "Always allow in this project".
const rules = (toolName: string, ruleContent?: string) => ({
  version: 1,
  allow: [{ toolName, ...(ruleContent ? { ruleContent } : {}) }],
});
const ruleRows: [string, any, unknown, any][] = [
  ["Write", writeToolEntry, { file_path: "/w/a.txt", content: "x" }, rules("Write", "/w/a.txt")],
  ["Write", writeToolEntry, { file_path: "/w/b.txt", content: "x" }, rules("Write", "/w/a.txt")],
  ["Write", writeToolEntry, { file_path: "/w/a.txt", content: "x" }, rules("Edit", "/w/a.txt")],
  ["Edit", editToolEntry, { file_path: "/w/a.txt", old_string: "x", new_string: "y" }, rules("Write", "/w/a.txt")],
  ["Bash", bashToolEntry, { command: "make test" }, rules("Bash", "make test")],
  ["Bash", bashToolEntry, { command: "make test -j" }, rules("Bash", "make test")],
  ["Bash", bashToolEntry, { command: "make test -j" }, rules("Bash", "make:*")],
  ["Bash", bashToolEntry, { command: "make\ttest" }, rules("Bash", "make:*")],
  ["Bash", bashToolEntry, { command: "makefoo" }, rules("Bash", "make:*")],
  ["Bash", bashToolEntry, { command: "git push origin main" }, rules("Bash", "git push*")],
  ["Bash", bashToolEntry, { command: "anything" }, rules("Bash")],
];
for (const [name, entry, input, ruleset] of ruleRows) {
  const capability = resolveRuntimePermissionCapability(entry, input, context);
  const decision = service.checkPermission(
    { toolName: name, input, riskLevel: entry.metadata.riskLevel, mode: "build", workingDirectory: "/w" },
    capability,
    ruleset,
  );
  out(`rule ${name} ${JSON.stringify(input)} ${JSON.stringify(ruleset.allow)}`, [decision.decision, decision.ruleId, decision.reason]);
}

// 3. The panel helpers.
const request = (toolName: string, input: unknown, extra: Record<string, unknown> = {}) => ({
  input,
  mode: "build",
  requestId: "perm_1",
  requestedAt: new Date(0),
  reason: "Tool has side effects and requires approval",
  riskLevel: "medium",
  ruleId: "mode.build.sideEffect",
  sessionId: "s",
  sideEffectScope: "workspace",
  suggestedPermissionUpdates: buildDefaultPermissionUpdates(toolName, input),
  toolCallId: "call_1",
  toolName,
  traceId: "t",
  turnId: "u",
  ...extra,
});
const requests: [string, any][] = [
  ["write", request("Write", { file_path: "/w/a.txt", content: "x" })],
  ["bash", request("Bash", { command: "make test", description: "Run the tests" })],
  ["bash-prefix", request("Bash", { command: "git status" }, { suggestedPermissionUpdates: [{ type: "addRules", behavior: "allow", rules: [{ toolName: "Bash", ruleContent: "git status:*" }, { toolName: "Bash", ruleContent: "  " }, { toolName: "Read", ruleContent: "/x" }] }] })],
  ["once", request("Bash", { command: "rm -rf build" }, { approvalMode: "user-once", suggestedPermissionUpdates: [] })],
  ["string-input", request("Mystery", "raw text input")],
  ["no-suggestion", request("Mystery", { other: 1 }, { suggestedPermissionUpdates: undefined })],
  ["cua", request("mcp__computer_use__click", { x: 1 }, { suggestedPermissionUpdates: [{ type: "addRules", behavior: "allow", rules: [{ toolName: "zcode:permission-capability:official_cua" }] }] })],
];
const colorName = (fg: string) =>
  (["warning", "muted", "accent", "text"] as const).find((name) => palette[name] === fg) ?? fg;
for (const [label, req] of requests) {
  out(`decisions ${label}`, approval.decisionsForApproval(req));
  out(`labels ${label}`, approval.decisionsForApproval(req).map((d: string) => approval.approvalDecisionLabel(d, req)));
  out(`description ${label}`, approval.approvalRequestDescription(req));
  out(`preview ${label}`, approval.previewPermissionInput(req.input));
  out(`scopes ${label}`, approval.approvalPermissionScopes(req));
  out(`cua ${label}`, approval.isOfficialCuaProjectApproval(req));
  for (const decision of ["allow_once", "allow_project", "deny"]) {
    const { resolvedAt, ...result } = approval.createApprovalResult(req, decision);
    out(`result ${label} ${decision}`, result);
  }
  for (const width of [undefined, 40, 3]) {
    for (const selected of ["deny", "allow_once"]) {
      const element = panel.ApprovalPanel({ approval: { request: req, selectedDecision: selected }, contentWidth: width });
      const rows = (element.props.children as any[]).map((child: any) => [
        child.key,
        colorName(child.props.style.fg),
        child.props.style.height,
        child.props.children,
      ]);
      out(`panel ${label} width=${width} selected=${selected}`, {
        title: element.props.title,
        height: element.props.style.height,
        border: colorName(element.props.style.borderColor),
        rows,
      });
    }
  }
}
const longReq = request("Bash", { command: "x".repeat(130), description: "a description that is long enough to wrap over more than one row of forty cells" });
const longEl = panel.ApprovalPanel({ approval: { request: longReq, selectedDecision: "deny" }, contentWidth: 40 });
out("panel long", { height: longEl.props.style.height, rows: (longEl.props.children as any[]).map((c: any) => [c.props.style.height, c.props.children]) });

// 4. The keys: the queue after each key, the status texts, the results handed to resolve.
const keyRun = (req: any, keys: string[]) => {
  let queue: any[] = [];
  const statuses: string[] = [];
  const results: unknown[] = [];
  const prompt = { cleanup: () => {}, reject: () => {}, request: req, resolve: (r: any) => { const { resolvedAt, ...rest } = r; results.push(rest); }, selectedDecision: "deny" };
  queue = [prompt];
  const trace: unknown[] = [];
  for (const name of keys) {
    const first = queue[0];
    if (!first) break;
    approval.handleApprovalKey({ name } as any, first, (update: any) => { queue = typeof update === "function" ? update(queue) : update; }, (s: string) => statuses.push(s));
    trace.push([name, queue[0]?.selectedDecision ?? null]);
  }
  return { trace, statuses, results };
};
out("keys write up-up-up-enter", keyRun(requests[0][1], ["up", "up", "up", "return"]));
out("keys write down-enter", keyRun(requests[0][1], ["down", "return"]));
out("keys write up-enter", keyRun(requests[0][1], ["up", "return"]));
out("keys write escape", keyRun(requests[0][1], ["up", "up", "escape"]));
out("keys write other keys", keyRun(requests[0][1], ["a", "tab", "left", "space"]));
out("keys once up-up-enter", keyRun(requests[3][1], ["up", "up", "return"]));
out("keys once down", keyRun(requests[3][1], ["up", "down", "down"]));

// 5. The requester: statuses, the workflow bypass, cancellation.
{
  let queue: any[] = [];
  const statuses: string[] = [];
  const requester = permission.createTuiPermissionRequester({
    setApprovalQueue: (update: any) => { queue = typeof update === "function" ? update(queue) : update; },
    setStatus: (s: string) => statuses.push(s),
  });
  const pending = requester(requests[0][1]);
  out("requester queued", { length: queue.length, selected: queue[0].selectedDecision, statuses });
  queue[0].resolve(approval.createApprovalResult(requests[0][1], "allow_once"));
  const { resolvedAt, ...answer } = await pending;
  out("requester answer", answer);
  const bypass = await requester(request("CreateWorkflow", { name: "x" }));
  out("requester bypass CreateWorkflow", { ...bypass, resolvedAt: undefined, queued: queue.length });
  const bypass2 = await requester(request("AmendWorkflow", { name: "x" }));
  out("requester bypass AmendWorkflow", { ...bypass2, resolvedAt: undefined });
  const controller = new AbortController();
  const cancelled = requester(requests[1][1], { signal: controller.signal });
  out("requester before abort", { length: queue.length });
  controller.abort();
  try { await cancelled; } catch (error) { out("requester abort", { message: (error as Error).message, length: queue.length }); }
  const aborted = new AbortController();
  aborted.abort();
  try { await requester(requests[1][1], { signal: aborted.signal }); } catch (error) { out("requester pre-aborted", { message: (error as Error).message, length: queue.length }); }
  out("requester statuses", statuses);
}

// 6. What the model reads after a denial and after a cancelled request.
const toolCall = { id: "call_1", name: "Write", input: {} };
for (const reason of ["Denied in TUI", undefined]) {
  const result = createPermissionErrorResult(toolCall, reason, { mode: "build" });
  out(`model text deny ${reason}`, [stringifyToolResultOutput(result), result.error.type, result.modelContent ?? null]);
}
const cancelledResult = createErrorResult(toolCall, createCoreError(CoreErrorType.ToolCancelled, "Permission request cancelled", { recoverable: true }));
out("model text cancelled", [stringifyToolResultOutput(cancelledResult), cancelledResult.error.type]);
