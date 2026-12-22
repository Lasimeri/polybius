// Lane t18 run 3, item 6: the original's assembled app with two models of one provider; turn 1
// on the first, `setModel` to the second, turn 2. Printed: setModel's answer, per model request
// the model that served it and its user and assistant texts, each turn's result or error.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/model_switch_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const dir = `${scratch}model-${Date.now()}/project`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16 };
const textOf = (m: { content: unknown }): string =>
  typeof m.content === "string" ? m.content : Array.isArray(m.content) ? (m.content as Array<Record<string, unknown>>).map((b) => String(b.text ?? `[${String(b.type)}]`)).join(" | ") : JSON.stringify(m.content);
let n = 0;
// The registry path B builds (chat_runtime.rs `screen_registry`), with both models listed.
const P = "/path/to/polybius-dev/ref/ZCodium-build/packages/provider/src";
const schema = await import(`${P}/config/schema.ts`);
const { ProviderConfigResolver } = await import(`${P}/resolver.ts`);
const { ProviderRegistry } = await import(`${P}/index.ts`);
const modelRules = {
  modelRules: [{ modelMatch: ".*", config: { enabled: true, properties: { requiresMfjsToolSchema: false, contextWindow: 128000, inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false }, outputFormat: { supportsText: true }, supportsToolCall: true, supportsJsonSchemaOutput: false, supportsNativeWebSearch: false, supportsMidConversationSystem: true }, optionSpecs: { reasoningLevel: { values: ["default"], map: "{}" }, maxOutputTokens: { max: 32768, map: "{}" } } } }],
  modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [],
};
const resolution = new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [{ providerId: "personal:polybius", providerName: "polybius", config: { group: "standard-personal", access: { type: "api-key", apiKey: "k-test" }, api: { type: "openai-chat-completions", baseUrl: "http://127.0.0.1:9/v1" }, personalModelIds: ["m", "m2"] } }] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules(modelRules),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
});
console.log(`resolution issues ${JSON.stringify(resolution.issues)}`);
const level = process.env.LEVEL;
// LEVEL: the reasoning level of the first selection; LEVEL2: of the second (`-`: none).
const withLevel = (modelId: string, value: string | undefined) => ({ providerId: "personal:polybius", modelId, ...(value && value !== "-" ? { options: { reasoningLevel: value } } : {}) });
const first = withLevel("m", level);
const second = withLevel("m2", process.env.LEVEL2 ?? level);
const app = (await createRegistryBackedTestApp({
  providerRegistry: new ProviderRegistry(resolution.registryProviders),
  skipUserConfig: true,
  env: {},
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  runtimeConfig: { workingDirectory: dir, modelSelection: first, titleGeneration: { modelSelection: second, enabled: false } },
  configuredDefaultModelSelection: first,
  modelExecutor: {
    generateText: async (request: Record<string, unknown>, execution: { modelId: string }) => {
      n += 1;
      const messages = request.messages as Array<{ role: string; content: unknown }>;
      const convo = messages.filter((m) => m.role !== "system").map((m) => `${m.role}:${textOf(m).slice(-30)}`);
      console.log(`request ${n} model ${execution.modelId}: ${JSON.stringify(convo)}`);
      return { finishReason: "stop", text: `Answer ${n} from ${execution.modelId}.`, usage };
    },
  } as never,
  sessionId: createSessionId("model"),
})) as Record<string, (...args: never[]) => Promise<unknown>>;
const brief = (r: any) => JSON.stringify({ response: r?.response });
try {
  console.log(`turn 1 ${brief(await app.submitPrompt("One." as never))}`);
} catch (e) { console.log(`turn 1 thrown ${(e as Error).message}`); }
try {
  console.log(`setModel ${JSON.stringify(await app.setModel(second as never))}`);
} catch (e) { console.log(`setModel thrown ${(e as Error).message}`); }
try {
  console.log(`turn 2 ${brief(await app.submitPrompt("Two." as never))}`);
} catch (e) { console.log(`turn 2 thrown ${(e as Error).message}`); }
process.exit(0);
