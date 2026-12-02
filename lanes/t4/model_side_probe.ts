// Lane t4, BRIEF-3: pins the ORIGINAL model side of the configuration.
// Part I: the legacy import (bootstrap app/legacy-cli-model-config.ts and
// legacy-cli-personal-provider-config-importer.ts): for every input, the personal layer it
// produces (as encodeProviderConfigFile prints it, keys as lengths) or the error it throws.
// Part R: the registry the original builds from the built-in release and the personal layer
// (NodeProviderRegistryRuntime, exactly the CLI's composition minus the account service), the
// configured default, the initial selection, the effective selection of each probe selection,
// the provider and model facts the request uses, and the option maps evaluated per level.
// Every file lives under lanes/t4/scratch/model-side/<stamp>; HOME is a scratch directory.
// No network: the built-in file is read from the reference tree, no remote source is set.
// Printout: lanes/t4/scratch/model-side-out/<stamp>.txt; stdout: line count and path.
// Run: env -i HOME=$PWD/lanes/t4/scratch/model-home PATH=$PATH ./x js lanes/t4/model_side_probe.ts
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { PK, REF, scratch } from "./guard.ts";

const B = `${PK}/bootstrap/src/app`;
const L = await import(`${B}/legacy-cli-model-config.ts`);
const I = await import(`${B}/legacy-cli-personal-provider-config-importer.ts`);
const PN = await import(`${PK}/bootstrap/node_modules/@zcode/provider-node/src/index.ts`);
const P = await import(`${PK}/bootstrap/node_modules/@zcode/provider/src/index.ts`);
const OM = await import(`${REF}/packages/model-option-map/src/index.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/model-side/${stamp}`;
const outDir = `${scratch}/model-side-out`;
mkdirSync(outDir, { recursive: true });
mkdirSync(root, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
let lines = 0;
// Every key in this probe is the placeholder below; any other value is printed as its length.
const mask = (s: string) =>
  s.replace(/"apiKey":"([^"]*)"/g, (m, k: string) =>
    k.trim() === "placeholder-not-a-key" || k.trim() === "" ? m : `"apiKey":"<${k.length} chars>"`);
// One record per line: a newline inside a value (zod's pretty-printed issues) is written as \n.
const out = (label: string, value: unknown) => {
  lines += 1;
  const s = typeof value === "string" ? value : (JSON.stringify(value) ?? "undefined");
  appendFileSync(outFile, `${label}\t${mask(s).split(root).join("<ROOT>").split("\n").join("\\n")}\n`);
};
const attempt = async (label: string, f: () => unknown) => {
  try {
    out(label, await f());
  } catch (error) {
    out(label, `THROWS ${(error as Error).name}: ${(error as Error).message}`);
  }
};

// ---------- Part I: the legacy import ----------
const KEY = "placeholder-not-a-key";
const llama = {
  provider: {
    local: {
      kind: "openai-compatible",
      options: { baseURL: "http://127.0.0.1:8080/v1", apiKey: KEY },
      models: { m1: { limit: { context: 32768, output: 4096 } } },
    },
  },
  model: "local/m1",
};
const importCases: Array<[string, unknown]> = [
  ["llama", llama],
  ["empty-object", {}],
  ["model-object-main-lite", { ...llama, model: { main: "local/m1", lite: "local/m2" } }],
  ["model-object-lite-only", { ...llama, model: { lite: "local/m2" } }],
  ["model-object-empty", { ...llama, model: {} }],
  ["model-object-extra-key", { ...llama, model: { main: "local/m1", other: "x/y" } }],
  ["model-no-slash", { ...llama, model: "m1" }],
  ["model-leading-slash", { ...llama, model: "/m1" }],
  ["model-trailing-slash", { ...llama, model: "local/" }],
  ["model-trim", { ...llama, model: " local / m1 " }],
  ["model-blank-provider", { ...llama, model: " /m1" }],
  ["model-number", { ...llama, model: 5 }],
  ["model-zapi", { ...llama, model: "builtin:zapi/glm-4.6" }],
  ["model-two-slashes", { ...llama, model: "local/org/m1" }],
  ["small-model", { ...llama, small_model: "local/m1" }],
  ["kind-anthropic-openai", {
    provider: {
      a: { kind: "anthropic", name: "a", options: { apiKey: KEY, baseURL: "http://127.0.0.1:1/x" } },
      o: { kind: "openai", name: "Open", options: { apiKey: KEY } },
    },
  }],
  ["kind-missing", { provider: { x: { options: { apiKey: KEY } } } }],
  ["kind-bad", { provider: { x: { kind: "gemini", options: { apiKey: KEY } } } }],
  ["npm-set", { provider: { x: { kind: "openai", npm: "pkg" } } }],
  ["headers-merge", {
    provider: {
      h: {
        kind: "openai-compatible",
        headers: { A: "1", B: "2" },
        options: { apiKey: KEY, baseURL: "http://127.0.0.1:2/v1", headers: { B: "3", C: "4" } },
      },
    },
  }],
  ["headers-empty", { provider: { h: { kind: "openai-compatible", headers: {}, options: { headers: {} } } } }],
  ["builtin-templates", {
    provider: {
      "builtin:bigmodel": { kind: "anthropic", options: { apiKey: ` ${KEY} ` } },
      "builtin:zai": { kind: "anthropic", options: { apiKey: "  " } },
      "builtin:other": { kind: "anthropic", options: { apiKey: KEY } },
      "account:x": { kind: "anthropic", options: { apiKey: KEY } },
      desk: { kind: "openai", source: "desktop", options: { apiKey: KEY } },
      cust: { kind: "openai", source: "custom", options: { apiKey: KEY } },
    },
  }],
  ["api-key-not-required", { provider: { n: { kind: "openai-compatible", options: { apiKeyRequired: false } } } }],
  ["api-key-required-true", { provider: { n: { kind: "openai-compatible", options: { apiKeyRequired: true } } } }],
  ["no-key", { provider: { n: { kind: "openai-compatible", options: { baseURL: "http://127.0.0.1:3/v1" } } } }],
  ["blank-key", { provider: { n: { kind: "openai-compatible", options: { apiKey: "" } } } }],
  ["no-options", { provider: { n: { kind: "openai-compatible" } } }],
  ["blank-baseurl", { provider: { n: { kind: "openai-compatible", options: { baseURL: "" } } } }],
  ["provider-id-trim", { provider: { " sp ": { kind: "openai-compatible", options: { apiKey: KEY } }, "  ": { kind: "openai" } } }],
  ["provider-name-same", { provider: { p: { kind: "openai", name: " p " } } }],
  ["provider-name-blank", { provider: { p: { kind: "openai", name: "" } } }],
  ["models-members", {
    provider: {
      m: {
        kind: "openai-compatible",
        options: { apiKey: KEY },
        models: {
          a: { contextWindow: 1000, limit: { context: 2000, output: 300 }, options: { max_tokens: 200 }, maxOutputTokens: 100 },
          b: { id: " real-b ", limit: { context: 2000 }, options: { max_tokens: 200 }, maxOutputTokens: 100 },
          c: { options: { max_tokens: 4096.5 }, maxOutputTokens: 100 },
          d: { id: "real-b", maxOutputTokens: 7 },
          e: { deleted: true, maxOutputTokens: 7 },
          f: { id: "  " },
          g: { contextWindow: 1.5, maxOutputTokens: 8 },
          h: {},
          i: { options: { max_tokens: -1 } },
          j: { options: { max_tokens: "100" } },
        },
      },
    },
  }],
  ["model-bad-context", { provider: { m: { kind: "openai", models: { a: { contextWindow: -5 } } } } }],
  ["model-bad-modality", { provider: { m: { kind: "openai", models: { a: { modalities: { input: ["smell"] } } } } } }],
  ["model-reasoning-object", { provider: { m: { kind: "openai", models: { a: { reasoning: { enabled: true, levels: ["low", "high"], defaultLevel: "high" } } } } } }],
  ["array-input", []],
  ["null-input", null],
  ["string-input", "local/m1"],
  ["provider-array", { provider: [] }],
  ["provider-not-object", { provider: { x: 5 } }],
];
for (const [name, input] of importCases) {
  await attempt(`import\t${name}`, () =>
    JSON.stringify(PN.encodeProviderConfigFile(I.importLegacyCliPersonalProviderConfig({ input }))),
  );
  await attempt(`default\t${name}`, () => I.importLegacyCliConfiguredDefault(input));
  await attempt(`parse\t${name}`, () => L.parseLegacyCliModelConfig(input));
}
// The file reader: missing file, broken JSON, the refused provider, a valid file.
const fileDir = `${root}/files`;
mkdirSync(fileDir, { recursive: true });
const files: Array<[string, string | undefined]> = [
  ["missing", undefined],
  ["broken-json", "{\"provider\": "],
  ["empty-text", ""],
  ["refused-provider", JSON.stringify({ provider: { n: { kind: "openai-compatible", options: { apiKeyRequired: false } } }, model: "n/m" })],
  ["invalid-model", JSON.stringify({ model: "m1" })],
  ["valid", JSON.stringify(llama)],
];
for (const [name, text] of files) {
  const path = `${fileDir}/${name}.json`;
  if (text !== undefined) writeFileSync(path, text);
  await attempt(`read\t${name}`, async () => {
    const update = await I.readLegacyCliPersonalProviderConfig({ filePath: path });
    return update === null ? "null" : JSON.stringify(PN.encodeProviderConfigFile(update));
  });
}

// ---------- Part R: the registry ----------
const builtinFile = `${REF}/config/provider/zcode-builtin.json`;
const builtinJson = JSON.parse(readFileSync(builtinFile, "utf8"));
// A release with the same rule lists as the shipped one, each list replaced by `pick(list)`.
const release = (pick: (key: string, list: unknown[]) => unknown[]) => {
  const config = builtinJson.config;
  const lists = (group: Record<string, unknown[]>) =>
    Object.fromEntries(Object.entries(group).map(([key, list]) => [key, pick(key, list)]));
  return JSON.stringify({
    schemaVersion: builtinJson.schemaVersion,
    revision: builtinJson.revision,
    config: { providerConfigRules: lists(config.providerConfigRules), modelConfigRules: lists(config.modelConfigRules) },
  });
};
const emptyBuiltin = `${root}/empty-builtin.json`;
writeFileSync(emptyBuiltin, release(() => []));
// The generic API-type rules of the built-in file alone (modelMatch ".*"), nothing else.
const isGeneric = (rule: unknown) => (rule as { modelMatch?: string }).modelMatch === ".*";
const genericBuiltin = `${root}/generic-builtin.json`;
writeFileSync(genericBuiltin, release((key, list) => (key === "modelApiRules" ? list.filter(isGeneric) : [])));
await attempt("decode\tempty", () => PN.decodeZCodeBuiltinRelease(JSON.parse(readFileSync(emptyBuiltin, "utf8"))).revision);
await attempt("decode\tgeneric", () => PN.decodeZCodeBuiltinRelease(JSON.parse(readFileSync(genericBuiltin, "utf8"))).revision);
await attempt("decode\tshipped", () => PN.decodeZCodeBuiltinRelease(builtinJson).revision);
out("release-keys", Object.fromEntries(Object.entries(builtinJson.config).map(([k, v]) => [k, Object.fromEntries(Object.entries(v as Record<string, unknown[]>).map(([kk, vv]) => [kk, vv.length]))])));
const genericRules = builtinJson.config.modelConfigRules.modelApiRules.filter(isGeneric);
out("generic-rules", genericRules);

interface RegistryCase {
  name: string;
  builtin: string;
  userFile?: unknown;
  personalFile?: string;
  selections: unknown[];
}
const sel = (providerId: string, modelId: string, level?: string) => ({
  providerId,
  modelId,
  ...(level === undefined ? {} : { options: { reasoningLevel: level } }),
});
const standardSelections = [
  sel("local", "m1"),
  sel("local", "m1", "high"),
  sel("local", "m1", "low"),
  sel("local", "m1", "disabled"),
  sel("local", "m1", "bogus"),
  sel("local", "nope"),
  sel("nope", "m1"),
  sel("local", "m2", "high"),
];
const personalTwo = JSON.stringify({
  schemaVersion: 1,
  config: {
    providerConfigRules: {
      providerRules: [
        { providerId: "a", providerName: "Server A", config: { group: "standard-personal", access: { type: "api-key", apiKey: KEY }, api: { type: "openai-chat-completions", baseUrl: "http://127.0.0.1:8081/v1" }, personalModelIds: ["x1", "x2"], modelOrder: ["x2", "x1"] } },
        { providerId: "b", config: { group: "standard-personal", access: { type: "api-key", apiKey: KEY }, api: { type: "anthropic-messages", baseUrl: "http://127.0.0.1:8082" }, personalModelIds: ["y1"] } },
      ],
    },
    modelConfigRules: { providerModelRules: [{ providerId: "a", modelId: "x1", config: { properties: { contextWindow: 65536 }, optionSpecs: { maxOutputTokens: { max: 8192 } } } }], manualProviderModelRules: [] },
    defaultModelSelection: { providerId: "a", modelId: "x1", options: { reasoningLevel: "low" } },
  },
});
const registryCases: RegistryCase[] = [
  { name: "llama-legacy", builtin: builtinFile, userFile: llama, selections: standardSelections },
  { name: "llama-legacy-empty-builtin", builtin: emptyBuiltin, userFile: llama, selections: standardSelections },
  { name: "llama-legacy-generic-builtin", builtin: genericBuiltin, userFile: llama, selections: standardSelections },
  { name: "no-config", builtin: builtinFile, selections: [sel("local", "m1")] },
  { name: "legacy-no-model-limits", builtin: builtinFile, userFile: { ...llama, provider: { local: { ...llama.provider.local, models: { m1: {} } } } }, selections: [sel("local", "m1", "high")] },
  { name: "legacy-no-key", builtin: builtinFile, userFile: { ...llama, provider: { local: { kind: "openai-compatible", options: { baseURL: "http://127.0.0.1:8080/v1" }, models: { m1: {} } } } }, selections: [sel("local", "m1", "high")] },
  { name: "legacy-no-baseurl", builtin: builtinFile, userFile: { ...llama, provider: { local: { kind: "openai-compatible", options: { apiKey: KEY }, models: { m1: {} } } } }, selections: [sel("local", "m1", "high")] },
  { name: "legacy-no-models", builtin: builtinFile, userFile: { ...llama, provider: { local: { kind: "openai-compatible", options: { apiKey: KEY, baseURL: "http://127.0.0.1:8080/v1" } } } }, selections: [sel("local", "m1", "high")] },
  { name: "legacy-anthropic", builtin: builtinFile, userFile: { provider: { c: { kind: "anthropic", options: { apiKey: KEY, baseURL: "http://127.0.0.1:8083" }, models: { "claude-sonnet-4-5": {} } } }, model: "c/claude-sonnet-4-5" }, selections: [sel("c", "claude-sonnet-4-5")] },
  { name: "legacy-openai", builtin: builtinFile, userFile: { provider: { o: { kind: "openai", options: { apiKey: KEY, baseURL: "http://127.0.0.1:8084/v1" }, models: { "gpt-5": {} } } }, model: "o/gpt-5" }, selections: [sel("o", "gpt-5")] },
  { name: "legacy-qwen-id", builtin: builtinFile, userFile: { provider: { q: { kind: "openai-compatible", options: { apiKey: KEY, baseURL: "http://127.0.0.1:8085/v1" }, models: { "qwen3-coder-plus": {} } } }, model: "q/qwen3-coder-plus" }, selections: [sel("q", "qwen3-coder-plus")] },
  { name: "legacy-template-zai", builtin: builtinFile, userFile: { provider: { "builtin:zai": { kind: "anthropic", options: { apiKey: KEY } } }, model: "builtin:zai/glm-4.6" }, selections: [sel("zai-api", "glm-4.6"), sel("builtin:zai", "glm-4.6")] },
  { name: "personal-two", builtin: builtinFile, personalFile: personalTwo, userFile: llama, selections: [sel("a", "x1"), sel("a", "x2", "high"), sel("b", "y1"), sel("local", "m1")] },
  { name: "personal-broken", builtin: builtinFile, personalFile: "{\"schemaVersion\": 1, ", userFile: llama, selections: [sel("local", "m1")] },
  { name: "personal-bad-version", builtin: builtinFile, personalFile: JSON.stringify({ schemaVersion: 9, config: {} }), selections: [] },
];

const maskedConfig = (value: unknown) => JSON.parse(mask(JSON.stringify(value)));
for (const c of registryCases) {
  const dir = `${root}/reg-${c.name}`;
  mkdirSync(dir, { recursive: true });
  const userPath = `${dir}/config.json`;
  if (c.userFile !== undefined) writeFileSync(userPath, JSON.stringify(c.userFile));
  const personalPath = `${dir}/provider_config.json`;
  if (c.personalFile !== undefined) writeFileSync(personalPath, c.personalFile);
  const recoveries: string[] = [];
  const runtime = new PN.NodeProviderRegistryRuntime({
    zcodeBuiltinFilePath: c.builtin,
    personalFilePath: personalPath,
    personalPollingIntervalMs: false,
    watch: false,
    onPersonalConfigRecovery: (event: { error: unknown }) =>
      recoveries.push(`${(event.error as Error).name}: ${(event.error as Error).message}`),
    importLegacy: () => I.readLegacyCliPersonalProviderConfig({ filePath: userPath }),
  });
  const tag = `reg\t${c.name}`;
  try {
    await runtime.start();
  } catch (error) {
    out(`${tag}\tstart`, `THROWS ${(error as Error).message}`);
    continue;
  }
  out(`${tag}\trecoveries`, recoveries);
  const snapshot = runtime.registryService.getSnapshot()!;
  const view = runtime.registryService.getView();
  out(`${tag}\tproviders`, view.providers.map((p: { providerId: string; templateId?: string; providerName?: string; models: Array<{ modelId: string }> }) =>
    `${p.providerId}|${p.templateId ?? ""}|${p.providerName ?? ""}|${p.models.map((m) => m.modelId).join(",")}`));
  out(`${tag}\tresolution-issues`, snapshot.resolution.issues.length);
  for (const rp of snapshot.resolution.resolvedProviders as Array<{ providerId: string; providerIssues: unknown[]; models: Array<{ modelId: string; issues: unknown[]; executable: boolean; selectable: boolean }> }>) {
    if (rp.providerIssues.length > 0) out(`${tag}\tprovider-issues\t${rp.providerId}`, rp.providerIssues);
    for (const m of rp.models) {
      if (m.issues.length > 0) out(`${tag}\tmodel-issues\t${rp.providerId}/${m.modelId}`, m.issues);
    }
  }
  const personalExists = (() => { try { readFileSync(personalPath); return true; } catch { return false; } })();
  out(`${tag}\tpersonal-file-written`, personalExists);
  const repo = new PN.NodeModelSelectionConfigRepository({ personalRepository: runtime.personalRepository });
  const configured = await repo.read();
  out(`${tag}\tconfigured-default`, configured ?? null);
  const initial = P.resolveInitialModelSelection({ configuredDefault: configured, registry: view });
  out(`${tag}\tinitial`, initial);
  const facade = PN.createNodeModelSelectionFacade(runtime.registryService);
  const defaultView = facade.getView(configured);
  out(`${tag}\tpreferred`, defaultView.preferredSelection ?? null);
  for (const s of c.selections) {
    const v = facade.getView(undefined, undefined, { selection: s });
    out(`${tag}\teffective\t${JSON.stringify(s)}`, { effectiveSelection: v.effectiveSelection ?? null, selectionIssue: v.selectionIssue ?? null });
    out(`${tag}\tvalidate\t${JSON.stringify(s)}`, runtime.registryService.validateSelection(s));
  }
  for (const p of view.providers as Array<{ providerId: string; config: unknown; models: Array<{ modelId: string; config: unknown }> }>) {
    if (p.providerId.startsWith("builtin") || p.providerId.startsWith("account")) continue;
    out(`${tag}\tprovider-config\t${p.providerId}`, maskedConfig(P.serializeRegistryProviderConfig(p.config)));
    for (const m of p.models) {
      const mc = P.serializeRegistryModelConfig(m.config) as Record<string, any>;
      out(`${tag}\tmodel-config\t${p.providerId}/${m.modelId}`, mc);
      const specs = mc.optionSpecs ?? {};
      const levels: string[] = specs.reasoningLevel?.values ?? [];
      try {
        const maps = OM.compileModelOptionMaps({ reasoningLevel: specs.reasoningLevel, maxOutputTokens: specs.maxOutputTokens });
        for (const level of levels) {
          out(`${tag}\tbody\t${p.providerId}/${m.modelId}\t${level}`, maps.apply({}, { reasoningLevel: level, maxOutputTokens: specs.maxOutputTokens?.max ?? 32000 }));
        }
      } catch (error) {
        out(`${tag}\tbody\t${p.providerId}/${m.modelId}`, `THROWS ${(error as Error).message}`);
      }
    }
  }
  runtime.dispose();
}
console.log(`${lines} lines\t${outFile}`);
process.exit(0);
