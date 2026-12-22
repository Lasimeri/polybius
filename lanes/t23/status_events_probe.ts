// Lane t23 run 2: the ORIGINAL's model network status events, from every site that builds one
// (adapters runner-stream.ts, runner-generate.ts, runner-status.ts, empty-completion-retry.ts),
// with every optional field of the context set. The transport is a stubbed fetch.
// One JSON array per line:
//   ["event", case, event]                 every status event, noise masked
//   ["failure", [mode, status, body kind], {message, ...}]  the thrown error of a rejected request
// Run: ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/status_events_probe.ts
// (writes lanes/t23/status_events_probe.out)
import { writeFileSync } from "node:fs";
const A = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters";
const { TestAiSdkModelAdapter, TestProviderConfigFixture } = await import(`${A}/tests/test-provider-config.ts`);
const { executeAdapterGenerateText, executeAdapterStreamText } = await import(`${A}/tests/test-adapter-model.ts`);
const LOG: string[] = [];
const mask = (text: string) => text
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
  .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>")
  .replace(/"(durationMs|elapsedMs|queuedMs|idleMs|streamMaxIdleMs|timeToFirst[A-Za-z]+Ms)":\d+(\.\d+)?/g, "\"$1\":1");
const say = (row: unknown) => LOG.push(mask(JSON.stringify(row)));
const headers = { "content-type": "text/event-stream", "x-request-id": "provider_1" };
const chunk = (delta: unknown, finish: string | null) => `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`;
const usage = `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })}\n\ndata: [DONE]\n\n`;
const sse = (text: string) => new Response(text, { headers });
const json = (value: unknown, status = 200, extra: Record<string, string> = {}) => new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json", "x-request-id": "provider_1", ...extra } });
const completion = (content: string) => json({ id: "c", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content }, finish_reason: "stop" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } });
const failure = (status: number, extra: Record<string, string> = {}) => json({ error: { message: `scripted ${status}`, type: "scripted_type", code: "scripted_code" } }, status, extra);
const textStream = () => sse(chunk({ role: "assistant", content: "Hi" }, null) + chunk({}, "stop") + usage);
const emptyStream = () => sse(chunk({ role: "assistant", content: "" }, null) + chunk({}, "stop") + usage);
/** Sends one piece, then nothing until the reader gives up. */
const hanging = () => new Response(new ReadableStream({ start(c) { c.enqueue(new TextEncoder().encode(chunk({ role: "assistant", content: "Hi" }, null))); } }), { headers });

type Options = { responses: (() => Response)[]; maxAttempts?: number; idle?: number; request?: Record<string, unknown>; stopAfterText?: boolean };
const call = async (name: string, mode: "stream" | "generate", options: Options, record = true): Promise<unknown> => {
  let n = 0;
  globalThis.fetch = (async (_input: unknown, init?: RequestInit) => {
    init?.signal?.throwIfAborted();
    return options.responses[Math.min(n++, options.responses.length - 1)]();
  }) as never;
  const registry = new TestProviderConfigFixture({ env: {}, providers: { fixture: { kind: "openai-compatible", apiKey: "fake-key", baseURL: "https://provider.example.test/v1", headers: {} } } });
  const adapter = new TestAiSdkModelAdapter({ registry, env: {}, retry: { baseDelayMs: 1, maxDelayMs: 1, jitter: false, maxAttempts: options.maxAttempts ?? 1 }, ...(options.idle ? { streamIdleTimeoutMs: options.idle } : {}) });
  const request = {
    providerId: "fixture", modelId: "m", modelRequestSessionType: "main",
    messages: [{ role: "user", content: "hi" }],
    metadata: { querySource: "main_turn", sessionId: "sess_1", requestId: "req_1", parentSessionId: "sess_0", toolCallId: "call_0", agentName: "agent", skipTranscript: true, turnId: "turn_1", queryId: "query_1", spanId: "span_1", parentSpanId: "span_0", stepIndex: 3 },
    streamRecovery: { attemptId: "a", retryNumber: 1, maxRetries: 3, recoveredFromRequestId: "req_0", anchorId: "anchor" },
    statusSink: { publish: (event: unknown) => { if (record) say(["event", `${mode} ${name}`, event]); } },
    ...options.request,
  } as never;
  try {
    if (mode === "stream") {
      for await (const event of executeAdapterStreamText(adapter, request)) if (options.stopAfterText && (event as { type: string }).type === "text_delta") break;
    } else await executeAdapterGenerateText(adapter, request);
    return undefined;
  } catch (error) { return error; }
};
const admission = (reject: boolean) => ({ modelRequestAdmission: { tryAcquire: () => undefined, acquire: async () => { if (reject) throw new Error("no slot"); return { publish() {}, release() {} }; } } });
for (const mode of ["stream", "generate"] as const) {
  const ok = mode === "stream" ? textStream : () => completion("Hi");
  const empty = mode === "stream" ? emptyStream : () => completion("");
  await call("success", mode, { responses: [ok] });
  await call("retry", mode, { responses: [() => failure(500), ok], maxAttempts: 2 });
  await call("retry after", mode, { responses: [() => failure(429, { "retry-after": "0" }), ok], maxAttempts: 2 });
  await call("rejected", mode, { responses: [() => failure(400)] });
  await call("empty completion", mode, { responses: [empty, ok], maxAttempts: 2 });
  await call("admission", mode, { responses: [ok], request: admission(false) });
  await call("admission refused", mode, { responses: [ok], request: admission(true) });
  await call("network error", mode, { responses: [() => { throw new TypeError("fetch failed"); }] });
}
await call("stalled", "stream", { responses: [hanging], idle: 30 });
await call("consumer closed", "stream", { responses: [hanging], stopAfterText: true });
await call("error in stream", "stream", { responses: [() => sse(chunk({ role: "assistant", content: "Hi" }, null) + `data: ${JSON.stringify({ error: { message: "mid", type: "t", code: "c" } })}\n\n`)] });
// Run 3: the sites whose object literal has its own key order, and the callers' modelCall literals
// (core model.ts, compact-active.ts, compact-summary-model-request.ts).
const zero = () => sse(chunk({ role: "assistant", content: "" }, null) + chunk({}, "odd") + "data: [DONE]\n\n");
const zeroJson = () => json({ id: "c", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content: "" }, finish_reason: "odd" }] });
await call("zero output", "stream", { responses: [zero, textStream], maxAttempts: 2 });
await call("zero output", "generate", { responses: [zeroJson, () => completion("Hi")], maxAttempts: 2 });
await call("consumer closed, boundaries", "stream", { responses: [hanging], stopAfterText: true, request: { preserveProviderStreamBoundaries: true } });
const modelCalls: [string, Record<string, unknown>][] = [
  ["agent step", { actorKind: "main", operation: "agent_step", operationId: "op_1" }],
  ["recovered agent step", { actorKind: "main", operation: "agent_step", operationId: "op_1", callCause: "recovery", attributes: { streamRecoveryNumber: 1 } }],
  ["title", { operation: "session_title_generation", reasoning: { requestedLevel: "low" } }],
  ["compaction", { attributes: { compactionOuterAttempt: 1, compactionTrigger: "auto" }, operation: "context_compaction", operationId: "op_1", callCause: "initial", logicalCallId: "logical_1" }],
  ["compaction fallback", { attributes: { compactionOuterAttempt: 1, compactionTrigger: "auto" }, operation: "context_compaction", operationId: "op_1", callCause: "fallback_replacement", logicalCallId: "logical_2", previousLogicalCallId: "logical_1" }],
];
for (const [name, modelCall] of modelCalls) await call(`call: ${name}`, "stream", { responses: [textStream], request: { modelCall } });

const bodies: [string, (status: number) => Response][] = [
  ["openai error", (status) => failure(status)],
  ["message only", (status) => json({ error: { message: "bad request" } }, status)],
  ["text", (status) => new Response("plain text", { status })],
  ["none", (status) => new Response(null, { status })],
];
const describe = (error: unknown, depth = 0): unknown => {
  if (!(error instanceof Error) || depth > 3) return error === undefined ? undefined : String(error);
  const own = Object.fromEntries(Object.entries(error).filter(([key]) => !["stack", "cause", "requestBodyValues", "responseHeaders"].includes(key)));
  return { name: error.name, message: error.message, ...JSON.parse(JSON.stringify(own)), cause: describe(error.cause, depth + 1) };
};
for (const mode of ["stream", "generate"] as const)
  for (const status of [400, 401, 403, 404, 429, 500])
    for (const [kind, body] of bodies) say(["failure", [mode, status, kind], describe(await call("", mode, { responses: [() => body(status)] }, false))]);
writeFileSync(`${process.cwd()}/lanes/t23/status_events_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows written`); // the key orders: ./x js lanes/t23/key_orders.ts
process.exit(0);
