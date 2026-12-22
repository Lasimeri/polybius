// Lane t23 run 5: the ORIGINAL's cli/src/hooks-trust-command.ts with fixed answers of the three
// trust functions (its own dependency seams). One JSON object per line:
//   { argv, answer, exit, stdout, stderr, call }   call: [function, its input] or null
// `answer` names the fixed answer: pending | trusted | corrupt | none | fail (throws).
// The working directory is /w/project; nothing is read or written there.
// Run: ./x js lanes/t23/hooks_command_probe.ts  (writes lanes/t23/hooks_command_probe.out)
import { writeFileSync } from "node:fs";
const { runHooksCommand } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/hooks-trust-command.ts"
);
const item = (index: number, extra = {}) => ({
  reviewItemId: `item-${index}`, event: "PreToolUse", matcher: null, displayCommand: `echo ${index}`, sourcePath: "a/config.json",
  configuredEnabled: true, hookDeclarationDigest: `digest-${index}`, trustState: "pending_trust", ...extra,
});
const base = { workspacePath: "/w/project", workspaceIdentity: "/w/pro \"ject\"", bundleDigest: "bundle-1" };
const ANSWERS: Record<string, unknown> = {
  pending: { ...base, reasonCode: "workspace_hooks_pending_trust", items: [item(1, { matcher: "Bash" }), item(2, { configuredEnabled: false, matcher: "" }), item(3, { trustState: "trusted_persistent" })] },
  trusted: { ...base, reasonCode: "workspace_hooks_trusted_persistent", items: [item(1, { trustState: "trusted_persistent" })] },
  corrupt: { ...base, reasonCode: "workspace_hooks_trust_store_corrupt", items: [item(1)] },
  none: { ...base, bundleDigest: null, reasonCode: "workspace_hooks_not_applicable", items: [] },
};
const cases: [string[], string][] = [
  [["hooks"], "none"], [["hooks", "other"], "none"], [["hooks", "trust"], "none"], [["hooks", "trust", "status"], "pending"],
  [["hooks", "trust", "review"], "pending"], [["hooks", "trust", "review", "--json"], "pending"], [["hooks", "trust", "status"], "trusted"],
  [["hooks", "trust", "status"], "corrupt"], [["hooks", "trust", "status", "--json"], "none"], [["hooks", "trust", "--help"], "none"],
  [["hooks", "trust", "-h", "nonsense"], "none"], [["hooks", "trust", "nonsense"], "none"], [["hooks", "trust", "status", "more"], "none"],
  [["hooks", "trust", "status", "--workspace", "sub/../dir"], "none"], [["hooks", "trust", "status", "--workspace", "/abs/x/"], "none"],
  [["hooks", "trust", "status", "--workspace", " remote:box "], "none"], [["hooks", "trust", "status", "--workspace=ssh://h/p"], "none"],
  [["hooks", "trust", "status", "--workspace", "REMOTE:box"], "none"], [["hooks", "trust", "status", "--workspace", "  "], "none"],
  [["hooks", "trust", "grant", "--hook-digest", "a", "--hook-digest", "b"], "trusted"],
  [["hooks", "trust", "grant", "--all-current", "--bundle-digest", "c", "--json"], "trusted"], [["hooks", "trust", "grant"], "fail"],
  [["hooks", "trust", "grant", "--json"], "fail"], [["hooks", "trust", "revoke", "--all"], "pending"],
  [["hooks", "trust", "revoke", "--hook-digest=a"], "none"], [["hooks", "trust", "status", "--nope"], "none"],
  [["hooks", "trust", "status", "--workspace"], "none"], [["hooks", "trust", "status", "--workspace", "-x"], "none"],
  [["hooks", "trust", "status", "--json=1"], "none"], [["hooks", "trust", "--", "status"], "none"], [["hooks", "trust", "status", "-p", "x"], "none"],
];
const LOG: string[] = [];
for (const [argv, answer] of cases) {
  let [stdout, stderr] = ["", ""];
  let call: unknown = null;
  const seam = (name: string) => async (input: unknown) => {
    call = [name, input];
    if (answer === "fail") throw new Error("workspace_hooks_bundle_changed");
    return ANSWERS[answer];
  };
  const exit = await runHooksCommand(
    { argv, stdout: { write: (text: string) => { stdout += text; return true; } }, stderr: { write: (text: string) => { stderr += text; return true; } } },
    { cwd: () => "/w/project", inspectWorkspaceHookTrust: seam("inspect"), grantWorkspaceHookTrust: seam("grant"), revokeWorkspaceHookTrustCli: seam("revoke") },
    "9.8.7",
  );
  LOG.push(JSON.stringify({ argv, answer, exit, stdout, stderr, call }));
}
writeFileSync(`${process.cwd()}/lanes/t23/hooks_command_probe.out`, [JSON.stringify(ANSWERS), ...LOG].join("\n") + "\n");
console.log(`${cases.length} command lines`);
