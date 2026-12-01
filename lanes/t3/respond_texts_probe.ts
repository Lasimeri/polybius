// The original's RespondToCoordinator texts outside a live run (lane t3, BRIEF-10 part 1): the
// formatter's success and failure forms, the handler's refusal without a port or outside a
// subagent, the port's results (queued, refused), formatSubagentMessage.
// Run: ./x js lanes/t3/respond_texts_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { respondToCoordinatorToolEntry } = await import(
  `${R}/core/src/tool/handlers/respond-to-coordinator.ts`
);
const { createCoordinatorResponsePort } = await import(`${R}/core/src/subagent/coordinator-response.ts`);
const { formatSubagentMessage } = await import(`${R}/core/src/runtime/methods/subagent-messages.ts`);

const out = (label: string, value: unknown) =>
  console.log(`${label}\t${JSON.stringify(value).replace(/response_[0-9a-f-]{36}/g, "<RESPONSE>")}`);
const format = respondToCoordinatorToolEntry.formatModelContent;
out("fmt.success", format({ status: "success", responseId: "response_1", message: "m" }));
out("fmt.failed.error", format({ status: "failed", responseId: "response_2", message: "Response could not be queued for the coordinator.", error: "queue closed" }));
out("fmt.failed.noError", format({ status: "failed", responseId: "response_3", message: "Response could not be queued for the coordinator." }));
const input = { summary: "Halfway", message: "Found <two> files & more." };
for (const [label, context] of [
  ["refuse.none", { toolCallId: "child_r" }],
  ["refuse.scopeOnly", { toolCallId: "child_r", runtimeScope: "subagent" }],
  ["refuse.portOnly", { toolCallId: "child_r", coordinatorResponsePort: { respond: () => ({}) } }],
] as const) {
  try {
    await respondToCoordinatorToolEntry.handler(input, context as never);
    out(label, "no error");
  } catch (error) {
    const e = error as { type?: string; message?: string; recoverable?: boolean; context?: unknown };
    out(label, { type: e.type, message: e.message, recoverable: e.recoverable, context: e.context });
  }
}
const seen: unknown[] = [];
const port = createCoordinatorResponsePort({
  agentId: "agent_1",
  agentType: "general-purpose",
  childSessionId: "ses_child",
  parentToolCallId: "",
  enqueue: (value: unknown) => {
    seen.push(value);
    return undefined;
  },
});
out("port.ok", port.respond({ childToolCallId: "child_r", summary: "s", message: "m", trace: { traceId: "t" } }));
out("port.ok.enqueued", seen);
const refusing = createCoordinatorResponsePort({
  agentId: "agent_1",
  agentType: "general-purpose",
  childSessionId: "ses_child",
  enqueue: () => {
    throw new Error("queue closed");
  },
});
out("port.refused", refusing.respond({ childToolCallId: "child_r", summary: "s", message: "m", trace: { traceId: "t" } }));
const { resolveBuiltInToolAllowlist } = await import(`${R}/core/src/runtime/helpers/tool-allowlist.ts`);
out("allow.explore", resolveBuiltInToolAllowlist({ toolset: "explore", taskType: "subagent_child" }));
out("allow.narrow", resolveBuiltInToolAllowlist({ toolAllowlist: ["Read"], taskType: "subagent_child" }));
out("allow.main", resolveBuiltInToolAllowlist({ toolAllowlist: ["Read"], taskType: "main" }));
out("format", formatSubagentMessage({ agentId: "agent_1", agentType: "general-purpose", summary: "Halfway", message: "Found <two> files & more." }));
