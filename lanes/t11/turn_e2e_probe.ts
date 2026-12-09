// Ninth run of lane t11: pins the expected values of the end to end turn tests of turn.rs.
// Builds the original's runtime with its own test fixture (createTestAgentRuntime over the
// in-memory event store and the original's recording session store), a scripted model, runs
// executeTurn and prints one "label<TAB>json" per line. Ids are replaced by stable placeholders.
// Run (HOME is a scratch directory, nothing of the user's is read or written):
//   HOME=$PWD/lanes/t11/scratch/home ./x js lanes/t11/turn_e2e_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t11/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createRecordingSubagentSessionStore } = await import(`${B}/core/tests/subagent-test-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);

const SESSION = "00000000-0000-4000-8000-000000000001";
const out = (label: string, value: unknown) =>
  console.log(`${label}\t${JSON.stringify(value === undefined ? "<undefined>" : value)}`);

const { ModelProtocolError } = await import(`${B}/contracts/src/model/index.ts`);
type Step = {
  text?: string;
  toolCalls?: { id: string; name: string; input: unknown }[];
  error?: { code: string; message: string };
};

// A message the model received: [role, text of each content block] (system text by length).
const summarize = (m: any) => {
  const blocks = typeof m.content === "string" ? [{ type: "text", text: m.content }] : m.content ?? [];
  const texts = blocks.map((b: any) =>
    b.type === "text" ? (m.role === "system" ? `system:${b.text.length}` : b.text) : b.type,
  );
  const calls = (m.toolCalls ?? []).map((c: any) => `call:${c.name}`);
  return [m.role, ...texts, ...calls];
};

// Ids in a printed value become placeholders (an id is never printed).
const scrub = (value: unknown) =>
  JSON.parse(
    JSON.stringify(value ?? null)
      .replace(/pending_turn_[A-Za-z0-9_-]+/g, "<pending-input-id>")
      .replace(/turn_[A-Za-z0-9-]{6,}/g, "<turn-id>"),
  );

async function run(
  label: string,
  steps: Step[],
  abortMidStream: boolean,
  prompts?: string[],
  steer?: string,
) {
  const store = createRecordingSubagentSessionStore() as Record<string, any>;
  const controller = new AbortController();
  const requests: unknown[] = [];
  let runtimeRef: Record<string, any> | undefined;
  const modelFactory = createTestModelFactory({
    async *streamText(request: any) {
      requests.push(request);
      if (steer && requests.length === 1) {
        // Case (e): a second input steered in while the first stream is open.
        out(`${label}.steer`, scrub(await runtimeRef!.steerTurn(steer)));
      }
      const step = steps[requests.length - 1] ?? { text: "" };
      if (step.error) throw new ModelProtocolError(step.error.code, step.error.message);
      if (abortMidStream) {
        yield { type: "text_start", id: "txt" };
        yield { type: "text_delta", id: "txt", text: "partial" };
        controller.abort();
        await new Promise((resolve) => setTimeout(resolve, 0));
        throw Object.assign(new Error("aborted"), { name: "AbortError" });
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
    { workingDirectory: "/work/probe", titleGeneration: { enabled: false }, modelStreaming: "on" },
    { eventStore: createTestSessionEventStore(), sessionStore: store, modelFactory },
  ) as Record<string, any>;
  runtimeRef = runtime;
  const seen: string[] = [];
  runtime.subscribeEvents({ onSessionEvent: (e: { type: string }) => { seen.push(e.type); } });
  if (label === "queue") {
    // Case (h): two prompt commands enqueued back to back, drained in order.
    const settled = (prompts ?? []).map(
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
    for (const [index, promise] of settled.entries()) {
      try {
        const result: any = await promise;
        out(`${label}.${index}.response`, result.response);
        out(`${label}.${index}.projection`, [result.projection.turnCount, result.projection.totalTokenCount]);
      } catch (error) {
        const e = error as { name?: string; message?: string; code?: string };
        out(`${label}.${index}.thrown`, [e.name ?? null, e.message ?? null, e.code ?? null]);
      }
    }
  } else
  for (const [index, prompt] of (prompts ?? ["Say hello."]).entries()) {
    await turn(prompts ? `${label}.${index}` : label, prompt);
  }
  if (prompts || steer) {
    requests.forEach((request: any, index) => out(`${label}.request${index}`, request.messages.map(summarize)));
  }
  await report(label);

  async function turn(label: string, prompt: string) {
  try {
    const result = await runtime.executeTurn(prompt, undefined, { abortSignal: controller.signal });
    out(`${label}.result.response`, result.response);
    out(`${label}.result.usage`, result.usage ?? null);
    out(`${label}.result.keys`, Object.keys(result).sort());
    out(`${label}.result.ids`, [typeof result.turnId, typeof result.traceId]);
    out(`${label}.result.events`, result.events.map((e: { type: string }) => e.type));
    const p = result.projection;
    out(`${label}.result.projection`, [p.status, p.mode, p.turnCount, p.totalTokenCount, p.contextUsed, p.currentTurnId === result.turnId]);
  } catch (error) {
    const e = error as { name?: string; message?: string; code?: string };
    out(`${label}.thrown`, [e.name ?? null, e.message ?? null, e.code ?? null]);
    if (process.env.PROBE_DEBUG) {
      let c: any = (error as any).cause;
      while (c) { console.log("CAUSE", c?.name, c?.message, String(c?.stack).split("\n").slice(1, 5).join(" | ")); c = c.cause; }
      console.log("STACK", String((error as any).stack).split("\n").slice(0, 6).join(" | "));
    }
  }
  }

  async function report(label: string) {
  out(`${label}.requests`, requests.length);
  out(`${label}.event_types`, seen);
  const messages = await store.messages({ sessionID: createSessionId(SESSION) });
  out(
    `${label}.messages`,
    messages.map((m: any) => ({
      role: m.info.role,
      parts: m.parts.map((part: any) =>
        part.type === "text"
          ? `text:${part.text}`
          : part.type === "tool"
            ? `tool:${part.tool}:${part.state.status}:${JSON.stringify(part.state.output ?? null)}`
            : part.type,
      ),
    })),
  );
  out(`${label}.todos`, await store.readTodos({ sessionID: createSessionId(SESSION) }));
  }
}

await run("plain", [{ text: "Hello there." }], false);
await run(
  "tool",
  [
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
  ],
  false,
);
await run("cancel", [{ text: "never" }], true);
// Tenth run, case (d): two prompts in a row on one runtime.
await run("two", [{ text: "First answer." }, { text: "Second answer." }], false, ["Say hello.", "Say it again."]);
// Case (e): a steered turn.
await run("steer", [{ text: "Hello." }, { text: "Bye." }], false, undefined, "Also say bye.");
// Case (f): a tool call with invalid input, then an answer.
await run(
  "badtool",
  [{ toolCalls: [{ id: "call-1", name: "TodoWrite", input: { todos: "not a list" } }] }, { text: "Sorry." }],
  false,
  ["Say hello."],
);
// Case (g): a model error, retryable (rate limited) once then success; and non-retryable.
await run(
  "ratelimit",
  [{ error: { code: "model_rate_limited", message: "rate limited" } }, { text: "Recovered." }],
  false,
  ["Say hello."],
);
await run(
  "badrequest",
  [{ error: { code: "invalid_model_request", message: "bad request" } }, { text: "never" }],
  false,
  ["Say hello."],
);
// Case (h): two queued prompt commands.
await run("queue", [{ text: "One." }, { text: "Two." }], false, ["First.", "Second."]);
