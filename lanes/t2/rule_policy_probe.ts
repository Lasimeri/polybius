// The original's rule policy for the commands of the Rust test
// (bash_command_permission_policy.rs): suggested rule contents and two allow evaluations.
// Run: ./x js lanes/t2/rule_policy_probe.ts
const H = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/tool/handlers";
const p = await import(`${H}/bash-command-permission-policy.ts`);
const rule = (ruleContent: string) => ({ toolName: "Bash", ruleContent });
for (const c of ["npm run build && make all", "ls -la && python3 -m pytest", "rm -f x", " echo a > f ", "pnpm --dir x run lint", "gcloud compute instances list"]) {
  const pol = p.createBashPermissionRulePolicy(c);
  console.log(
    JSON.stringify(c),
    JSON.stringify(pol.suggestedPermissionUpdates.flatMap((u: { rules: { ruleContent: string }[] }) => u.rules.map((r) => r.ruleContent))),
    pol.evaluateRules("allow", [rule("npm run build:*"), rule("make all:*")]),
    pol.evaluateRules("allow", [rule("npm run build:*")]),
  );
}
