// What the original's resolveAppRuntimeConfig builds for three inputs.
// Run (from the repository root): HOME=$PWD/lanes/t17/scratch/home ./x js lanes/t17/runtime_config_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
// bun has no `node:sea`; a module of the import closure only asks whether it runs as one.
Bun.plugin({
  setup(build) {
    build.module("node:sea", () => ({
      exports: { isSea: () => false, getAsset: () => undefined, getRawAsset: () => undefined },
      loader: "object",
    }));
  },
});
const { resolveAppRuntimeConfig } = await import(`${ROOT}/apps/zcode-cli/packages/bootstrap/src/app/runtime-config.ts`);
const { createConfig } = await import(`${ROOT}/apps/zcode-cli/packages/adapters/src/config/config-factory.ts`);
const { parseProviderConfigMap, parsePersonalModelConfigRules, parsePersonalProviderConfigMap, parseZCodeBuiltinModelConfigRules } =await import(`${ROOT}/packages/provider/src/config/schema.ts`);
const { ProviderConfigResolver } = await import(`${ROOT}/packages/provider/src/resolver.ts`);
const { ProviderRegistry } = await import(`${ROOT}/packages/provider/src/registry.ts`);

const scratch = join(process.cwd(), "lanes/t17/scratch/probe");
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
      optionSpecs: {
        reasoningLevel: { values: ["low", "high"], map: "{'reasoning': {'effort': reasoningLevel}}" },
        maxOutputTokens: { max: 8192, map: "{'max_tokens': maxOutputTokens}" },
      },
    },
  }],
  modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [],
};
const personal = {
  providerRules: [{
    providerId: "personal:a", providerName: "A",
    config: {
      group: "standard-personal",
      access: { type: "api-key", apiKey: "sk-placeholder" },
      api: { type: "openai-chat-completions", baseUrl: "http://127.0.0.1:9/v1" },
      personalModelIds: ["m1"],
    },
  }],
};

function registry(withProvider: boolean) {
  const resolution = new ProviderConfigResolver().resolve({
    zcodeBuiltinProviders: parseProviderConfigMap([]),
    personalProviders: parsePersonalProviderConfigMap(withProvider ? personal : { providerRules: [] }),
    zcodeBuiltinModelRules: parseZCodeBuiltinModelConfigRules(modelRules),
    personalModels: parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
    accountProviders: parseProviderConfigMap([]),
  });
  return new ProviderRegistry(resolution.registryProviders);
}

function project(runtimeConfig: Record<string, any>) {
  const keys = ["mode", "modelSelection", "toolAllowlist", "embeddedSearchBackend", "bashTimeoutPolicy",
    "workingDirectory", "userInstructions", "skillMetadataBudget", "toolConcurrency", "modelAnomalyGuard",
    "mcp", "subagents", "memory", "titleGeneration", "genUiOutputRoot"];
  const out: Record<string, unknown> = {};
  for (const key of keys) if (runtimeConfig[key] !== undefined) out[key] = runtimeConfig[key];
  out.hooksEnabled = runtimeConfig.hooks?.enabled;
  return out;
}

const cases: [string, boolean, string | undefined][] = [
  ["none", false, undefined],
  ["personal", true, undefined],
  ["project-mode", false, JSON.stringify({ permission: { mode: "edit" } })],
];
for (const [name, withProvider, projectConfig] of cases) {
  const workingDirectory = join(scratch, name);
  mkdirSync(workingDirectory, { recursive: true });
  let projectConfigPath: string | undefined;
  if (projectConfig) {
    projectConfigPath = join(workingDirectory, "zcode.json");
    writeFileSync(projectConfigPath, projectConfig);
  }
  const configResult = createConfig({ skipUserConfig: true, env: {}, workingDirectory, projectConfigPath });
  const resolved = resolveAppRuntimeConfig({
    cliStorageRoot: "/cli-root",
    configResult,
    options: { providerRegistry: registry(withProvider), env: {} },
    subagentOutputRootDir: "/subagents",
    workingDirectory: "/work",
  });
  console.log(`${name}\t${JSON.stringify(project(resolved.runtimeConfig))}`);
}
