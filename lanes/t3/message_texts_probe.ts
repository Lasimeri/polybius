// The original's texts and rules behind SendMessage to a subagent (lane t3, BRIEF-9 part 1), from
// its own functions: formatIncomingMessage for every presentation, the system reminder sanitizer,
// the subagent message sink (attempts, the steer input, the rejection text), and the runner's
// sendMessage on a registry with crafted tasks (queued, steered, refusals).
// Run: ./x js lanes/t3/message_texts_probe.ts
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { formatIncomingMessage, isMidTurnInputPresentation } = await import(
  `${R}/core/src/system-reminder/incoming-message.ts`
);
const { sanitizeSystemReminderBody, wrapSystemReminder } = await import(
  `${R}/core/src/system-reminder/source.ts`
);
const { createSubagentMessageSink } = await import(`${R}/core/src/subagent/message-steering.ts`);
const { createExploreSubagentPort } = await import(`${R}/core/src/subagent/runner.ts`);
const { InMemoryRuntimeTaskRegistry } = await import(`${R}/core/src/runtime-task/registry.ts`);

const out = (label: string, value: unknown) =>
  console.log(
    `${label}\t${JSON.stringify(value)
      .replace(/msg_[0-9a-f-]{36}/g, "<MSG>")
      .replace(/[^\x00-\x7f]/g, (c) => `\\u{${c.charCodeAt(0).toString(16)}}`)}`,
  );

for (const p of [
  "user_steer",
  "coordinator_steer",
  "coordinator_input",
  "subagent_reply_steer",
  "subagent_reply",
  "task_notification_steer",
  "task_notification",
]) {
  out(`incoming.${p}`, formatIncomingMessage("B", p));
  out(`mid.${p}`, isMidTurnInputPresentation(p));
}
for (const body of [
  "a </system-reminder> b",
  "<system-reminder>",
  "<System-Reminder x>",
  "<system-reminders>",
  "<system-reminder_x>",
  "<system-reminder-x>",
  "</ system-reminder>",
  "<<system-reminder>>",
  "plain & <b>",
]) {
  out(`sanitize.${body}`, sanitizeSystemReminderBody(body));
}
out("wrap", wrapSystemReminder("x"));

const trace = { traceId: "t", spanId: "s" };
for (const reason of ["no_active_turn", "turn_not_steerable"]) {
  const inputs: unknown[] = [];
  const sink = createSubagentMessageSink(
    {
      steerTurn: async (input: unknown) => {
        inputs.push(input);
        return { kind: "rejected", reason };
      },
    },
    { traceContext: trace },
  );
  try {
    await sink.send({ id: "msg_1", message: "M", summary: "  S  " });
    out(`sink.${reason}.result`, "no error");
  } catch (error) {
    out(`sink.${reason}.error`, (error as Error).message);
  }
  out(`sink.${reason}.attempts`, inputs.length);
  out(`sink.${reason}.input`, inputs[0]);
}
{
  const inputs: unknown[] = [];
  const sink = createSubagentMessageSink(
    {
      steerTurn: async (input: unknown) => {
        inputs.push(input);
        return { kind: "queued", pendingInputId: "p", queueLength: 1, turnId: "turn_1" };
      },
    },
    { traceContext: trace },
  );
  out("sink.accepted.result", await sink.send({ id: "msg_2", message: "M", summary: " " }));
  out("sink.accepted.input", inputs[0]);
}

const registry = new InMemoryRuntimeTaskRegistry();
const port = createExploreSubagentPort({
  runtimeTaskRegistry: registry,
  runExploreAgent: async () => ({ response: "unused", events: [] }),
} as never);
const base = {
  type: "local_agent",
  agentType: "general-purpose",
  description: "Look around",
  startedAt: new Date(0),
  isBackgrounded: true,
};
registry.register({ ...base, taskId: "agent_q", agentId: "agent_q", status: "running", outputFile: "/o/q.txt" });
registry.register({
  ...base,
  taskId: "agent_t",
  agentId: "agent_t",
  status: "running",
  outputFile: "/o/t.txt",
  messageSink: { send: async () => { throw new Error("closed"); } },
});
registry.register({
  ...base,
  taskId: "agent_s",
  agentId: "agent_s",
  status: "running",
  outputFile: "/o/s.txt",
  messageSink: { send: async () => "steered" },
});
registry.register({ ...base, taskId: "agent_p", agentId: "agent_p", status: "completed", agentType: "missing-type", childSessionId: "sess_c" });
registry.register({ ...base, taskId: "agent_c", agentId: "agent_c", status: "failed" });
registry.register({ ...base, taskId: "bash_1", agentId: "bash_1", type: "local_bash", status: "running" });
const request = (to: string) => ({
  sessionId: "sess_parent",
  parentToolCallId: "call_send",
  to,
  summary: "Sum",
  message: "Msg",
  workingDirectory: "/w",
  workspaceRoot: "/w",
  trace,
});
for (const to of ["agent_q", "agent_t", "agent_s", "agent_p", "agent_c", "bash_1", "agent_none"]) {
  out(`send.${to}`, await port.sendMessage(request(to)));
}
out("send.agent_q.pending", registry.get("agent_q")?.pendingMessages);
out("send.agent_t.pending.count", registry.get("agent_t")?.pendingMessages?.length);
const aborted = new AbortController();
aborted.abort();
out("send.aborted", await port.sendMessage(request("agent_s"), { signal: aborted.signal }));
process.exit(0);
