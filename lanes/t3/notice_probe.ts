// Where the original's request projection puts a background completion notice relative to the
// turn's other reminders (plan mode, TodoWrite), the tool results and a steered user input, for
// the mid-turn drain (`task_notification_steer`, one entry per notice) and the idle batch turn
// (`task_notification`, persisted before the turn starts); mid-conversation system messages off
// (the screen's case) and on. Also what the reminder rules count of a notice entry.
// Run: ./x js lanes/t3/notice_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const { buildProviderRequestMessages } = await import(`${P}/runtime/helpers/provider-request-messages.ts`);
const { createRuntimeUserEntry, systemReminderAttachmentEntry, realUserRuntimeMetadata } = await import(
  `${P}/agent/message-history.ts`
);
const { runtimeInputMetadata } = await import(`${P}/agent/runtime-input-presentation.ts`);
const reminders = await import(`${P}/runtime/helpers/runtime-reminders.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const short = (messages: { role: string; content: unknown }[]) =>
  messages.map((m) => {
    const text =
      typeof m.content === "string"
        ? m.content
        : Array.isArray(m.content)
          ? (m.content as { type: string; text?: string }[])
              .map((p) => (p.type === "text" ? p.text : `[${p.type}]`))
              .join("|")
          : "?";
    const tag = text.includes("<task-notification>")
      ? "NOTICE"
      : text.includes("Plan mode is active")
        ? "PLAN"
        : text.includes("TodoWrite")
          ? "TODO"
          : text.slice(0, 12);
    const parts = Array.isArray(m.content) ? `x${(m.content as unknown[]).length}` : "";
    return `${m.role}:${tag}${parts}`;
  });

const notice = "<task-notification>\n<task-id>a</task-id>\n<status>completed</status>\n</task-notification>";
const prompt = { message: { role: "user", content: "run it" }, metadata: realUserRuntimeMetadata() };
const call = { message: { role: "assistant", content: "", toolCalls: [{ id: "c1", name: "Bash", input: {} }] } };
const result = { message: { role: "tool", content: "result", toolCallId: "c1", toolName: "Bash" } };
const plan = systemReminderAttachmentEntry("runtime_mode", "Plan mode is active. x");
const todo = systemReminderAttachmentEntry("todo_reminder", "The TodoWrite tool hasn't been used recently. x");
const steer = createRuntimeUserEntry(notice, runtimeInputMetadata("task_notification_steer"));
const steer2 = createRuntimeUserEntry(notice + "2", runtimeInputMetadata("task_notification_steer"));
const idle = createRuntimeUserEntry(notice, runtimeInputMetadata("task_notification"));
const feedback = { message: { role: "user", content: "change the plan" }, metadata: realUserRuntimeMetadata() };
const answer = { message: { role: "assistant", content: "done" } };

const cases: Record<string, unknown[]> = {
  "prompt.reminders": [answer, prompt, plan, todo],
  "mid.notice.reminders": [prompt, call, result, steer, plan, todo],
  "mid.two.notices.reminder": [prompt, call, result, steer, steer2, plan],
  "mid.feedback.notice.reminder": [prompt, call, result, feedback, steer, plan],
  "mid.notice.only": [prompt, call, result, steer],
  "idle.notice.reminders": [prompt, answer, idle, plan, todo],
  "idle.notice.only": [prompt, answer, idle],
  "idle.then.call": [prompt, answer, idle, plan, call, result, steer2],
};
for (const mcs of [false, true]) {
  for (const [name, entries] of Object.entries(cases)) {
    const built = buildProviderRequestMessages({ entries: entries as never, useMidConversationSystem: mcs });
    out(`${name}.mcs=${mcs}`, short(built.messages));
  }
}
// The rules: a notice entry is neither a real user turn nor a reminder of either kind.
out("notice.metadata.steer", steer.metadata);
out("notice.metadata.idle", idle.metadata);
const planOn = (entries: unknown[]) =>
  reminders.buildRuntimeModeReminderBody(entries as never, "plan", true) !== null;
out("plan.after.reminder.then.5.notices", planOn([prompt, plan, ...Array(5).fill(idle)]));
out("plan.after.reminder.then.5.prompts", planOn([plan, ...Array(5).fill(prompt)]));
out("plan.after.reminder.then.4.prompts", planOn([plan, ...Array(4).fill(prompt)]));
const todoDue = (entries: unknown[]) => reminders.shouldBuildTodoReminder(entries as never);
out("todo.10.answers", todoDue(Array(10).fill(answer)));
out("todo.9.answers.10.notices", todoDue([...Array(9).fill(answer), ...Array(10).fill(steer)]));
