// Generates the Rust test table of crates/zc-core/src/permission/service.rs from the original
// PermissionService: one row per tool capability (the one the executor resolves) with the
// decision in each of the six modes and four plan-mode combinations, and the reason of every
// (tool, rule id) pair. Run: ./x js lanes/t3/permission_service_table.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const H = `${P}/core/src/tool/handlers`;
const entries = {
  Read: (await import(`${H}/read.ts`)).readToolEntry,
  Write: (await import(`${H}/write.ts`)).writeToolEntry,
  Edit: (await import(`${H}/edit.ts`)).editToolEntry,
  Bash: (await import(`${H}/bash.ts`)).bashToolEntry,
  TodoWrite: (await import(`${H}/todo.ts`)).todoWriteToolEntry,
  TodoRead: (await import(`${H}/todo.ts`)).todoReadToolEntry,
  AskUserQuestion: (await import(`${H}/ask-user-question.ts`)).askUserQuestionToolEntry,
  EnterPlanMode: (await import(`${H}/plan-mode.ts`)).enterPlanModeToolEntry,
  ExitPlanMode: (await import(`${H}/plan-mode.ts`)).exitPlanModeToolEntry,
  WebFetch: (await import(`${H}/webfetch.ts`)).webFetchToolEntry,
  ReplyToChannel: (await import(`${H}/reply-to-channel.ts`)).replyToChannelToolEntry,
  CreateWorkflow: (await import(`${H}/create-workflow.ts`)).createWorkflowToolEntry,
} as Record<string, any>;
const KEYS = ["userApprovalRule", "allowedInPlanMode", "alwaysAsk", "readOnly", "destructive", "requiresUserInteraction", "sideEffectScope", "riskLevel", "needsApproval", "permissionCapabilityGroup"];
const project = (capability: any) => {
  if (!capability) return null;
  const out: Record<string, unknown> = {};
  for (const key of KEYS) if (capability[key] !== undefined) out[key] = capability[key];
  if (capability.permission) {
    const p: Record<string, unknown> = {};
    for (const key of ["permission", "alwaysAsk", "sideEffectScope", "riskLevel", "needsApproval"]) {
      if (capability.permission[key] !== undefined) p[key] = capability.permission[key];
    }
    out.permission = p;
  }
  return out;
};
const context = { workingDirectory: "/w", workspaceRoot: "/w", mode: "build" };
const rows: [string, string, unknown, any][] = [];
const add = (name: string, input: unknown) => {
  const entry = entries[name];
  rows.push([name, entry.metadata.riskLevel, input, project(resolveRuntimePermissionCapability(entry, input, context))]);
};
add("Read", { file_path: "/w/a.txt" });
add("Write", { file_path: "/w/a.txt", content: "x" });
add("Edit", { file_path: "/w/a.txt", old_string: "x", new_string: "y" });
add("Write", { file_path: ".zcode/workflow-drafts/d.js", content: "x" });
add("Bash", { command: "make test" });
add("Bash", { command: "ls -la" });
add("TodoWrite", { todos: [] });
add("TodoRead", {});
add("AskUserQuestion", { questions: [] });
add("EnterPlanMode", {});
add("ExitPlanMode", { plan: "p" });
add("WebFetch", { url: "https://example.com/x", prompt: "p" });
add("WebFetch", { url: "https://doc.rust-lang.org/std", prompt: "p" });
add("ReplyToChannel", { text: "hi" });
add("CreateWorkflow", { name: "w" });
rows.push(["mcp__srv__do", "medium", { x: 1 }, { readOnly: false, destructive: false, sideEffectScope: "workspace", riskLevel: "medium", needsApproval: true, permission: { permission: "mcp", sideEffectScope: "workspace", riskLevel: "medium", needsApproval: true } }]);
rows.push(["mcp__srv__look", "low", { x: 1 }, { readOnly: true, destructive: false, sideEffectScope: "none", riskLevel: "low", needsApproval: true, permission: { permission: "mcp", sideEffectScope: "none", riskLevel: "low", needsApproval: true } }]);
rows.push(["Danger", "critical", {}, { readOnly: false, destructive: true, sideEffectScope: "system", riskLevel: "critical", needsApproval: true }]);
rows.push(["SessionCtl", "low", {}, { readOnly: false, destructive: false, allowedInPlanMode: true, sideEffectScope: "session", riskLevel: "low", needsApproval: false }]);
rows.push(["Mystery", "medium", {}, null]);
rows.push(["Bash", "high", { command: "git push --force" }, { readOnly: false, destructive: true, userApprovalRule: "git.forcePush", sideEffectScope: "system", riskLevel: "high", needsApproval: true }]);

const service = new PermissionService();
const variants: [string, string, boolean | undefined, string | undefined][] = [
  ["build", "build", undefined, undefined],
  ["edit", "edit", undefined, undefined],
  ["plan", "plan", undefined, undefined],
  ["yolo", "yolo", undefined, undefined],
  ["guarded", "guarded", undefined, undefined],
  ["auto", "auto", undefined, undefined],
  ["build+plan", "build", true, "build"],
  ["yolo+plan", "yolo", true, "yolo"],
  ["guarded+plan", "guarded", true, "guarded"],
  ["plan-noplan", "plan", false, undefined],
];
const reasons = new Map<string, string>();
const lines: string[] = [];
// The reason of a decision depends on its rule id alone, with the tool's name as `{tool}`.
for (const [name, risk, input, capability] of rows) {
  const decisions: string[] = [];
  for (const [, mode, planEnabled, prePlanMode] of variants) {
    const d = service.checkPermission({ toolName: name, input, riskLevel: risk, mode, planEnabled, prePlanMode, workingDirectory: "/w" }, capability ?? undefined, null);
    const template = d.reason.split(`Tool ${name} `).join("Tool {tool} ");
    if (reasons.has(d.ruleId) && reasons.get(d.ruleId) !== template) throw new Error(`two reasons for ${d.ruleId}`);
    reasons.set(d.ruleId, template);
    const flags = [d.alwaysAsk ? "always" : "", d.approvalMode ?? "", d.optionsPolicy ?? ""].filter(Boolean);
    decisions.push([d.decision, d.ruleId, d.riskLevel, d.sideEffectScope, ...flags].join(" "));
  }
  lines.push(`            (\n                "${name}",\n                "${risk}",\n                r#"${JSON.stringify(input)}"#,\n                r#"${JSON.stringify(capability)}"#,\n                "${decisions.join(";")}",\n            ),`);
}
console.log(`        // Variants, in order: ${variants.map((v) => v[0]).join(", ")}.`);
console.log("        let cases: &[(&str, &str, &str, &str, &str)] = &[");
console.log(lines.join("\n"));
console.log("        ];");
console.log("        let reasons = [");
for (const [rule, reason] of reasons) {
  console.log(`            ("${rule}", ${JSON.stringify(reason)}),`);
}
console.log("        ];");
