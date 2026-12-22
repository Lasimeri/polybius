// What the ORIGINAL model adapter returns from `Model.generateText` against a scripted
// OpenAI-compatible server on 127.0.0.1 (port chosen by the system), for five cases. The Rust test
// `model::runner::tests::generate_text_runs_against_a_scripted_server_like_the_original` serves
// the same bodies and compares line for line.
// Run: HOME=lanes/t15/scratch ./x js lanes/t15/generate_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const { AiSdkModelAdapter } = await import(`${B}/apps/zcode-cli/packages/adapters/src/model/runner.ts`);
const P = await import(`${B}/packages/provider/src/index.ts`);

const completion = (message: unknown, finish: string, usage?: unknown) => JSON.stringify({
  id: "chatcmpl-probe", object: "chat.completion", created: 1, model: "probe-model",
  choices: [{ index: 0, message, finish_reason: finish }],
  ...(usage ? { usage } : {}),
});

const CASES: Record<string, { status: number; type: string; body: string }> = {
  text: { status: 200, type: "application/json",
    body: completion({ role: "assistant", content: "Hello world" }, "stop") },
  tool: { status: 200, type: "application/json",
    body: completion({ role: "assistant", content: null, tool_calls: [{ id: "call_1",
      type: "function", function: { name: "get_weather", arguments: "{\"city\":\"Paris\"}" } }] },
      "tool_calls") },
  usage: { status: 200, type: "application/json",
    body: completion({ role: "assistant", content: "hi" }, "stop",
      { prompt_tokens: 3, completion_tokens: 2, total_tokens: 5 }) },
  http500: { status: 500, type: "application/json",
    body: JSON.stringify({ error: { message: "boom", type: "server_error" } }) },
  malformed: { status: 200, type: "application/json", body: "{\"id\":\"chatcmpl-probe\",\"choices\":[" },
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
    const result = await model.generateText({
      messages: [{ role: "user", content: "hi" }],
      ...(name === "tool" ? { tools } : {}),
    });
    console.log(`RESULT\t${JSON.stringify(result)}`);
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
