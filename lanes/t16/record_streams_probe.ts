// Lane t16: records the SessionEvent streams the original's runtime emits for scripted models
// (the cases of lanes/t11/turn_e2e_probe.ts plus the cases of run 2: a tool part scheduled again
// after its error, a permission request and its answer, a steered turn, queued prompts, a manual
// compaction, a model switch, a network failure with stream recovery) and prints them as one
// JSON object { label: SessionEvent[] }. Every id, trace id and timestamp is replaced by a stable
// placeholder (first appearance order), so the fixture never holds a real id.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t16/scratch/home ./x js lanes/t16/record_streams_probe.ts (writes lanes/t16/session_event_streams.json)
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t16/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createTestModelSelection } = await import(`${B}/core/tests/test-model-selection.ts`);
const { createRecordingSubagentSessionStore } = await import(`${B}/core/tests/subagent-test-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { ModelProtocolError } = await import(`${B}/contracts/src/model/index.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const EPOCH = "1970-01-01T00:00:00.000Z";
type Step = {
  text?: string;
  reasoning?: string;
  toolCalls?: { id: string; name: string; input: unknown }[];
  error?: { code: string; message: string };
  // A retryable network reset after visible reasoning (the stream recovery case of the
  // original's tests/runtime-stream-recovery.test.ts), with its two network status events.
  networkReset?: boolean;
  networkStarted?: boolean;
};
type Options = {
  abortMidStream?: boolean;
  prompts?: string[];
  steer?: string;
  queue?: boolean;
  config?: Record<string, unknown>;
  deps?: Record<string, unknown>;
  intent?: Record<string, unknown>;
  // The answer of the compaction summary request (the request whose last message asks for a
  // detailed summary); it does not use a step.
  summary?: string;
};

// Stable placeholders: one table per run, keyed by the original string.
function scrubber() {
  const table = new Map<string, string>();
  const counts = new Map<string, number>();
  const ISO = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?Z$/;
  const KEEP = new Set([SESSION, "call-1", "call-2"]);
  const place = (key: string, value: string) => {
    if (KEEP.has(value)) return value;
    const known = table.get(value);
    if (known) return known;
    const n = (counts.get(key) ?? 0) + 1;
    counts.set(key, n);
    const next = `${key}-${n}`;
    table.set(value, next);
    return next;
  };
  const walk = (value: unknown, key: string): unknown => {
    if (typeof value === "string") {
      if (ISO.test(value)) return EPOCH;
      if (/(^id$|Id$)/.test(key)) return place(key, value);
      return value;
    }
    if (typeof value === "number" && /(timestamp|At$|^duration|Ms$)/.test(key)) return 0;
    if (Array.isArray(value)) return value.map((item) => walk(item, key.endsWith("Ids") ? key.slice(0, -1) : key));
    if (value && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, walk(v, k)]));
    }
    return value;
  };
  return (value: unknown) => walk(JSON.parse(JSON.stringify(value)), "");
}

const streams: Record<string, unknown[]> = {};

async function publishStatus(observation: any, event: Record<string, unknown>) {
  await observation?.invocationContext?.statusSink?.publish({
    attempt: 1,
    maxAttempts: 1,
    providerId: String(observation.model.providerId),
    modelId: String(observation.model.modelId),
    timestamp: new Date().toISOString(),
    traceId: observation.invocationContext?.traceContext?.traceId ?? "trace-probe",
    transport: "sse",
    ...event,
  });
}

async function run(label: string, steps: Step[], options: Options = {}) {
  const store = createRecordingSubagentSessionStore() as Record<string, any>;
  const controller = new AbortController();
  let calls = 0;
  let runtimeRef: Record<string, any> | undefined;
  const modelFactory = createTestModelFactory({
    async *streamText(request: any, observation: any) {
      if (options.summary !== undefined && JSON.stringify(request.messages?.at(-1) ?? "").includes("create a detailed summary")) {
        yield { type: "text_start", id: "sum" };
        yield { type: "text_delta", id: "sum", text: options.summary };
        yield { type: "text_end", id: "sum" };
        yield { type: "finish", finishReason: "stop", usage: { inputTokens: 40, outputTokens: 20 } };
        return;
      }
      calls += 1;
      if (options.steer && calls === 1) await runtimeRef!.steerTurn(options.steer);
      const step = steps[calls - 1] ?? { text: "" };
      if (step.error) throw new ModelProtocolError(step.error.code, step.error.message);
      if (step.networkStarted || step.networkReset) {
        await publishStatus(observation, { requestId: `net-${calls}`, type: "model_request_started" });
      }
      if (step.networkReset) {
        yield { type: "reasoning_start", id: "rsn-failed" };
        yield { type: "reasoning_delta", id: "rsn-failed", text: "unfinished reasoning" };
        const error = Object.assign(new Error("Provider stream failed with ECONNRESET."), {
          code: "model_network_error",
          context: { reason: "network_error", retryable: true },
        });
        await publishStatus(observation, {
          message: error.message,
          reason: "network_error",
          requestId: `net-${calls}`,
          retryable: true,
          type: "model_request_failed",
        });
        throw error;
      }
      if (options.abortMidStream) {
        yield { type: "text_start", id: "txt" };
        yield { type: "text_delta", id: "txt", text: "partial" };
        controller.abort();
        await new Promise((resolve) => setTimeout(resolve, 0));
        throw Object.assign(new Error("aborted"), { name: "AbortError" });
      }
      if (step.reasoning) {
        yield { type: "reasoning_start", id: "rsn" };
        yield { type: "reasoning_delta", id: "rsn", text: step.reasoning };
        yield { type: "reasoning_end", id: "rsn" };
      }
      for (const toolCall of step.toolCalls ?? []) yield { type: "tool_call", toolCall };
      if (step.text) {
        yield { type: "text_start", id: "txt" };
        yield { type: "text_delta", id: "txt", text: step.text };
        yield { type: "text_end", id: "txt" };
      }
      yield {
        type: "finish",
        finishReason: step.toolCalls ? "tool-calls" : "stop",
        usage: { inputTokens: 10, outputTokens: 5 },
      };
    },
  });
  const runtime = createTestAgentRuntime(
    createSessionId(SESSION),
    {
      workingDirectory: "/work/probe",
      titleGeneration: { enabled: false },
      modelStreaming: "on",
      ...(options.config ?? {}),
    },
    { eventStore: createTestSessionEventStore(), sessionStore: store, modelFactory, ...(options.deps ?? {}) },
  ) as Record<string, any>;
  runtimeRef = runtime;
  const seen: unknown[] = [];
  runtime.subscribeEvents({ onSessionEvent: (e: unknown) => { seen.push(e); } });
  if (options.queue) {
    const settled = (options.prompts ?? []).map(
      (input, index) =>
        new Promise((resolve, reject) =>
          runtime.enqueueRuntimeCommand({
            mode: "prompt",
            id: `cmd-${index + 1}`,
            priority: "next",
            createdAt: new Date(0),
            traceContext: { traceId: "trace-queue" },
            input,
            options: { abortSignal: controller.signal },
            resolve,
            reject,
          }),
        ),
    );
    for (const promise of settled) {
      try {
        await promise;
      } catch {
        // The stream of a failed turn is what is recorded.
      }
    }
  } else {
    for (const prompt of options.prompts ?? ["Say hello."]) {
      try {
        await runtime.executeTurn(prompt, undefined, {
          abortSignal: controller.signal,
          ...(options.intent ? { intent: options.intent } : {}),
        });
      } catch {
        // The stream of a failed turn is what is recorded.
      }
    }
  }
  // The prompt the model received (system text, tools) is not read by the reducer: it becomes a
  // count so the fixture stays small.
  const trimmed = seen.map((event: any) =>
    event.type === "model_request"
      ? { ...event, payload: { ...event.payload, messages: event.payload.messages?.length ?? 0, tools: event.payload.tools?.length ?? 0 } }
      : event,
  );
  streams[label] = scrubber()(trimmed) as unknown[];
}

await run("plain", [{ text: "Hello there." }]);
await run("reasoning", [{ reasoning: "Thinking it over.", text: "Hi." }]);
await run("tool", [
  {
    toolCalls: [
      {
        id: "call-1",
        name: "TodoWrite",
        input: { todos: [{ content: "Greet", status: "in_progress", priority: "high" }] },
      },
    ],
  },
  { text: "Done." },
]);
await run("cancel", [{ text: "never" }], { abortMidStream: true });
await run("two", [{ text: "First answer." }, { text: "Second answer." }], { prompts: ["Say hello.", "Say it again."] });
await run("badtool", [
  { toolCalls: [{ id: "call-1", name: "TodoWrite", input: { todos: "not a list" } }] },
  { text: "Sorry." },
]);
await run("ratelimit", [{ error: { code: "model_rate_limited", message: "rate limited" } }, { text: "Recovered." }]);
await run("badrequest", [{ error: { code: "invalid_model_request", message: "bad request" } }, { text: "never" }]);

// Run 2. A tool part scheduled again after its error: the badtool stream with a copy of its
// tool_call_scheduled event (a new event id and sequence number) inserted after tool_call_error.
// The runtime schedules a call id once, so the copy is the only change to a real stream.
{
  const source = streams.badtool as any[];
  const errorAt = source.findIndex((event) => event.type === "tool_call_error");
  const scheduled = source.find((event) => event.type === "tool_call_scheduled");
  const again = { ...scheduled, id: "id-rescheduled", sequenceNumber: source[errorAt].sequenceNumber };
  streams.rescheduled = [...source.slice(0, errorAt + 1), again, ...source.slice(errorAt + 1)];
}
// (a) A permission request and its answer: ExitPlanMode in build mode with plan on (the tool
// that always asks, as in the original's tests/runtime-tool-loop.test.ts; it touches no file),
// a scripted broker that allows it; then one that denies it.
for (const decision of ["allow", "deny"] as const) {
  await run(
    `permission_${decision}`,
    [
      { toolCalls: [{ id: "call-1", name: "ExitPlanMode", input: { plan: "1. Greet\n2. Stop" } }] },
      { text: "Planned." },
    ],
    {
      config: { mode: "build", planEnabled: true },
      deps: { permissionBroker: { requestPermission: async () => ({ decision, reason: "scripted" }) } },
    },
  );
}
// (b) A steered turn and two queued prompts.
await run("steer", [{ text: "Hello." }, { text: "Bye." }], { steer: "Also say bye." });
// A steer queued while the first step calls a tool: the turn takes it in after the tool batch.
await run(
  "steer_tool",
  [
    { toolCalls: [{ id: "call-1", name: "TodoWrite", input: { todos: [{ content: "Greet", status: "pending", priority: "high" }] } }] },
    { text: "Bye." },
  ],
  { steer: "Also say bye." },
);
// A steer the turn never delivers: the stream is cancelled after the steer was queued.
await run("steer_cancel", [{ text: "never" }], { steer: "Also say bye.", abortMidStream: true });
await run("queue", [{ text: "One." }, { text: "Two." }], { queue: true, prompts: ["First.", "Second."] });
// (c) A manual compaction between two turns.
await run("compact", [{ text: "First answer." }, { text: "After compact." }], {
  prompts: ["Say hello.", "/compact", "Go on."],
  summary: "<summary>The user said hello.</summary>",
});
// (d) A model switch carried by the turn's intent (model_selected).
await run("model_selected", [{ text: "Switched." }], {
  intent: { modelSelection: createTestModelSelection("test/selected-model", { reasoningLevel: "high" }) },
});
// (e) A network reset after visible reasoning, then a retry that succeeds (stream recovery and
// the network status events).
await run("network_recovery", [{ networkReset: true }, { networkStarted: true, text: "Recovered answer." }]);
// The tool network rows (network_request_status): WebFetch in yolo mode over a scripted HTTP
// client port that answers without any network (as in the original's
// tests/subagent-explore.test.ts).
{
  const body = new TextEncoder().encode("<html><body><p>Probe page.</p></body></html>");
  await run(
    "webfetch",
    [
      { toolCalls: [{ id: "call-1", name: "WebFetch", input: { url: "https://example.com/probe", prompt: "Summarize." } }] },
      { text: "Fetched." },
    ],
    {
      config: { mode: "yolo" },
      deps: {
        httpClientPort: {
          request: async () => ({
            body,
            bytes: body.byteLength,
            durationMs: 7,
            headers: { "content-type": "text/html; charset=utf-8" },
            status: 200,
            statusText: "OK",
            url: "https://example.com/probe",
          }),
        },
      },
    },
  );
}

const fs = await import("node:fs");
fs.writeFileSync(path.resolve("lanes/t16/session_event_streams.json"), `${JSON.stringify(streams, null, 1)}\n`);
console.log(Object.entries(streams).map(([k, v]) => `${k}:${v.length}`).join(" "));
for (const [k, v] of Object.entries(streams)) {
  console.log(k, [...new Set((v as any[]).map((e) => e.type))].join(","));
}
