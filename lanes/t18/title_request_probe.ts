// Lane t18 run 8 item 6: the output limit of the original's title request on the wire. The
// title sidecar binds `auxiliaryModelOptions(model)` (core/src/runtime/methods/
// title-generation-sidecar.ts) to the session model; this probe binds the same options to a model
// of the original's adapter whose rule is (CATCHALL) the catch-all rule `.*` of
// config/provider/zcode-builtin.json (maxOutputTokens without a map) and (PATHB) path B's rule
// without sampling settings (maxOutputTokens map "{}"), sends one generateText to a scripted
// server on 127.0.0.1 and prints the request body's fields other than messages.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/title_request_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t18/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { AiSdkModelAdapter } = await import(`${B}/apps/zcode-cli/packages/adapters/src/model/runner.ts`);
const { auxiliaryModelOptions } = await import(
  `${B}/apps/zcode-cli/packages/core/src/model/auxiliary-model-options.ts`
);
const P = await import(`${B}/packages/provider/src/index.ts`);

let last: Record<string, unknown> = {};
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    last = (await req.json()) as Record<string, unknown>;
    return new Response(
      JSON.stringify({
        id: "c", object: "chat.completion", created: 1, model: "m",
        choices: [{ index: 0, message: { role: "assistant", content: "A title" }, finish_reason: "stop" }],
      }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  },
});
const ok = (r: { ok: boolean; config?: unknown; issues?: unknown }) => {
  if (!r.ok) throw new Error(`incomplete config: ${JSON.stringify(r.issues)}`);
  return r.config;
};
const providerConfig = ok(P.createRegistryProviderConfig(P.parseProviderConfig({
  access: { type: "api-key", apiKey: "k-test" },
  api: { type: "openai-chat-completions", baseUrl: `http://127.0.0.1:${server.port}/v1` },
  group: "standard-personal",
  builtinModelIds: [],
  personalModelIds: [],
  visibility: "visible",
})));
const properties = {
  requiresMfjsToolSchema: false, contextWindow: 200000,
  inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
  outputFormat: { supportsText: true }, supportsToolCall: true, supportsJsonSchemaOutput: false,
  supportsNativeWebSearch: false, supportsMidConversationSystem: false,
};
// CATCHALL: the `.*` model rule with the maps of the builtin file's `modelApiRules` entry for
// `openai-chat-completions` laid over it by hand (the merge is read, not probed).
const rules: Record<string, unknown> = {
  CATCHALL: {
    reasoningLevel: {
      values: ["disabled", "enabled"],
      map: '{"thinking": {"type": reasoningLevel == "disabled" || reasoningLevel == "none" ? "disabled" : "enabled"}, "enable_thinking": reasoningLevel != "disabled" && reasoningLevel != "none", "reasoning_effort": reasoningLevel == "disabled" ? "none" : reasoningLevel == "enabled" ? "high" : reasoningLevel, "reasoning": {"effort": reasoningLevel == "disabled" ? "none" : reasoningLevel == "enabled" ? "high" : reasoningLevel}}',
    },
    maxOutputTokens: { max: 32000, map: "{'max_completion_tokens': maxOutputTokens}" },
  },
  PATHB: { reasoningLevel: { values: ["default"], map: "{}" }, maxOutputTokens: { max: 32768, map: "{}" } },
};
const adapter = new AiSdkModelAdapter({
  env: {},
  retry: { maxAttempts: 1, baseDelayMs: 0, maxDelayMs: 0, backoffFactor: 1, jitter: false },
  streamIdleTimeoutMs: 10000,
});
for (const [name, optionSpecs] of Object.entries(rules)) {
  const modelConfig = ok(P.createRegistryModelConfig(P.parseModelConfig({ enabled: true, properties, optionSpecs })));
  const base = adapter.createModel({ providerId: "local", modelId: "m", providerConfig, modelConfig });
  const options = auxiliaryModelOptions(base);
  const model = base.bind(options);
  await model.generateText({ messages: [{ role: "user", content: "name this" }], tools: [] });
  const fields = Object.entries(last)
    .filter(([key]) => key !== "messages")
    .map(([key, value]) => `${key}=${JSON.stringify(value)}`)
    .sort();
  console.log(`${name} options=${JSON.stringify(options)} fields ${fields.join(" ")}`);
}
server.stop(true);
process.exit(0);
