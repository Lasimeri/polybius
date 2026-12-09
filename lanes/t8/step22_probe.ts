// Lane t8: memory/memory-agent-loop.ts, evaluateMemoryAgentToolPolicy.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
// The paths need not exist (the policy reads none of them); the Rust test uses the same.
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const L = await import(`${R}/core/src/memory/memory-agent-loop.ts`);
const ws = "/t8-absent/ws";
const root = `${ws}/mem`;
const tools = ["Read", "Grep", "Glob", "Bash", "Write", "Edit", "Agent", "mcp__s__t", "Fetch", "Other"].map((name) => ({
  inputSchema: { type: "object" },
  name,
  ...(name === "Fetch" ? { sideEffectScope: "network" } : {}),
}));
const cases: Array<[string, string, unknown]> = [
  ["missing", "Nope", {}],
  ["agent", "Agent", {}],
  ["mcp", "mcp__s__t", {}],
  ["network", "Fetch", {}],
  ["read", "Read", { file_path: "/x" }],
  ["grep", "Grep", {}],
  ["other", "Other", {}],
  ["write_in", "Write", { file_path: "ROOT/a.md" }],
  ["write_rel", "Edit", { file_path: "mem/b.md" }],
  ["write_txt", "Write", { file_path: "ROOT/a.txt" }],
  ["write_out", "Write", { file_path: "WS/a.md" }],
  ["write_nopath", "Write", {}],
  ["bash_ls", "Bash", { command: "ls -la" }],
  ["bash_cat", "Bash", { command: "cat ROOT/a.md" }],
  ["bash_touch", "Bash", { command: "touch ROOT/a.md" }],
  ["bash_empty", "Bash", { command: "" }],
  ["bash_none", "Bash", {}],
  ["rm_one", "Bash", { command: "rm ROOT/a.md" }],
  ["rm_f", "Bash", { command: "rm -f ROOT/a.md ROOT/b.md" }],
  ["rm_r", "Bash", { command: "rm -fr ROOT/a.md" }],
  ["rm_R", "Bash", { command: "rm -R ROOT/a.md" }],
  ["rm_recursive", "Bash", { command: "rm --recursive ROOT/a.md" }],
  ["rm_dashdash", "Bash", { command: "rm -- ROOT/-r.md" }],
  ["rm_glob", "Bash", { command: "rm ROOT/*.md" }],
  ["rm_rel", "Bash", { command: "rm mem/a.md" }],
  ["rm_txt", "Bash", { command: "rm ROOT/a.txt" }],
  ["rm_out", "Bash", { command: "rm WS/a.md" }],
  ["rm_bare", "Bash", { command: "rm -f" }],
  ["rm_two", "Bash", { command: "rm ROOT/a.md && rm ROOT/b.md" }],
  ["rm_env", "Bash", { command: "X=1 rm ROOT/a.md" }],
  ["rm_redirect", "Bash", { command: "rm ROOT/a.md > ROOT/log.md" }],
];
const sub = (v: unknown): unknown => JSON.parse(JSON.stringify(v).replaceAll("ROOT", root).replaceAll("WS", ws));
for (const [label, name, input] of cases) {
  const d = L.evaluateMemoryAgentToolPolicy({ rootDir: root, toolCall: { id: "c1", input: sub(input), name }, tools, workingDirectory: ws, workspaceRoot: ws });
  console.log(`${label}\t${d.allowed ? "ALLOW" : d.reason.replaceAll(root, "ROOT")}`);
}
