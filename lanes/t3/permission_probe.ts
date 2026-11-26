// Prints what the original permission core answers: rule matching, the plan-mode transition
// policy, workflow draft paths, preapproved WebFetch URLs, and PermissionService.checkPermission
// over every collaboration mode for the capabilities the executor resolves for the screen's
// tools (each row prints the capability it used, so the Rust test feeds the same one).
// Pinned in crates/zc-core/src/permission/*.rs and tool/webfetch_preapproved.rs.
// Run: ./x js lanes/t3/permission_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { wildcardToRegExp, domainRuleSubject, webFetchRuleSubjects } = await import(`${P}/core/src/permission/rule-matching.ts`);
const { resolvePlanModeTransitionPermission } = await import(`${P}/core/src/permission/plan-mode-policy.ts`);
const { isPreapprovedWorkflowDraftWrite, isWorkflowDraftPath } = await import(`${P}/core/src/permission/workflow-draft-path.ts`);
const { isWebFetchPreapprovedUrl } = await import(`${P}/core/src/tool/webfetch-preapproved.ts`);
const { PermissionService, defaultPermissionConfig } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const { readToolEntry } = await import(`${P}/core/src/tool/handlers/read.ts`);
const { writeToolEntry } = await import(`${P}/core/src/tool/handlers/write.ts`);
const { editToolEntry } = await import(`${P}/core/src/tool/handlers/edit.ts`);
const { bashToolEntry } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const { todoWriteToolEntry, todoReadToolEntry } = await import(`${P}/core/src/tool/handlers/todo.ts`);
const { askUserQuestionToolEntry } = await import(`${P}/core/src/tool/handlers/ask-user-question.ts`);
const { enterPlanModeToolEntry, exitPlanModeToolEntry } = await import(`${P}/core/src/tool/handlers/plan-mode.ts`);
const { webFetchToolEntry } = await import(`${P}/core/src/tool/handlers/webfetch.ts`);
const { replyToChannelToolEntry } = await import(`${P}/core/src/tool/handlers/reply-to-channel.ts`);
const { createWorkflowToolEntry } = await import(`${P}/core/src/tool/handlers/create-workflow.ts`);

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));

for (const [pattern, subject] of [["git push*", "git push origin main"], ["git push*", "git pull"], ["a.b*", "a.b.c"], ["a.b*", "axb"], ["*.rs", "src/main.rs"], ["x*", "x\ny"], ["(a)+[b]", "(a)+[b]"]]) {
  out(`rule-matching wildcard ${JSON.stringify([pattern, subject])}`, wildcardToRegExp(pattern).test(subject));
}
for (const url of [" https://Docs.Rust-Lang.org./std ", "not a url", "file:///etc/passwd", "http://127.0.0.1:8080/x"]) {
  out(`rule-matching domain ${JSON.stringify(url)}`, [domainRuleSubject(url) ?? null, webFetchRuleSubjects(url)]);
}
for (const [toolName, mode, planEnabled] of [["EnterPlanMode", "build", undefined], ["ExitPlanMode", "build", undefined], ["ExitPlanMode", "plan", undefined], ["ExitPlanMode", "build", true], ["ExitPlanMode", "plan", false], ["Write", "plan", undefined]] as const) {
  out(`plan-policy ${JSON.stringify([toolName, mode, planEnabled ?? null])}`, resolvePlanModeTransitionPermission({ toolName, mode, planEnabled }));
}
for (const [filePath, workingDirectory] of [[".zcode/workflow-drafts/a.js", "/w"], ["/w/.zcode/workflow-drafts/sub/b.js", "/w"], ["/w/.zcode/workflow-drafts", "/w"], ["/w/.zcode/workflow-drafts/../x.js", "/w"], ["/other/.zcode/workflow-drafts/a.js", "/w"], ["", "/w"], ["a.js", ""]]) {
  out(`draft-path ${JSON.stringify([filePath, workingDirectory])}`, isWorkflowDraftPath({ filePath, workingDirectory }));
}
for (const [toolName, input] of [["Write", { file_path: ".zcode/workflow-drafts/a.js" }], ["Edit", { file_path: "/w/.zcode/workflow-drafts/a.js" }], ["Bash", { file_path: ".zcode/workflow-drafts/a.js" }], ["Write", { file_path: 5 }], ["Write", "x"]] as const) {
  out(`draft-write ${JSON.stringify([toolName, input])}`, isPreapprovedWorkflowDraftWrite({ toolName, input, workingDirectory: "/w" }));
}
for (const url of ["https://doc.rust-lang.org/std/", "https://docs.python.org/3/", "https://huggingface.co/docs/x", "https://huggingface.co/docsx", "https://huggingface.co/docs", "https://huggingface.co/docs/%2e%2e/x", "https://huggingface.co/models", "https://example.com/", "http://doc.rust-lang.org/", "notaurl", "https://DOC.RUST-LANG.ORG/x", "https://vercel.com/docs%2Fsecret"]) {
  out(`preapproved ${JSON.stringify(url)}`, isWebFetchPreapprovedUrl(url));
}

const context = { workingDirectory: "/w", workspaceRoot: "/w" };
const calls: [string, any, unknown][] = [
  ["Read", readToolEntry, { file_path: "/w/a.txt" }],
  ["Write", writeToolEntry, { file_path: "/w/a.txt", content: "x" }],
  ["Edit", editToolEntry, { file_path: "/w/a.txt", old_string: "x", new_string: "y" }],
  ["Write", writeToolEntry, { file_path: ".zcode/workflow-drafts/d.js", content: "x" }],
  ["Bash", bashToolEntry, { command: "make test" }],
  ["Bash", bashToolEntry, { command: "ls -la" }],
  ["Bash", bashToolEntry, { command: "rm -rf build" }],
  ["TodoWrite", todoWriteToolEntry, { todos: [] }],
  ["TodoRead", todoReadToolEntry, {}],
  ["AskUserQuestion", askUserQuestionToolEntry, { questions: [] }],
  ["EnterPlanMode", enterPlanModeToolEntry, {}],
  ["ExitPlanMode", exitPlanModeToolEntry, { plan: "p" }],
  ["WebFetch", webFetchToolEntry, { url: "https://example.com/x", prompt: "p" }],
  ["WebFetch", webFetchToolEntry, { url: "https://doc.rust-lang.org/std", prompt: "p" }],
  ["ReplyToChannel", replyToChannelToolEntry, { text: "hi" }],
  ["CreateWorkflow", createWorkflowToolEntry, { name: "w" }],
];
const caps = calls.map(([name, entry, input]) => {
  const capability = resolveRuntimePermissionCapability(entry, input, context);
  const { description, modelInstructions, searchHint, ...rest } = capability as Record<string, unknown>;
  return [name, entry.metadata.riskLevel, input, rest] as const;
});
const mcp = ["mcp__srv__do", "medium", { x: 1 }, { readOnly: false, destructive: false, sideEffectScope: "workspace", riskLevel: "medium", needsApproval: true, permission: { permission: "mcp", sideEffectScope: "workspace", riskLevel: "medium", needsApproval: true } }] as const;
const mcpReadOnly = ["mcp__srv__look", "low", { x: 1 }, { readOnly: true, destructive: false, sideEffectScope: "none", riskLevel: "low", needsApproval: true, permission: { permission: "mcp", sideEffectScope: "none", riskLevel: "low", needsApproval: true } }] as const;
const critical = ["Danger", "critical", {}, { readOnly: false, destructive: true, sideEffectScope: "system", riskLevel: "critical", needsApproval: true }] as const;
const planSession = ["SessionCtl", "low", {}, { readOnly: false, destructive: false, allowedInPlanMode: true, sideEffectScope: "session", riskLevel: "low", needsApproval: false }] as const;
const unknownTool = ["Mystery", "medium", {}, undefined] as const;
const guardedRule = ["Bash", "high", { command: "git push --force" }, { readOnly: false, destructive: true, userApprovalRule: "git.forcePush", sideEffectScope: "system", riskLevel: "high", needsApproval: true }] as const;
const allCaps = [...caps, mcp, mcpReadOnly, critical, planSession, unknownTool, guardedRule];
const service = new PermissionService();
const modes = ["build", "edit", "plan", "yolo", "guarded", "auto"];
for (const [name, risk, input, capability] of allCaps) {
  out(`capability ${name} ${JSON.stringify(input)}`, capability);
  for (const mode of modes) {
    const decision = service.checkPermission({ toolName: name, input, riskLevel: risk, mode, workingDirectory: "/w" }, capability, null);
    out(`check ${name} ${JSON.stringify(input)} ${mode}`, decision);
  }
  for (const [mode, planEnabled, prePlanMode] of [["build", true, "build"], ["yolo", true, "yolo"], ["guarded", true, "guarded"], ["plan", false, undefined]] as const) {
    const decision = service.checkPermission({ toolName: name, input, riskLevel: risk, mode, planEnabled, prePlanMode, workingDirectory: "/w" }, capability, null);
    out(`check ${name} ${JSON.stringify(input)} ${mode}+plan=${planEnabled}`, decision);
  }
}

// Project rules and config.
const rules = {
  version: 1,
  allow: [{ toolName: "Write", ruleContent: "/w/a.txt" }, { toolName: "WebFetch", ruleContent: "domain:example.com" }],
  deny: [{ toolName: "Bash", ruleContent: "rm:*" }],
  ask: [{ toolName: "Read", ruleContent: "/w/secret*" }],
};
const ruleRows: [string, string, unknown, any][] = [
  ["Write", "medium", { file_path: "/w/a.txt", content: "x" }, caps[1][3]],
  ["Bash", "high", { command: "rm -rf build" }, caps[6][3]],
  ["Read", "low", { file_path: "/w/secret.txt" }, caps[0][3]],
  ["Read", "low", { file_path: "/w/public.txt" }, caps[0][3]],
  ["WebFetch", "medium", { url: "https://example.com/page", prompt: "p" }, caps[12][3]],
  ["WebFetch", "medium", { url: "https://other.org/page", prompt: "p" }, caps[12][3]],
  ["CreateWorkflow", "medium", { name: "w" }, caps[15][3]],
];
for (const [name, risk, input, capability] of ruleRows) {
  for (const mode of ["build", "yolo", "plan"]) {
    out(`rules ${name} ${JSON.stringify(input)} ${mode}`, service.checkPermission({ toolName: name, input, riskLevel: risk, mode, workingDirectory: "/w" }, capability, rules));
  }
}
const configured = new PermissionService({ ...defaultPermissionConfig, allowedTools: new Set(["Write"]), disallowedTools: new Set(["Edit", "AskUserQuestion", "CreateWorkflow"]), autoApproveHighRisk: true });
for (const [name, risk, input, capability] of [caps[1], caps[2], caps[4], caps[9], caps[15]]) {
  for (const mode of ["build", "yolo"]) {
    out(`config ${name} ${mode}`, configured.checkPermission({ toolName: name, input, riskLevel: risk, mode, workingDirectory: "/w" }, capability, null));
  }
}
const sessioned = new PermissionService();
out("session before", sessioned.checkPermission({ toolName: "CreateWorkflow", input: { name: "w" }, riskLevel: "medium", mode: "build", workingDirectory: "/w" }, caps[15][3], null));
sessioned.grantSessionPermission([{ type: "addRules", behavior: "allow", rules: [{ toolName: "CreateWorkflow" }] }]);
out("session after", sessioned.checkPermission({ toolName: "CreateWorkflow", input: { name: "w" }, riskLevel: "medium", mode: "build", workingDirectory: "/w" }, caps[15][3], null));
out("session other tool", sessioned.checkPermission({ toolName: "Write", input: { file_path: "/w/b" }, riskLevel: "medium", mode: "build", workingDirectory: "/w" }, caps[1][3], null));
out("risk level", [service.getRiskLevel("Read"), service.getRiskLevel("Write"), service.getRiskLevel("Bash"), service.getRiskLevel("Other"), service.getRiskLevel("Other", { riskLevel: "critical" })]);
out("requires approval", [service.requiresApproval({ toolName: "Write", input: {}, riskLevel: "medium", mode: "build" }, caps[1][3]), service.requiresApproval({ toolName: "Read", input: {}, riskLevel: "low", mode: "build" }, caps[0][3])]);
