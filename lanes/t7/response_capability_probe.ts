// interpretPermissionResponse over the race outcome (deny with source/formatting, deny without
// reason, escalate, allow, build modify, guarded hook modify -> rewrite, guarded broker modify,
// guarded single-use escalate -> throws) on the Write entry, and the capability functions of
// permission-capability.ts (resolveRuntimePermissionContext, resolveToolCallCapabilityFlags,
// resolveRuntimePermissionCapability).
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/response_capability_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { interpretPermissionResponse } = await import(`${C}/core/src/tool/executor/permission-response.ts`);
const cap = await import(`${C}/core/src/tool/executor/permission-capability.ts`);
const { writeToolEntry } = await import(`${C}/core/src/tool/handlers/write.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const deps: any = { runtimeScope: "main", getWorkingDirectory: () => "/w/sub", getWorkspaceRoot: () => "/w" };
const call = { id: "c1", name: "Write", input: { file_path: "a.txt", content: "x" } };
const decision: any = { allowed: false, decision: "ask", escalated: false, mode: "build", riskLevel: "medium", ruleId: "rule-7" };
const cases: [string, string, any, string, any][] = [
  ["deny-src", "build", { decision: "deny", reason: "no thanks", reasonSource: "plan_approval_feedback", preserveReasonFormatting: true }, "broker", decision],
  ["deny-bare", "build", { decision: "deny" }, "hook", decision],
  ["escalate", "build", { decision: "escalate", reason: "ask lead" }, "broker", decision],
  ["escalate-bare", "build", { decision: "escalate" }, "broker", decision],
  ["allow", "build", { decision: "allow" }, "broker", decision],
  ["modify", "build", { decision: "modify", modifiedInput: { file_path: "b.txt", content: "y" } }, "broker", decision],
  ["g-hook-modify", "guarded", { decision: "modify", modifiedInput: { file_path: "c.txt", content: "z" } }, "hook", decision],
  ["g-broker-allow-input", "guarded", { decision: "allow", modifiedInput: { file_path: "d.txt", content: "q" } }, "broker", decision],
  ["g-once-escalate", "guarded", { decision: "escalate" }, "broker", { ...decision, approvalMode: "user-once" }],
];
for (const [label, mode, result, source, dec] of cases) {
  try {
    const t = interpretPermissionResponse({ deps, toolCall: call, entry: writeToolEntry, input: call.input, mode, decision: dec, outcome: { result, source }, requestId: "perm_1" });
    show(label, t);
  } catch (error: any) {
    show(`${label} throws`, { type: error.type, message: error.message });
  }
}
show("context", cap.resolveRuntimePermissionContext(deps));
show("flags", cap.resolveToolCallCapabilityFlags(deps, writeToolEntry, call.input));
show("capability", cap.resolveRuntimePermissionCapability(writeToolEntry, call.input, cap.resolveRuntimePermissionContext(deps)));
