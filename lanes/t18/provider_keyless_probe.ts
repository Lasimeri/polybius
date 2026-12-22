// Lane t18 run 3, item 7 (R-T18-3): does the original's provider resolver accept a personal
// openai-compatible provider without an API key? The same provider and model rule path B
// registers (chat_runtime.rs `screen_registry`), with the access forms: empty key, blank key,
// no key field, no access block, the placeholder `none`. Printed: the resolution's issues and
// the registry's providers. No network.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/provider_keyless_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/packages/provider/src";
const schema = await import(`${P}/config/schema.ts`);
const { ProviderConfigResolver } = await import(`${P}/resolver.ts`);

const modelRules = {
  modelRules: [{
    modelMatch: ".*",
    config: {
      enabled: true,
      properties: {
        requiresMfjsToolSchema: false, contextWindow: 128000,
        inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
        outputFormat: { supportsText: true },
        supportsToolCall: true, supportsJsonSchemaOutput: false, supportsNativeWebSearch: false, supportsMidConversationSystem: true,
      },
      optionSpecs: { reasoningLevel: { values: ["default"], map: "{}" }, maxOutputTokens: { max: 32768, map: "{}" } },
    },
  }],
  modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [],
};
const forms: Array<[string, Record<string, unknown> | undefined]> = [
  ["empty key", { type: "api-key", apiKey: "" }],
  ["blank key", { type: "api-key", apiKey: "  " }],
  ["no key field", { type: "api-key" }],
  ["no access block", undefined],
  ["placeholder none", { type: "api-key", apiKey: "none" }],
];
for (const [name, access] of forms) {
  const config: Record<string, unknown> = {
    group: "standard-personal",
    api: { type: "openai-chat-completions", baseUrl: "http://127.0.0.1:9/v1" },
    personalModelIds: ["m"],
  };
  if (access) config.access = access;
  try {
    const resolution = new ProviderConfigResolver().resolve({
      zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
      personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [{ providerId: "personal:polybius", providerName: "polybius", config }] }),
      zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules(modelRules),
      personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
      accountProviders: schema.parseProviderConfigMap([]),
    });
    const providers = (resolution.registryProviders ?? []).map((p: any) => ({ id: p.providerId, models: (p.models ?? []).map((m: any) => m.modelId), access: p.config?.access }));
    console.log(`${name}: issues ${JSON.stringify(resolution.issues)} providers ${JSON.stringify(providers)}`);
  } catch (error) {
    console.log(`${name}: thrown ${(error as Error).message.slice(0, 400)}`);
  }
}
