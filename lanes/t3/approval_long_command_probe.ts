// Prints the original approval panel for long and multi-line Bash commands: the rows (key,
// height, text) at a content width of 56, so that what is shown and where it is cut is pinned.
// Pinned in crates/polybius/tests/approval.rs. Run: ./x js lanes/t3/approval_long_command_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const panel = await import(`${P}/tui/src/app-approval-panel.tsx`);
const { buildDefaultPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-suggestions.ts`);
const { truncateDisplay, wordWrappedLineCount, displayWidth } = await import(`${P}/tui/src/app-terminal-width.ts`);

const request = (input: Record<string, unknown>) => ({
  input,
  mode: "build",
  requestId: "perm_1",
  requestedAt: new Date(0),
  reason: "High risk tools require explicit approval",
  riskLevel: "high",
  ruleId: "mode.build.highRisk",
  sessionId: "s",
  sideEffectScope: "system",
  suggestedPermissionUpdates: buildDefaultPermissionUpdates("Bash", input),
  toolCallId: "call_1",
  toolName: "Bash",
  traceId: "t",
  turnId: "u",
});
const multi = "cd build &&\n  tcc -run probe.c \\\n    --input data.bin \\\n    --check\necho done";
const long = Array.from({ length: 12 }, (_, i) => `step${i + 1}`).join(" && ") + " && " + "x".repeat(40);
const longMulti = Array.from({ length: 8 }, (_, i) => `line ${i + 1}: printf 'value %d\\n' ${i} >> out.txt`).join("\n");
for (const [label, command] of [["multi", multi], ["long", long], ["longMulti", longMulti]] as const) {
  const element = panel.ApprovalPanel({
    approval: { request: request({ command, description: undefined }), selectedDecision: "deny" },
    contentWidth: 56,
  });
  const rows = (element.props.children as any[]).map((child: any) => [child.key, child.props.style.height, child.props.children]);
  console.log(JSON.stringify({ label, commandWidth: displayWidth(command), height: element.props.style.height, rows }));
}
console.log(JSON.stringify({ truncateNewline: truncateDisplay("ab\ncd", 3), countNewline: wordWrappedLineCount("ab\n\ncd", 10), widthNewline: displayWidth("a\nb") }));
