// What the original's memory-file-permission answers (paths are relative to a fake root,
// nothing is read from disk by the resolvers for these inputs).
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/leaf_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const M = await import(`${C}/core/src/tool/executor/memory-file-permission.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);
const W = "/ws";
const base = { workingDirectory: W, workspaceRoot: W, memoryRoot: `${W}/mem` };
const decision = (d: string, ruleId: string, extra: object = {}) => ({
  allowed: d === "allow", decision: d, escalated: true, mode: "build", reason: "r", riskLevel: "medium", ruleId, ...extra,
});
const cases: Array<[string, any]> = [
  ["read tool", { ...base, toolName: "Read", executionInput: { file_path: "mem/a.md" } }],
  ["no root", { ...base, memoryRoot: undefined, toolName: "Write", executionInput: { file_path: "mem/a.md" } }],
  ["outside", { ...base, toolName: "Write", executionInput: { file_path: "src/a.md" } }],
  ["md inside", { ...base, toolName: "Write", executionInput: { file_path: "mem/a.md" } }],
  ["txt inside", { ...base, toolName: "Edit", executionInput: { file_path: "mem/a.txt" } }],
  ["empty path", { ...base, toolName: "Edit", executionInput: { file_path: "" } }],
];
for (const [label, input] of cases) {
  show(`targets ${label}`, M.targetsMemoryFile(input));
  show(`apply ${label}`, M.applyMemoryFilePermission({ ...input, decision: decision("ask", "mode.default.ask") }));
}
const md = cases[3][1];
for (const [label, d] of [
  ["deny plan", decision("deny", "mode.plan.nonReadOnly")],
  ["deny other", decision("deny", "rule.project.deny")],
  ["ask project", decision("ask", "rule.project.ask")],
  ["ask hook", decision("ask", "hook.PreToolUse.ask")],
  ["always ask", decision("ask", "mode.default.ask", { alwaysAsk: true })],
] as Array<[string, any]>) {
  show(`apply ${label}`, M.applyMemoryFilePermission({ ...md, decision: d }));
}
