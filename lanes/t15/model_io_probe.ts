// What the ORIGINAL model adapter writes as its model IO debug record for three scripted
// exchanges against an OpenAI-compatible server on 127.0.0.1: a generateText answer
// (production), a streamText answer (development) and a generateText HTTP 500 with its retry
// (production). Each case writes under its own directory below lanes/t15/scratch/model-io-ts.
// The printed lines are the records with the request id, the times, the response headers and
// the error stack fixed (they differ per run or per server); the Rust test
// `model::runner::tests::model_io_records_equal_the_original` compares line for line.
// Run: HOME=lanes/t15/scratch ./x js lanes/t15/model_io_probe.ts
import { readFileSync, readdirSync } from "node:fs";
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const { AiSdkModelAdapter } = await import(`${B}/apps/zcode-cli/packages/adapters/src/model/runner.ts`);
const P = await import(`${B}/packages/provider/src/index.ts`);
// A fresh directory per run: records append to a session file.
const ROOT = `${process.cwd()}/lanes/t15/scratch/model-io-ts/${Date.now()}`;

const completion = JSON.stringify({
  id: "chatcmpl-probe", object: "chat.completion", created: 1, model: "probe-model",
  choices: [{ index: 0, message: { role: "assistant", content: "Hello world" }, finish_reason: "stop" }],
  usage: { prompt_tokens: 3, completion_tokens: 2, total_tokens: 5 },
});
const chunk = (delta: unknown, finish: string | null = null) => ({
  id: "chatcmpl-probe", object: "chat.completion.chunk", created: 1, model: "probe-model",
  choices: [{ index: 0, delta, finish_reason: finish }],
});
const sse = [chunk({ role: "assistant", content: "Hello" }), chunk({ content: " world" }), chunk({}, "stop")]
  .map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n";

const CASES: Record<string, { status: number; type: string; body: string; dev: boolean; stream: boolean }> = {
  text: { status: 200, type: "application/json", body: completion, dev: false, stream: false },
  stream: { status: 200, type: "text/event-stream", body: sse, dev: true, stream: true },
  http500: { status: 500, type: "application/json",
    body: JSON.stringify({ error: { message: "boom", type: "server_error" } }), dev: false, stream: false },
};

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(req) {
    const name = new URL(req.url).pathname.split("/")[1] ?? "";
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

const fix = (line: string) => {
  const r = JSON.parse(line);
  r.requestId = "R"; r.completedAt = "T"; r.startedAt = "T"; r.durationMs = 0;
  if (r.response) delete r.response.headers;
  for (const k of ["x-request-id", "x-zcode-trace-id"]) if (r.request?.headers?.[k]) r.request.headers[k] = "I";
  if (r.error) delete r.error.stack;
  return JSON.stringify(r);
};

for (const [name, c] of Object.entries(CASES)) {
  const dir = `${ROOT}/${name}`;
  const adapter = new AiSdkModelAdapter({
    env: c.dev ? { ZCODE_RUNTIME_ENV: "development" } : {},
    debugDir: dir,
    retry: { maxAttempts: 2, baseDelayMs: 0, maxDelayMs: 0, backoffFactor: 1, jitter: false },
    streamIdleTimeoutMs: 10000,
  });
  const model = adapter.createModel({
    providerId: "probe", modelId: "probe-model",
    providerConfig: providerConfig(`http://127.0.0.1:${server.port}/${name}/v1`),
    modelConfig, options: { maxOutputTokens: 1000, reasoningLevel: "disabled" },
  });
  const request = { messages: [{ role: "user", content: "hi" }] };
  try {
    if (c.stream) { for await (const _ of model.streamText(request)) { /* drain */ } }
    else await model.generateText(request);
  } catch { /* the record is what matters */ }
  console.log(`CASE\t${name}`);
  for (const file of readdirSync(dir).sort()) {
    console.log(`FILE\t${file}`);
    for (const line of readFileSync(`${dir}/${file}`, "utf8").split("\n").filter(Boolean)) {
      console.log(`RECORD\t${fix(line)}`);
    }
  }
}
server.stop(true);
