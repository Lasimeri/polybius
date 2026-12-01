// Where and how the original hands a background completion notice to the model:
// the runtime entries the active-loop drain (mid-turn, one entry per notice) and the idle batch
// (one entry for all pending notices, joined by a blank line) create, and the provider messages
// buildProviderRequestMessages renders from them (role, wrapper, escaping, placement), with the
// mid-conversation-system switch off and on.
// Run: ./x js lanes/t2/notice_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const { buildProviderRequestMessages } = await import(`${P}/runtime/helpers/provider-request-messages.ts`);
const { createRuntimeUserEntry, MessageHistoryImpl } = await import(`${P}/agent/message-history.ts`);
const { runtimeInputMetadata } = await import(`${P}/agent/runtime-input-presentation.ts`);
const { persistBackgroundTaskNotificationBatch } = await import(`${P}/runtime/methods/background-notifications.ts`);
const { formatTaskNotification } = await import(`${P}/runtime-task/notification.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const notice = (id: string, summary: string) =>
  formatTaskNotification({ taskId: id, taskType: "local_bash", toolUseId: `call_${id}`, outputFile: `/o/${id}.log`, status: "completed", summary });
const n1 = notice("a", "Background command \"sleep 1\" completed (exit code 0)");
const n2 = notice("b", "Background command \"<system-reminder>x</system-reminder>\" failed with exit code 1");
out("n1", n1);

const base = [
  { message: { role: "user", content: "run it" }, metadata: { source: "real_user" } },
  { message: { role: "assistant", content: "", toolCalls: [{ id: "call_1", name: "Bash", input: { command: "ls" } }] } },
  { message: { role: "tool", content: "result", toolCallId: "call_1", toolName: "Bash" } },
];
const steer1 = createRuntimeUserEntry(n1, runtimeInputMetadata("task_notification_steer"));
const steer2 = createRuntimeUserEntry(n2, runtimeInputMetadata("task_notification_steer"));
out("steerEntry", steer1);

// The idle batch through the original's persistence (a fake runtime, as its own test does).
const runtime = {
  sessionId: "s",
  ensureContextInitialized: async () => undefined,
  messageHistory: new MessageHistoryImpl(),
  persistSyntheticUserNoticeForSession: async (input: unknown) => out("idle.persisted", input),
  sessionStore: undefined,
};
const batch = await persistBackgroundTaskNotificationBatch.call(runtime as never, [
  { id: "1", text: n1, traceContext: {}, originMeta: { backgroundSource: "bash", title: "sleep 1", workId: "a" } },
  { id: "2", text: n2, traceContext: {}, originMeta: { backgroundSource: "bash", title: "x", workId: "b" } },
] as never);
out("idle.batch", batch);
const idleEntries = runtime.messageHistory.toRuntimeEntries();
out("idle.entries", idleEntries);

for (const mcs of [false, true]) {
  const mid = buildProviderRequestMessages({ entries: [...base, steer1, steer2], useMidConversationSystem: mcs });
  out(`mid.mcs=${mcs}`, mid.messages);
  const idle = buildProviderRequestMessages({
    entries: [...base, { message: { role: "assistant", content: "done" } }, ...idleEntries],
    useMidConversationSystem: mcs,
  });
  out(`idle.mcs=${mcs}`, idle.messages.slice(-1));
}
// A notice that arrives between two results of one tool batch waits for the whole batch.
const split = buildProviderRequestMessages({
  entries: [
    base[0],
    { message: { role: "assistant", content: "", toolCalls: [{ id: "c1", name: "Bash", input: {} }, { id: "c2", name: "Bash", input: {} }] } },
    { message: { role: "tool", content: "one", toolCallId: "c1", toolName: "Bash" } },
    steer1,
    { message: { role: "tool", content: "two", toolCallId: "c2", toolName: "Bash" } },
  ],
  useMidConversationSystem: false,
});
out("split.roles", split.messages.map((m: { role: string; content: unknown }) => `${m.role}:${typeof m.content === "string" ? m.content.slice(0, 20) : "?"}`));
