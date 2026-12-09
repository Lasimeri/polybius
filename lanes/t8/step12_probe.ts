// Lane t8, fourth brief addendum: subagent/completion-notification.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const C = await import(`${R}/core/src/subagent/completion-notification.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const base = { agentId: "a-1", agentType: "explore", description: "Find <x> & y", outputFile: "/out/a-1.md", parentToolCallId: "call-9" };

out("completed_bare", C.formatLocalAgentTaskNotification({ ...base, status: "completed", result: "done <ok>" }));
out("completed_full", C.formatLocalAgentTaskNotification({ ...base, status: "completed", result: "r", totalDurationMs: 1234, totalTokens: 5678, totalToolUseCount: 3, usage: { inputTokens: 10, outputTokens: 20, totalTokens: 30 } }));
out("failed_error", C.formatLocalAgentTaskNotification({ ...base, status: "failed", error: "boom \"x\"" }));
out("failed_blank", C.formatLocalAgentTaskNotification({ ...base, status: "failed", error: "   " }));
out("stopped_error", C.formatLocalAgentTaskNotification({ ...base, status: "stopped", error: "ignored in summary" }));
