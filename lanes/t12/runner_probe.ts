// Probe (lane t12): the runner's pure decisions as createExploreSubagentPort(..).run shows them:
// the agent type resolution (exact, normalized, fullwidth, ambiguous, not found), the usage
// aggregate and the tool use count of a child's events.
// Run from lanes/t12/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t12/runner_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createExploreSubagentPort } = await import(`${C}/core/src/subagent/runner.ts`);

const ev = (type: string, payload: unknown) => ({ type, payload });
let events: unknown[] = [];
const port = createExploreSubagentPort({
  // Absolute, under lanes/t12/scratch, whatever the working directory of the run.
  outputRootDir: new URL("./scratch/out", import.meta.url).pathname,
  createAgentId: () => "agent_p",
  emitParentEvent: async () => {},
  runExploreAgent: async () => ({ response: "R", traceId: "t", events }),
  profiles: [
    { name: "code-reviewer", description: "a", systemPrompt: "", source: "user" },
    { name: "code_reviewer2", description: "b", systemPrompt: "", source: "user" },
    { name: "a-b", description: "c", systemPrompt: "", source: "user" },
    { name: "a_b", description: "d", systemPrompt: "", source: "user" },
  ],
});
const request = (agentType: string) => ({
  sessionId: "sess_p",
  parentToolCallId: "call_p",
  agentType,
  description: "D",
  prompt: "P",
  workingDirectory: "/w",
  workspaceRoot: "/w",
  trace: { traceId: "t" },
});
for (const agentType of ["Explore", "EXPLORE", " general_purpose ", "Ｅxplore", "Code Reviewer", "ab", "nope", ""]) {
  try {
    const out = await port.run(request(agentType));
    console.log("type", JSON.stringify(agentType), "->", out.agentType);
  } catch (error) {
    console.log("type", JSON.stringify(agentType), "!!", (error as Error).message);
  }
}
events = [
  ev("model_complete", { usage: { inputTokens: 10, outputTokens: 5 } }),
  ev("model_network_status", { type: "model_request_failed", usage: { inputTokens: 3, cacheReadTokens: 2, serverToolUse: { webSearchRequests: 1 } } }),
  ev("model_network_status", { type: "other", usage: { inputTokens: 100 } }),
  ev("model_complete", { usage: {} }),
  ev("turn_complete", { toolCallCount: 2 }),
  ev("turn_complete", { toolCallCount: "x" }),
  ev("tool_call_result", {}),
  ev("tool_call_error", {}),
];
const a = await port.run(request("Explore"));
console.log("usageA", JSON.stringify(a.usage), "tokens", a.totalTokens, "tools", a.totalToolUseCount);
events = [ev("tool_call_result", {}), ev("tool_call_error", {}), ev("tool_call_result", {}), ev("model_complete", { usage: { totalTokens: 7, reasoningTokens: 1 } })];
const b = await port.run(request("Explore"));
console.log("usageB", JSON.stringify(b.usage), "tokens", b.totalTokens, "tools", b.totalToolUseCount);
events = [];
const c = await port.run(request("Explore"));
console.log("usageC", JSON.stringify(c.usage ?? null), "tokens", c.totalTokens ?? null, "tools", c.totalToolUseCount);
