// Lane t18 run 16, item 3a: the output limit of the original's requests before and after
// `setModel` to a model with another context window. Two models of one provider: `wide` (window
// 60,000) and `narrow` (window 9,000), both with `maxOutputTokens.max` 32,000. Per request: the
// model, `options.maxOutputTokens`, the runtime's estimate of the request
// (estimateMessageTokens over its messages, without a usage anchor) and the usage the previous
// answer reported.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/model_window_limit_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createApiKeyProviderConfig } = await import(`${R}/bootstrap/tests/provider-config-fixtures.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { ModelConfig, ModelOptionSpecsConfig, ModelPropertiesConfig, ProviderRegistry } = await import(`${R}/bootstrap/node_modules/@zcode/provider/src/index.ts`);
const { estimateMessageTokens } = await import(`${R}/core/src/compact/manual.ts`);
type Any = any;
const windows: Record<string, number> = { wide: 60_000, narrow: 9_000 };
const registry = new ProviderRegistry([{
  providerId: "zai",
  config: createApiKeyProviderConfig({ apiFormat: "anthropic-messages", apiKey: "k", baseURL: "https://zai.registry.test", models: Object.keys(windows) }),
  models: Object.entries(windows).map(([modelId, contextWindow]) => ({
    modelId,
    config: new ModelConfig({
      enabled: true, visibility: "visible",
      properties: new ModelPropertiesConfig({
        requiresMfjsToolSchema: false, contextWindow,
        inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
        outputFormat: { supportsText: true }, supportsToolCall: true, supportsJsonSchemaOutput: false, supportsNativeWebSearch: false, supportsMidConversationSystem: false,
      }),
      optionSpecs: new ModelOptionSpecsConfig({
        reasoningLevel: { values: ["low"], map: '{"output_config":{"effort":reasoningLevel}}' },
        maxOutputTokens: { max: 32_000, map: '{"max_tokens":maxOutputTokens}' },
      }),
    }),
  })),
}]);
const select = (modelId: string): Any => ({ providerId: "zai", modelId, options: { reasoningLevel: "low" } });
const lines: string[] = [];
const out = (value: Any) => lines.push(JSON.stringify(value));
const reported = [300, 400, 500, 600];
let request = 0;
const dir = `${scratch}window-limit`;
mkdirSync(dir, { recursive: true });
const app = await createRegistryBackedTestApp({
  skipUserConfig: true, env: {}, providerRegistry: registry,
  configuredDefaultModelSelection: select("wide"),
  modelExecutor: { generateText: async (req: Any, execution: Any) => {
    const inputTokens = reported[request++] ?? 700;
    out({ request, model: execution.modelId, window: windows[execution.modelId], maxOutputTokens: req.options?.maxOutputTokens ?? null,
      estimate: estimateMessageTokens(req.messages), previousUsage: request > 1 ? reported[request - 2] + 3 : null });
    return { finishReason: "stop", text: `Answer ${request}.`, usage: { inputTokens, outputTokens: 3, totalTokens: inputTokens + 3 } };
  } } as never,
  runtimeConfig: { workingDirectory: dir, modelSelection: select("wide") },
  sessionId: createSessionId(`window-limit-${Date.now()}`),
} as never);
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const run = async (prompt: string) => {
  const result = await app.submitPrompt(prompt as never, allow).catch((error: Error) => ({ error: String(error) }));
  out({ prompt, status: (result as Any).status ?? (result as Any).error ?? Object.keys(result as Any) });
};
await run("One.");
out({ setModel: "narrow", result: String(await Promise.resolve((app as Any).setModel(select("narrow"))).then((v: Any) => JSON.stringify(v), (e: Error) => String(e))) });
await run("Two.");
out({ setModel: "wide", result: String(await Promise.resolve((app as Any).setModel(select("wide"))).then((v: Any) => JSON.stringify(v), (e: Error) => String(e))) });
await run("Three.");
await (app as Any).close?.();
writeFileSync(`${process.cwd()}/lanes/t18/model_window_limit_probe.out`, `${lines.join("\n")}\n`);
console.log(`model_window_limit_probe: ${lines.length} lines`);
process.exit(0);
