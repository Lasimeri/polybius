// Lane q3 probe: prints what @zcode/provider computes for values the Rust tests of zc-provider pin.
// Run with `./x js lanes/q3/probe_provider.ts` from the repository root.
const P = "/path/to/polybius-dev/ref/ZCodium-build/packages/provider/src";
const {
  ProviderConfig,
  ModelConfigRules,
  ModelConfig,
  parsePersonalModelConfigRules,
  parseZCodeBuiltinModelConfigRules,
  parseZCodeBuiltinProviderConfigRules,
  createAccountProviderConfigSnapshot,
  ProviderConfigMap,
  buildRemoteModelListRequest,
  extractManualModelConfig,
  clearManualModelConfig,
} = await import(`${P}/index.ts`);
const { validateConfigSchema } = await import(`${P}/config/schema-validation.ts`);
const { completeProviderConfigDataSchema } = await import(`${P}/config/provider-data-schema.ts`);

const out = (label: string, value: unknown) => console.log(label, JSON.stringify(value));

out("empty-provider-issues", validateConfigSchema(completeProviderConfigDataSchema, {}, ["p"]));
out(
  "bad-url-issues",
  validateConfigSchema(
    completeProviderConfigDataSchema,
    {
      group: "standard-personal",
      access: { type: "api-key", apiKey: "  " },
      api: { type: "openai-chat-completions", baseUrl: "not a url" },
    },
    ["p"],
  ),
);
const rules = new ModelConfigRules().setExact("p", "m", new ModelConfig({ enabled: false }));
out("personal-json", rules.toPersonalJSON());
out(
  "builtin-json",
  parseZCodeBuiltinModelConfigRules({
    modelRules: [{ modelMatch: "a", config: {} }],
    modelApiRules: [{ modelMatch: "b", config: {}, apiTypeMatch: "x" }],
    providerSiteRules: [{ modelMatch: "c", config: {}, baseUrlMatch: "y" }],
    templateModelRules: [{ templateId: "t", modelId: "d", config: {} }],
    builtinProviderModelRules: [{ providerId: "p", modelId: "e", config: {} }],
  }).toZCodeBuiltinJSON(),
);
out("revision", createAccountProviderConfigSnapshot("r1", ProviderConfigMap.empty()).revision);
out("revision-states", createAccountProviderConfigSnapshot("b1", ProviderConfigMap.empty(), {}).revision);
out(
  "anthropic-request",
  buildRemoteModelListRequest({
    apiType: "anthropic-messages",
    baseUrl: "https://example.com/anthropic?x=1",
    apiKey: " sk ",
    headers: { "X-Api-Key": "explicit" },
  }),
);
out(
  "openai-request",
  buildRemoteModelListRequest({ apiType: "openai-chat-completions", baseUrl: "https://example.com/api/", apiKey: " sk " }),
);
try {
  buildRemoteModelListRequest({ apiType: "openai-responses", baseUrl: "ftp://example.com" });
} catch (error) {
  out("ftp", (error as Error).message);
}
const full = {
  enabled: true,
  properties: {
    requiresMfjsToolSchema: false,
    contextWindow: 200000,
    inputFormat: { supportsText: true, supportsImage: true, supportsVideo: false, supportsAudio: false, supportsPdf: true },
    outputFormat: { supportsText: true },
    supportsToolCall: true,
    supportsJsonSchemaOutput: true,
    supportsNativeWebSearch: false,
    supportsMidConversationSystem: true,
  },
  optionSpecs: {
    reasoningLevel: { values: ["low", "high"], map: "{'reasoning': {'effort': reasoningLevel}}" },
    maxOutputTokens: { max: 64000, map: "{'max_tokens': maxOutputTokens}" },
  },
};
out("extract-manual", extractManualModelConfig(full));
out("clear-manual", clearManualModelConfig(full));
const site = parseZCodeBuiltinModelConfigRules({
  modelRules: [],
  modelApiRules: [],
  providerSiteRules: [{ modelMatch: ".*", config: { enabled: true }, baseUrlMatch: "https://example\\.com/A\\?q=1#h" }],
  templateModelRules: [],
  builtinProviderModelRules: [],
});
for (const baseUrl of ["HTTPS://Example.COM:443/A//?q=1#h", "https://example.com/A?q=1#h", "https://example.com:8443/A?q=1#h"]) {
  out(`site ${baseUrl}`, site.resolve({ providerId: "p", modelId: "m", baseUrl }).toJSON());
}
const parsed = parseZCodeBuiltinProviderConfigRules({
  templateRules: [],
  providerRules: [
    { providerId: "builtin:a", config: { group: "zai-family" } },
    { providerId: "builtin:a", config: { group: "zai-family" } },
  ],
});
out("unreachable", parsed);
