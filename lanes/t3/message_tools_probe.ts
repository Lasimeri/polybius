// BRIEF-4 part 3 of lane t3: SendMessage and ReplyToChannel as the original defines, decides
// and runs them: the definitions against the golden request, the metadata, the permission
// decisions in seven mode combinations, the handlers without their ports (the screen has no
// second agent and no channel) and with recording ports, the model texts of their results, and
// the texts of invalid inputs. Nothing leaves the process.
// Pinned in crates/zc-core/src/tool/handlers/send_message.rs, reply_to_channel.rs and
// crates/polybius/src/chat_tools.rs.
// Run: ./x js lanes/t3/message_tools_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const G = "/path/to/polybius-dev/ref/golden/req-001.json";
const { sendMessageToolEntry } = await import(`${P}/core/src/tool/handlers/send-message.ts`);
const { replyToChannelToolEntry } = await import(`${P}/core/src/tool/handlers/reply-to-channel.ts`);
const { createErrorResult } = await import(`${P}/core/src/tool/executor/errors.ts`);
const { modelContentForToolResult } = await import(`${P}/core/src/runtime/helpers/tool-result.ts`);
const { validateInitialModelToolInput, getInitialInputValidationModelContent } = await import(`${P}/core/src/tool/executor/validation.ts`);
const { PermissionService } = await import(`${P}/core/src/permission/service.ts`);
const { resolveRuntimePermissionCapability } = await import(`${P}/core/src/tool/executor/permission-capability.ts`);
const fs = await import("node:fs");
const out = (label: string, value: unknown) => console.log(label + "\t" + JSON.stringify(value ?? null));

const golden = JSON.parse(fs.readFileSync(G, "utf8")).body.tools;
out("golden order", golden.map((tool: { function: { name: string } }) => tool.function.name));
const entries = [sendMessageToolEntry, replyToChannelToolEntry];
for (const entry of entries) {
  const def = golden.find((tool: { function: { name: string } }) => tool.function.name === entry.metadata.name).function;
  out(`def ${entry.metadata.name}`, {
    description: entry.metadata.description === def.description,
    parameters: JSON.stringify(entry.inputSchema) === JSON.stringify(def.parameters),
    nonAscii: [...def.description].filter((c: string) => c.codePointAt(0)! > 0x7f).map((c: string) => c.codePointAt(0)!.toString(16)),
  });
  const { name, readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes } = entry.metadata;
  out(`meta ${name}`, { readOnly, destructive, concurrentSafe, sideEffectScope, riskLevel, needsApproval, shouldDefer, timeoutMs, maxOutputBytes, capability: entry.capability, permission: entry.permission, cancellation: entry.cancellation });
}

const service = new PermissionService();
const inputs: Record<string, unknown> = {
  SendMessage: { to: "agent_1", summary: "s", message: "m" },
  ReplyToChannel: { parts: [{ type: "text", text: "hi" }] },
};
for (const entry of entries) {
  for (const [m, pe] of [["build", undefined], ["build", true], ["plan", undefined], ["guarded", undefined], ["guarded", true], ["yolo", undefined], ["edit", undefined]] as const) {
    const toolInput = inputs[entry.metadata.name];
    const decision = service.checkPermission({ toolName: entry.metadata.name, input: toolInput, riskLevel: entry.metadata.riskLevel, mode: m, planEnabled: pe, workingDirectory: "/w" }, resolveRuntimePermissionCapability(entry, toolInput, { mode: m }), null);
    out(`decide ${m}${pe ? "+plan" : ""} ${entry.metadata.name}`, [decision.decision, decision.ruleId, decision.reason, decision.approvalMode ?? null]);
  }
}

const baseContext = () => ({
  toolCallId: "call_1",
  sessionId: "ses_1",
  turnId: "turn_1",
  traceId: "trace_1",
  spanId: "span_1",
  parentSpanId: undefined,
  workingDirectory: "/w/sub",
  workspaceRoot: "/w",
  abortSignal: new AbortController().signal,
});
const settle = async (entry: typeof sendMessageToolEntry, input: unknown, context: Record<string, unknown>) => {
  try {
    const output = await entry.handler(input, context as never);
    return { output, modelReads: entry.formatModelContent ? entry.formatModelContent(output) : null };
  } catch (error) {
    const result = createErrorResult({ id: "call_1", name: entry.metadata.name, input }, error as Error);
    return { thrown: { name: (error as Error).name, type: (error as { type?: string }).type ?? null, message: (error as Error).message, recoverable: (error as { recoverable?: boolean }).recoverable ?? null }, resultType: result.error?.type, modelReads: modelContentForToolResult(result) };
  }
};

// SendMessage: no port, a port without sendMessage, a recording port.
out("send no port", await settle(sendMessageToolEntry, inputs.SendMessage, baseContext()));
out("send port without method", await settle(sendMessageToolEntry, inputs.SendMessage, { ...baseContext(), subagentPort: {} }));
const sent: unknown[] = [];
const port = { sendMessage: async (request: unknown, options: Record<string, unknown>) => { sent.push({ request, options: Object.keys(options) }); return { status: "success", messageId: "msg_1", delivery: "queued", agentId: "agent_1" }; } };
out("send with port", await settle(sendMessageToolEntry, inputs.SendMessage, { ...baseContext(), subagentPort: port }));
out("send request", sent);
const format = (output: unknown) => sendMessageToolEntry.formatModelContent!(output);
const outputs: [string, unknown][] = [
  ["message", { status: "success", messageId: "m1", message: "Delivered." }],
  ["empty message", { status: "success", messageId: "m1", message: "", delivery: "queued", agentId: "agent_1" }],
  ["steered", { status: "success", messageId: "m1", delivery: "steered", agentId: "agent_1" }],
  ["resumed task", { status: "success", messageId: "m1", delivery: "resumed_background", taskId: "task_1" }],
  ["queued unknown", { status: "success", messageId: "m1" }],
  ["failed", { status: "failed", messageId: "m1", agentId: "agent_1", error: "agent is gone" }],
  ["failed unknown", { status: "failed", messageId: "m1" }],
  ["failed message", { status: "failed", messageId: "m1", message: "No such agent." }],
  ["bad status", { status: "error", messageId: "m1" }],
];
for (const [label, output] of outputs) {
  try {
    out(`send format ${label}`, format(output));
  } catch (error) {
    out(`send format ${label} threw`, String(error));
  }
}

// ReplyToChannel: no ports, then the owner lookup over a recorded session.
const parts = [{ type: "text", text: "hi" }, { type: "mention", refId: "ref_1" }];
out("reply no ports", await settle(replyToChannelToolEntry, { parts }, baseContext()));
out("reply store only", await settle(replyToChannelToolEntry, { parts }, { ...baseContext(), sessionStore: { messages: async () => [] } }));
const replies: unknown[] = [];
const topic = { reply: async (request: unknown, options: Record<string, unknown>) => { replies.push({ request, options: Object.keys(options) }); return { status: "sent", messageId: "om_1" }; } };
const user = (id: string, metadata: unknown, synthetic = false) => ({ info: { id, role: "user", sessionID: "ses_1", synthetic, metadata, time: { created: 1 } }, parts: [] });
const assistant = (id: string, parentID: string, callID: string) => ({ info: { id, role: "assistant", sessionID: "ses_1", parentID, time: { created: 2 } }, parts: [{ type: "tool", callID, tool: "ReplyToChannel" }] });
const sessions: [string, unknown[]][] = [
  ["no owner", [user("u1", { inputIntent: { sourceCommandId: "cmd_1" } })]],
  ["two owners", [user("u1", {}), assistant("a1", "u1", "call_1"), assistant("a2", "u1", "call_1")]],
  ["no intent", [user("u1", {}), assistant("a1", "u1", "call_1")]],
  ["synthetic parent", [user("u1", { inputIntent: { sourceCommandId: "cmd_1" } }, true), assistant("a1", "u1", "call_1")]],
  ["input intent", [user("u1", { inputIntent: { sourceCommandId: "cmd_1" } }), assistant("a1", "u1", "call_1")]],
  ["conversation intent wins", [user("u1", { conversationInputIntent: { sourceCommandId: "cmd_2" }, inputIntent: { sourceCommandId: "cmd_1" } }), assistant("a1", "u1", "call_1")]],
  ["conversation intent null", [user("u1", { conversationInputIntent: null, inputIntent: { sourceCommandId: "cmd_1" } }), assistant("a1", "u1", "call_1")]],
  ["empty command id", [user("u1", { inputIntent: { sourceCommandId: "" } }), assistant("a1", "u1", "call_1")]],
];
for (const [label, messages] of sessions) {
  replies.length = 0;
  const result = await settle(replyToChannelToolEntry, { parts }, { ...baseContext(), sessionStore: { messages: async () => messages }, topicResourcePort: topic });
  out(`reply ${label}`, { ...result, request: replies[0] ?? null });
}
const aborted = new AbortController();
aborted.abort();
out("reply aborted", await settle(replyToChannelToolEntry, { parts }, { ...baseContext(), abortSignal: aborted.signal }));

// Invalid inputs: the executor's first validation (JSON Schema of the provider definition).
const invalid: [typeof sendMessageToolEntry, unknown][] = [
  [sendMessageToolEntry, { to: "agent_1", message: "m" }],
  [sendMessageToolEntry, { to: "agent_1", summary: "s", message: "m", extra: 1 }],
  [sendMessageToolEntry, { to: 5, summary: "s", message: "m" }],
  [replyToChannelToolEntry, { parts: [] }],
  [replyToChannelToolEntry, {}],
  [replyToChannelToolEntry, { parts: [{ type: "bogus" }] }],
  [replyToChannelToolEntry, { parts: [{ type: "text" }] }],
];
const { prepareInitialToolExecutionInput } = await import(`${P}/core/src/tool/input-normalization.ts`);
for (const [entry, input] of invalid) {
  // As call-runner.ts does it: the runtime schema's issues go along to the first validation.
  const prepared = prepareInitialToolExecutionInput({ entry, input });
  const error = validateInitialModelToolInput(prepared.input, entry, prepared.runtimeValidationIssues);
  const runtime = entry.runtimeInputSchema.safeParse(input);
  out(`invalid ${entry.metadata.name} ${JSON.stringify(input)}`, {
    initial: error ? getInitialInputValidationModelContent(error) ?? error.message : null,
    handler: error ? null : (await settle(entry, prepared.input, { ...baseContext(), sessionStore: { messages: async () => [] }, topicResourcePort: topic })).modelReads,
    runtime: runtime.success ? "ok" : runtime.error.issues.map((issue: { code: string; path: unknown[]; message: string }) => [issue.code, issue.path, issue.message]),
  });
}
