// What the original answers for tool/executor/timeout.ts: the errors of executeWithTimeout
// (timeout, cancel before start, cancel while running) and resolveTimeoutMs.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/timeout_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const t = await import(`${C}/tool/executor/timeout.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const errorFields = (error: { type?: unknown; code?: unknown; message?: unknown; context?: unknown; recoverable?: unknown }) => ({
  type: error.type,
  code: error.code,
  message: error.message,
  context: error.context,
  recoverable: error.recoverable,
});
const entry = (timeout: unknown, metadataTimeoutMs?: number) => ({
  metadata: { name: "Probe", ...(metadataTimeoutMs === undefined ? {} : { timeoutMs: metadataTimeoutMs }) },
  timeout,
  cancellation: { supported: true, cleanup: "bestEffort", userVisibleMessage: "Probe stopped" },
});

const timed = { kind: "timed", defaultMs: 50, allowCallOverride: false };
{
  const controller = new AbortController();
  const deadline = new t.ToolDeadline(50);
  try {
    await t.executeWithTimeout(
      (_input: unknown, context: { abortSignal: AbortSignal }) =>
        new Promise((_, reject) => context.abortSignal.addEventListener("abort", () => reject(new Error("late")))),
      {},
      { abortSignal: controller.signal },
      deadline,
      controller,
      entry(timed),
    );
  } catch (error) {
    const fields = errorFields(error as never);
    show("timeout", { ...fields, context: { ...(fields.context as object), queuedMs: "<ms>" } });
    show("timeout abort reason is the error", controller.signal.reason === error);
  }
}
{
  const controller = new AbortController();
  controller.abort();
  try {
    await t.executeWithTimeout(async () => 1, {}, { abortSignal: controller.signal }, new t.ToolDeadline(50), controller, entry(timed));
  } catch (error) {
    show("cancelled before", errorFields(error as never));
  }
}
{
  const controller = new AbortController();
  const pending = t.executeWithTimeout(
    () => new Promise(() => {}),
    {},
    { abortSignal: controller.signal },
    new t.ToolDeadline(undefined),
    controller,
    entry({ kind: "none" }),
  );
  controller.abort();
  try {
    await pending;
  } catch (error) {
    show("cancelled while running", errorFields(error as never));
  }
}
show("success", await t.executeWithTimeout(async (input: number) => input + 1, 41, { abortSignal: new AbortController().signal }, new t.ToolDeadline(1000), new AbortController(), entry(timed)));

const cases: Array<[string, unknown, unknown, number | undefined]> = [
  ["none", { kind: "none" }, { timeout_ms: 5 }, undefined],
  ["default", { kind: "timed", defaultMs: 250, allowCallOverride: false }, { timeout_ms: 5 }, undefined],
  ["override timeout_ms", { defaultMs: 250, maxMs: 900, allowCallOverride: true, cleanupGraceMs: 6000.7 }, { timeout_ms: 1200.9, timeout: 3 }, undefined],
  ["override timeout", { defaultMs: 250, maxMs: 900, allowCallOverride: true }, { timeout: 0.4 }, undefined],
  ["no override when not allowed", { defaultMs: 250, allowCallOverride: false }, { timeout: 30 }, undefined],
  ["not a record", { defaultMs: 250, allowCallOverride: true }, [1], undefined],
  ["negative grace", { defaultMs: 250, allowCallOverride: false, cleanupGraceMs: -5 }, {}, undefined],
];
for (const [label, policy, input] of cases) {
  show(`resolve ${label}`, t.resolveTimeoutMs(entry(policy, 777), input, 300_000) ?? null);
}
