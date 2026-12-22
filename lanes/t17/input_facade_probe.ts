// The runtime calls the original's input facade makes on a recording fake runtime.
// Run (from the repository root): HOME=$PWD/lanes/t17/scratch/home ./x js lanes/t17/input_facade_probe.ts
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
Bun.plugin({
  setup(build) {
    build.module("node:sea", () => ({
      exports: { isSea: () => false, getAsset: () => undefined, getRawAsset: () => undefined },
      loader: "object",
    }));
  },
});
const { createInputFacade } = await import(`${ROOT}/apps/zcode-cli/packages/bootstrap/src/app/input-facade.ts`);

const calls: unknown[] = [];
function clean(value: any): any {
  if (value === undefined) return undefined;
  const out: Record<string, unknown> = {};
  for (const [key, item] of Object.entries(value ?? {})) {
    if (item === undefined) continue;
    if (key === "abortSignal") out[key] = { aborted: (item as AbortSignal).aborted };
    else if (key === "traceContext") out[key] = (item as any).traceId;
    else if (typeof item === "function") out[key] = "fn";
    else out[key] = item;
  }
  return out;
}
let admission: "started" | "queued" = "started";
const runtime = {
  getProjectId: () => "proj_p",
  subscribeEvents: (sink: unknown) => { calls.push(["subscribeEvents"]); return () => calls.push(["unsubscribe"]); },
  executeTurn: async (input: string, attachments: unknown, options: unknown) => {
    calls.push(["executeTurn", input, attachments ?? null, clean(options)]);
    return { response: "ok", turnId: "turn_1" };
  },
  admitPrompt: async (input: string, attachments: unknown, options: unknown) => {
    calls.push(["admitPrompt", input, attachments ?? null, clean(options)]);
    return admission === "started"
      ? { kind: "started", turnId: "turn_1", completion: Promise.resolve({ response: "ok", turnId: "turn_1" }) }
      : { kind: "queued", pendingInputId: "pi_1", queueLength: 1, turnId: "turn_1" };
  },
  steerTurn: async (input: unknown) => {
    calls.push(["steerTurn", clean(input)]);
    return { kind: "queued", pendingInputId: "pi_2", queueLength: 2, turnId: "turn_1" };
  },
  enqueueDeferredInput: async (input: unknown) => {
    calls.push(["enqueueDeferredInput", clean(input)]);
    return { kind: "queued", pendingInputId: "pi_3", queueLength: 3, turnId: "turn_1" };
  },
};
const facade = createInputFacade({
  logger: { warn() {}, info() {}, debug() {}, error() {} },
  prepareUserExecutionBoundary: async () => { calls.push(["prepareUserExecutionBoundary"]); },
  runtime,
  sessionId: "ses_s",
  traceContext: { traceId: "trace_default" },
});
const trace = { traceId: "trace_call" };

await facade.submitPrompt("hello", { inputId: "in_1", traceContext: trace });
console.log(`submit\t${JSON.stringify(calls.splice(0))}`);

admission = "queued";
console.log(`send-busy-result\t${JSON.stringify(await facade.sendInput("second", { inputId: "in_2", onEvent: () => {} }))}`);
console.log(`send-busy\t${JSON.stringify(calls.splice(0))}`);

await facade.steerTurn("guide me", { inputId: "in_3", delivery: "guide", expectedTurnId: "turn_1" });
console.log(`steer\t${JSON.stringify(calls.splice(0))}`);

const controller = new AbortController();
controller.abort();
await facade.submitPrompt({ text: "stop" }, { inputId: "in_4", abortSignal: controller.signal });
console.log(`cancel\t${JSON.stringify(calls.splice(0))}`);
