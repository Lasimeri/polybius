// What the original's hook-flow answers: applyPreToolPermissionDecision,
// formatHookAdditionalContexts, runPermissionRequestHooks over a fake runner (and the input it
// hands the runner, timestamp masked), the failure hook's error fields, no-runner results.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/hook_flow_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = await import(`${C}/core/src/tool/executor/hook-flow.ts`);
const { createCoreError, CoreErrorType } = await import(`${C}/contracts/src/index.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const decision = (d: string, extra: object = {}) => ({
  allowed: d === "allow", decision: d, escalated: d === "ask", mode: "build", reason: "r", riskLevel: "medium", ruleId: "x", ...extra,
});
for (const [label, d, hook] of [
  ["deny", decision("deny"), { permissionBehavior: "allow" }],
  ["ask+allow", decision("ask"), { permissionBehavior: "allow" }],
  ["ask+allow reason", decision("ask"), { permissionBehavior: "allow", hookPermissionDecisionReason: "because" }],
  ["alwaysAsk+allow", decision("ask", { alwaysAsk: true }), { permissionBehavior: "allow" }],
  ["allow+ask", decision("allow"), { permissionBehavior: "ask" }],
  ["allow+none", decision("allow"), {}],
] as const) {
  show(`apply ${label}`, H.applyPreToolPermissionDecision(d, { additionalContexts: [], ...hook }, "plan"));
}
show("format", H.formatHookAdditionalContexts(["a", "b\nc"]));
show("format empty", H.formatHookAdditionalContexts([]));

let seen: unknown[] = [];
const runner = (result: object) => ({
  run: async (input: any, options: any) => {
    seen.push([{ ...input, timestamp: "T" }, { matchValue: options.matchValue, matchValues: options.matchValues }]);
    return { additionalContexts: [], ...result };
  },
});
const deps = (result: object): any => ({
  hookRunner: runner(result), getWorkingDirectory: () => "/w", sessionId: "s", turnId: "t0", getMode: () => "build",
});
const call = { id: "c1", name: "Bash", input: {} };
const trace = { traceId: "tr", spanId: "sp" };
for (const [label, result] of [
  ["none", {}],
  ["prevent", { preventContinuation: true, stopReason: "stop" }],
  ["prevent noreason", { preventContinuation: true }],
  ["behavior deny", { permissionBehavior: "deny" }],
  ["behavior allow", { permissionBehavior: "allow" }],
  ["behavior ask", { permissionBehavior: "ask" }],
  ["decision deny", { permissionRequestResult: { behavior: "deny", message: "no" } }],
  ["decision deny nomsg", { permissionRequestResult: { behavior: "deny" } }],
  ["decision allow", { permissionRequestResult: { behavior: "allow", updatedPermissions: [{ type: "addRules", behavior: "allow", rules: [{ toolName: "Bash" }] }] } }],
  ["decision modify", { permissionRequestResult: { behavior: "allow", updatedInput: { a: 1 } } }],
] as const) {
  show(`request ${label}`, await H.runPermissionRequestHooks(deps(result), call, { x: 1 }, "req1", decision("ask", { reason: undefined, sideEffectScope: "workspace" }), "plan", trace));
}
show("request input", seen[0]);
seen = [];
await H.runPreToolUseHooks(deps({}), call, { x: 1 }, { metadata: { riskLevel: "high", sideEffectScope: "none" } }, "plan", { ...trace, turnId: "t9" });
show("pre input", seen[0]);
seen = [];
await H.runPostToolUseHooks(deps({}), call, { x: 1 }, { out: "o" }, "/a/p", trace);
show("post input", seen[0]);
seen = [];
await H.runPostToolUseFailureHooks(deps({}), call, { x: 1 }, createCoreError(CoreErrorType.ToolCancelled, "cancelled"), trace);
await H.runPostToolUseFailureHooks(deps({}), call, { x: 1 }, new Error("plain"), trace);
show("failure core", seen[0]);
show("failure plain", seen[1]);
show("no runner pre", await H.runPreToolUseHooks({ getWorkingDirectory: () => "/w" } as any, call, {}, {} as any, "plan", trace));
show("no runner request", await H.runPermissionRequestHooks({} as any, call, {}, "r", decision("ask"), "plan", trace));
