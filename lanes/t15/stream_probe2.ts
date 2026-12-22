// The second stream probe of the ORIGINAL model adapter (Model.streamText against a scripted
// OpenAI-compatible server on 127.0.0.1): an SSE business error frame after a text frame in
// the same chunk, two tool calls in one answer, tool arguments in four pieces, an HTTP 429 with
// `retry-after: 0`, an HTTP 400, and a stream whose first chunk is an error object. The Rust
// test `model::runner::tests::more_stream_cases_equal_the_original` compares line for line.
// Run: HOME=lanes/t15/scratch ./x js lanes/t15/stream_probe2.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const { AiSdkModelAdapter } = await import(`${B}/apps/zcode-cli/packages/adapters/src/model/runner.ts`);
const P = await import(`${B}/packages/provider/src/index.ts`);

const sse = (frames: string[]) => frames.join("");
const data = (c: unknown) => `data: ${JSON.stringify(c)}\n\n`;
const chunk = (delta: unknown, finish: string | null = null) => ({
  id: "chatcmpl-probe", object: "chat.completion.chunk", created: 1, model: "probe-model",
  choices: [{ index: 0, delta, finish_reason: finish }],
});
const call = (index: number, id: string | undefined, name: string | undefined, args: string) => ({
  index, ...(id ? { id, type: "function" } : {}),
  function: { ...(name ? { name } : {}), arguments: args } });
const DONE = "data: [DONE]\n\n";

const CASES: Record<string, { status: number; type: string; body: string; headers?: Record<string, string> }> = {
  "sse-business-error": { status: 200, type: "text/event-stream", body: sse([
    data(chunk({ role: "assistant", content: "Hello" })),
    `event: error\ndata: ${JSON.stringify({ error: { code: "1302", message: "Rate limit reached" } })}\n\n`]) },
  "tool-two": { status: 200, type: "text/event-stream", body: sse([
    data(chunk({ role: "assistant", tool_calls: [call(0, "call_1", "get_weather", "{\"city\":\"Paris\"}")] })),
    data(chunk({ tool_calls: [call(1, "call_2", "get_weather", "{\"city\":\"Rome\"}")] })),
    data(chunk({}, "tool_calls")), DONE]) },
  "tool-pieces": { status: 200, type: "text/event-stream", body: sse([
    data(chunk({ role: "assistant", tool_calls: [call(0, "call_1", "get_weather", "{\"ci")] })),
    data(chunk({ tool_calls: [call(0, undefined, undefined, "ty\":")] })),
    data(chunk({ tool_calls: [call(0, undefined, undefined, "\"Par")] })),
    data(chunk({ tool_calls: [call(0, undefined, undefined, "is\"}")] })),
    data(chunk({}, "tool_calls")), DONE]) },
  http429: { status: 429, type: "application/json", headers: { "retry-after": "0" },
    body: JSON.stringify({ error: { message: "slow down", type: "rate_limit_error" } }) },
  http400: { status: 400, type: "application/json",
    body: JSON.stringify({ error: { message: "bad request", type: "invalid_request_error" } }) },
  "error-first": { status: 200, type: "text/event-stream", body: sse([
    data({ error: { message: "upstream failed", type: "server_error" } }), DONE]) },
};

const hits: Record<string, number> = {};
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(req) {
    const name = new URL(req.url).pathname.split("/")[1] ?? "";
    hits[name] = (hits[name] ?? 0) + 1;
    const c = CASES[name];
    if (!c) return new Response("no case", { status: 404 });
    return new Response(c.body, { status: c.status, headers: { "content-type": c.type, ...(c.headers ?? {}) } });
  },
});

const ok = (r: { ok: boolean; config?: unknown; issues?: unknown }) => {
  if (!r.ok) throw new Error(`incomplete config: ${JSON.stringify(r.issues)}`);
  return r.config;
};
const providerConfig = (base: string) => ok(P.createRegistryProviderConfig(P.parseProviderConfig({
  access: { type: "api-key", apiKey: "probe-dummy-key" },
  api: { type: "openai-chat-completions", baseUrl: base },
  group: "standard-personal", builtinModelIds: [], personalModelIds: [], visibility: "visible",
})));
const modelConfig = ok(P.createRegistryModelConfig(P.parseModelConfig({
  enabled: true,
  properties: {
    requiresMfjsToolSchema: false, contextWindow: 200000,
    inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false,
      supportsAudio: false, supportsPdf: false },
    outputFormat: { supportsText: true }, supportsToolCall: true, supportsJsonSchemaOutput: false,
    supportsNativeWebSearch: false, supportsMidConversationSystem: true,
  },
  optionSpecs: {
    reasoningLevel: { values: ["disabled"], map: "{}" },
    maxOutputTokens: { max: 1000000, map: "{\"max_completion_tokens\": maxOutputTokens}" },
  },
})));

const adapter = new AiSdkModelAdapter({
  env: {},
  retry: { maxAttempts: 2, baseDelayMs: 0, maxDelayMs: 0, backoffFactor: 1, jitter: false },
  streamIdleTimeoutMs: 10000,
});
const tools = [{ name: "get_weather", description: "Weather of a city.",
  inputSchema: { type: "object", properties: { city: { type: "string" } }, required: ["city"] } }];

for (const name of Object.keys(CASES)) {
  const model = adapter.createModel({
    providerId: "probe", modelId: "probe-model",
    providerConfig: providerConfig(`http://127.0.0.1:${server.port}/${name}/v1`),
    modelConfig, options: { maxOutputTokens: 1000, reasoningLevel: "disabled" },
  });
  console.log(`CASE\t${name}`);
  try {
    for await (const event of model.streamText({
      messages: [{ role: "user", content: "hi" }],
      ...(name.startsWith("tool") ? { tools } : {}),
    })) {
      console.log(`EVENT\t${JSON.stringify(event)}`);
    }
    console.log("END");
  } catch (error) {
    const e = error as { code?: string; message?: string; context?: Record<string, unknown> };
    const c = e.context ?? {};
    console.log(`ERROR\t${JSON.stringify({ code: e.code, message: e.message, reason: c.reason,
      retryable: c.retryable, statusCode: c.statusCode, source: c.source, errorPhase: c.errorPhase,
      attempt: c.attempt, maxAttempts: c.maxAttempts })}`);
  }
  console.log(`HITS\t${hits[name] ?? 0}`);
}
server.stop(true);
