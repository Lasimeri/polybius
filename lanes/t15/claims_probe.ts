// Pins three claims of earlier runs against the ORIGINAL:
// (a) the SSE business-error transform: a body whose ONE chunk holds a text frame and then an
//     error frame, read through Model.streamText against a scripted server on 127.0.0.1;
// (b) the provider tool toAiSdkTools builds for a native WebSearch contract (anthropic);
// (c) createModelOptionMapFetch: the errors for malformed JSON bodies and a non-text body.
// Run: HOME=lanes/t15/scratch ./x js lanes/t15/claims_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const M = `${B}/apps/zcode-cli/packages/adapters/src/model`;
const { AiSdkModelAdapter } = await import(`${M}/runner.ts`);
const { toAiSdkTools } = await import(`${M}/tool-transform.ts`);
const { createModelOptionMapFetch } = await import(`${M}/model-option-map-fetch.ts`);
const P = await import(`${B}/packages/provider/src/index.ts`);

// (b)
const tools = toAiSdkTools(
  [{ name: "WebSearch", description: "d", inputSchema: { type: "object" },
     providerNative: { logicalName: "WebSearch", args: { maxUses: 3, allowedDomains: ["a.example"] } } }],
  { providerKind: "anthropic", supportsNativeWebSearch: true },
);
const ws = tools.WebSearch as Record<string, unknown>;
console.log(`TOOL\t${JSON.stringify({ type: ws.type, id: ws.id, args: ws.args,
  inputSchema: (ws.inputSchema as { jsonSchema?: unknown })?.jsonSchema,
  keys: Object.keys(ws).sort() })}`);
const { asSchema } = await import(`${B}/node_modules/ai/dist/index.mjs`);
console.log(`TOOLSCHEMA\t${JSON.stringify(await asSchema(ws.inputSchema).jsonSchema)}`);

// (d) system-message-compat
const { normalizeOpenAiCompatibleSystemMessages } = await import(`${M}/system-message-compat.ts`);
console.log(`SYSTEM\t${JSON.stringify(normalizeOpenAiCompatibleSystemMessages([
  { role: "system", content: "A", providerId: "p" },
  { role: "system", content: [{ type: "text", text: "B" }], cacheControl: { type: "ephemeral" } },
  { role: "user", content: "hi" },
  { role: "system", content: "late" },
]))}`);
console.log(`SYSTEM\t${JSON.stringify(normalizeOpenAiCompatibleSystemMessages([
  { role: "system", content: "only", modelId: "m" }, { role: "user", content: "hi" },
]))}`);

// (c)
const fetchOk = async () => new Response("{}");
const maps = { apply: (body: unknown) => body };
const f = createModelOptionMapFetch({ fetch: fetchOk, maps, values: {} });
for (const body of ["{", "", "{\"a\":", "[1", "nul", "{\"a\" 1}", "[]", "1"]) {
  try { await f("http://127.0.0.1/x", { method: "POST", body }); console.log(`OPTMAP\t${JSON.stringify(body)}\tok`); }
  catch (e) { const x = e as Error; console.log(`OPTMAP\t${JSON.stringify(body)}\t${x.name}\t${x.message}`); }
}
try { await f("http://127.0.0.1/x", { method: "POST", body: new Uint8Array([123, 125]) }); console.log("OPTMAP\tbytes\tok"); }
catch (e) { const x = e as Error; console.log(`OPTMAP\tbytes\t${x.name}\t${x.message}`); }

// (a)
const chunk = (delta: unknown) => ({ id: "chatcmpl-probe", object: "chat.completion.chunk", created: 1,
  model: "probe-model", choices: [{ index: 0, delta, finish_reason: null }] });
const body = `data: ${JSON.stringify(chunk({ role: "assistant", content: "Hello" }))}\n\n` +
  `event: error\ndata: ${JSON.stringify({ error: { code: "1302", message: "Rate limit reached" } })}\n\n`;
let hits = 0;
const server = Bun.serve({ hostname: "127.0.0.1", port: 0,
  fetch() { hits += 1; return new Response(body, { headers: { "content-type": "text/event-stream" } }); } });
const ok = (r: { ok: boolean; config?: unknown }) => { if (!r.ok) throw new Error("config"); return r.config; };
const adapter = new AiSdkModelAdapter({ env: {},
  retry: { maxAttempts: 2, baseDelayMs: 0, maxDelayMs: 0, backoffFactor: 1, jitter: false },
  streamIdleTimeoutMs: 10000 });
const model = adapter.createModel({ providerId: "probe", modelId: "probe-model",
  providerConfig: ok(P.createRegistryProviderConfig(P.parseProviderConfig({
    access: { type: "api-key", apiKey: "probe-dummy-key" },
    api: { type: "openai-chat-completions", baseUrl: `http://127.0.0.1:${server.port}/v1` },
    group: "standard-personal", builtinModelIds: [], personalModelIds: [], visibility: "visible" }))),
  modelConfig: ok(P.createRegistryModelConfig(P.parseModelConfig({ enabled: true,
    properties: { requiresMfjsToolSchema: false, contextWindow: 200000,
      inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
      outputFormat: { supportsText: true }, supportsToolCall: true, supportsJsonSchemaOutput: false,
      supportsNativeWebSearch: false, supportsMidConversationSystem: true },
    optionSpecs: { reasoningLevel: { values: ["disabled"], map: "{}" },
      maxOutputTokens: { max: 1000000, map: "{\"max_completion_tokens\": maxOutputTokens}" } } }))),
  options: { maxOutputTokens: 1000, reasoningLevel: "disabled" } });
console.log("CASE\tsse-business-error");
try {
  for await (const event of model.streamText({ messages: [{ role: "user", content: "hi" }] })) {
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
console.log(`HITS\t${hits}`);
server.stop(true);
