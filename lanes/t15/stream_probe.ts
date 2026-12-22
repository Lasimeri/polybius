// What the ORIGINAL model adapter yields from `Model.streamText` against a scripted
// OpenAI-compatible server on 127.0.0.1 (port chosen by the system), for six cases. The Rust test
// `model::runner::tests` serves the same bodies and compares event for event.
// Run: HOME=lanes/t15/scratch ./x js lanes/t15/stream_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const { AiSdkModelAdapter } = await import(`${B}/apps/zcode-cli/packages/adapters/src/model/runner.ts`);
const P = await import(`${B}/packages/provider/src/index.ts`);

const sse = (chunks: unknown[], done = true) =>
  chunks.map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + (done ? "data: [DONE]\n\n" : "");
const chunk = (delta: unknown, finish: string | null = null) => ({
  id: "chatcmpl-probe", object: "chat.completion.chunk", created: 1, model: "probe-model",
  choices: [{ index: 0, delta, finish_reason: finish }],
});
const usage = {
  id: "chatcmpl-probe", object: "chat.completion.chunk", created: 1, model: "probe-model",
  choices: [], usage: { prompt_tokens: 3, completion_tokens: 2, total_tokens: 5 },
};

const CASES: Record<string, { status: number; type: string; body: string }> = {
  text: { status: 200, type: "text/event-stream", body: sse([
    chunk({ role: "assistant", content: "Hello" }), chunk({ content: " world" }), chunk({}, "stop")]) },
  tool: { status: 200, type: "text/event-stream", body: sse([
    chunk({ role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function",
      function: { name: "get_weather", arguments: "{\"city\":" } }] }),
    chunk({ tool_calls: [{ index: 0, function: { arguments: "\"Paris\"}" } }] }),
    chunk({}, "tool_calls")]) },
  reasoning: { status: 200, type: "text/event-stream", body: sse([
    chunk({ role: "assistant", reasoning_content: "think" }), chunk({ content: "ok" }),
    chunk({}, "stop")]) },
  usage: { status: 200, type: "text/event-stream", body: sse([
    chunk({ role: "assistant", content: "hi" }), chunk({}, "stop"), usage]) },
  http500: { status: 500, type: "application/json",
    body: JSON.stringify({ error: { message: "boom", type: "server_error" } }) },
  cut: { status: 200, type: "text/event-stream", body: sse([
    chunk({ role: "assistant", content: "partial" })], false) },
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
    return new Response(c.body, { status: c.status, headers: { "content-type": c.type } });
  },
});

const ok = (r: { ok: boolean; config?: unknown; issues?: unknown }) => {
  if (!r.ok) throw new Error(`incomplete config: ${JSON.stringify(r.issues)}`);
  return r.config;
};
const providerConfig = (base: string) => ok(P.createRegistryProviderConfig(P.parseProviderConfig({
  access: { type: "api-key", apiKey: "probe-dummy-key" },
  api: { type: "openai-chat-completions", baseUrl: base },
  group: "standard-personal",
  builtinModelIds: [],
  personalModelIds: [],
  visibility: "visible",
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
      ...(name === "tool" ? { tools } : {}),
    })) {
      console.log(`EVENT\t${JSON.stringify(event)}`);
    }
    console.log("END");
  } catch (error) {
    const e = error as { name?: string; code?: string; message?: string; context?: Record<string, unknown> };
    const c = e.context ?? {};
    console.log(`ERROR\t${JSON.stringify({ code: e.code, message: e.message, reason: c.reason,
      retryable: c.retryable, statusCode: c.statusCode, source: c.source, errorPhase: c.errorPhase,
      attempt: c.attempt, maxAttempts: c.maxAttempts })}`);
  }
  console.log(`HITS\t${hits[name] ?? 0}`);
}
server.stop(true);
