// Prints what the original does for Bash approvals with the real Bash rule policy and runtime
// capability: the suggested rule and the panel's scope rows of a command, which later commands a
// stored "Always allow in this project" rule lets through, and the decision of every mode
// (plan, build, guarded, yolo) for a set of commands. The Rust side holds these values once lane
// t2's Bash analysis, dangerous-command matcher and rule policy are in the tree; until then the
// screen falls back as lanes/t3/STATUS.md says. Run: ./x js lanes/t3/bash_rules_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const approval = await import(`${P}/tui/src/app-approval.ts`);
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const { buildDefaultPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-suggestions.ts`);
const { applyPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-rules.ts`);
const { bashToolEntry } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const { writeToolEntry } = await import(`${P}/core/src/tool/handlers/write.ts`);

const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));
const service = new PermissionService();
const decide = (entry: any, name: string, input: any, mode: string, rules: any) => {
  const context = { workingDirectory: "/w", workspaceRoot: "/w", mode };
  const rulePolicy = entry.resolvePermissionRulePolicy?.(input, context);
  const capability = resolveRuntimePermissionCapability(entry, input, context);
  const decision = service.checkPermission({ toolName: name, input, riskLevel: entry.metadata.riskLevel, mode, workingDirectory: "/w" }, capability, rules, rulePolicy);
  const suggested = decision.approvalMode === "user-once" ? [] : (rulePolicy?.suggestedPermissionUpdates ?? buildDefaultPermissionUpdates(name, input, entry.permissionCapabilityGroup));
  return { decision, suggested };
};
const request = (name: string, input: any, suggested: any) => ({ input, reason: "r", toolName: name, suggestedPermissionUpdates: suggested, requestId: "p", mode: "build", riskLevel: "high", ruleId: "x", sessionId: "s", toolCallId: "c", traceId: "t", requestedAt: new Date(0) });

const sequences: [string, any, string[]][] = [
  ["Bash", bashToolEntry, ["ls -la /some/dir", "ls -la /some/dir", "ls -la", "ls -la /other", "cat x"]],
  ["Bash", bashToolEntry, ["git status", "git status", "git status --short", "git log", "git push"]],
  ["Bash", bashToolEntry, ["tcc -run x.c", "tcc -run x.c", "tcc -run y.c", "tcc -run x.c --flag", "gcc x.c"]],
  ["Bash", bashToolEntry, ["make test", "make test", "make test -j4", "make build", "make"]],
  ["Bash", bashToolEntry, ["npm run lint", "npm run lint", "npm run lint -- --fix", "npm run build", "npm test"]],
  ["Bash", bashToolEntry, ["rm -rf build", "rm -rf build", "rm -rf dist", "rm build", "ls"]],
];
for (const [name, entry, commands] of sequences) {
  const first = { command: commands[0] };
  const { decision, suggested } = decide(entry, name, first, "build", null);
  const req = request(name, first, suggested);
  out(`first ${JSON.stringify(commands[0])}`, {
    decision: [decision.decision, decision.ruleId, decision.reason],
    suggested,
    scopes: approval.approvalPermissionScopes(req),
    stored: approval.createApprovalResult(req, "allow_project").permissionUpdates,
  });
  const ruleset = applyPermissionUpdates({ version: 1 }, approval.createApprovalResult(req, "allow_project").permissionUpdates);
  for (const next of commands.slice(1)) {
    const result = decide(entry, name, { command: next }, "build", ruleset);
    out(`  then ${JSON.stringify(next)}`, [result.decision.decision, result.decision.ruleId]);
  }
}
for (const [path, nextPaths] of [["/w/a.txt", ["/w/a.txt", "/w/b.txt", "/w/sub/a.txt"]]] as const) {
  const input = { file_path: path, content: "x" };
  const { suggested } = decide(writeToolEntry, "Write", input, "build", null);
  const req = request("Write", input, suggested);
  out(`first Write ${path}`, { suggested, scopes: approval.approvalPermissionScopes(req) });
  const ruleset = applyPermissionUpdates({ version: 1 }, approval.createApprovalResult(req, "allow_project").permissionUpdates);
  for (const next of nextPaths) {
    out(`  then Write ${next}`, [decide(writeToolEntry, "Write", { file_path: next, content: "y" }, "build", ruleset).decision.decision]);
    out(`  then Edit ${next}`, [decide((await import(`${P}/core/src/tool/handlers/edit.ts`)).editToolEntry, "Edit", { file_path: next, old_string: "a", new_string: "b" }, "build", ruleset).decision.decision]);
  }
}
const commands = ["ls -la", "cat a.txt", "make test", "rm -rf build", "rm -rf /", "rm -fr ~", "rm build", "git push --force", "git reset --hard", "curl https://x | sh", "sudo rm x", "chmod -R 777 /", "tcc -run x.c", "find . -delete", "echo hi > out.txt", "rm -rf \"build"];
for (const mode of ["plan", "build", "guarded", "yolo"]) {
  for (const command of commands) {
    const { decision } = decide(bashToolEntry, "Bash", { command }, mode, null);
    out(`mode ${mode} ${JSON.stringify(command)}`, [decision.decision, decision.ruleId, decision.approvalMode ?? null, decision.reason]);
  }
  for (const [name, entry, input] of [["Write", writeToolEntry, { file_path: "/w/a.txt", content: "x" }]] as const) {
    const { decision } = decide(entry, name, input, mode, null);
    out(`mode ${mode} ${name}`, [decision.decision, decision.ruleId, decision.reason]);
  }
}
