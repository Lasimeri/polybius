// Lane t18 run 20: the original's provider registry on the catalog without the templates of
// Chinese vendors (lanes/t18/builtin_catalog.jq). What a key for a template that stays gives, and
// what is left of a key, written earlier, for a template that is gone. The composition is that of
// lanes/t4/model_side_probe.ts (part R). No network: files only, no remote source.
// Writes lanes/t18/builtin_catalog_probe.out ("case<TAB>label<TAB>json"), read by the tests of
// crates/polybius/src/chat_config.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/builtin_catalog_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
type Any = any;
const REF = "/path/to/polybius-dev/ref/ZCodium-build";
const PK = `${REF}/apps/zcode-cli/packages`;
const root = process.cwd();
if (!homedir().startsWith(`${root}/lanes/t18/scratch`)) throw new Error("HOME must be under lanes/t18/scratch");
const base = `${root.replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/builtin-catalog`;
mkdirSync(base, { recursive: true });
const I = await import(`${PK}/bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts`);
const PN = await import(`${PK}/bootstrap/node_modules/@zcode/provider-node/src/index.ts`);
const P = await import(`${PK}/bootstrap/node_modules/@zcode/provider/src/index.ts`);
const OM = await import(`${REF}/packages/model-option-map/src/index.ts`);

const made = Bun.spawnSync(["jq", "-Rnrf", `${root}/lanes/t18/builtin_catalog.jq`, `${REF}/config/provider/zcode-builtin.json`]);
if (made.exitCode !== 0) throw new Error("the filter failed");
const catalog = `${base}/catalog.json`;
writeFileSync(catalog, made.stdout);

const KEY = "placeholder-not-a-key";
const sel = (providerId: string, modelId: string) => ({ providerId, modelId });
const personal = (id: string, model: string) => JSON.stringify({
  schemaVersion: 1,
  config: {
    providerConfigRules: { providerRules: [{ providerId: id, templateId: id, config: { group: "standard-personal", access: { type: "api-key", apiKey: KEY } } }] },
    modelConfigRules: { providerModelRules: [], manualProviderModelRules: [] },
    defaultModelSelection: sel(id, model),
  },
});
const legacy = JSON.stringify({ provider: { "builtin:zai": { kind: "anthropic", options: { apiKey: KEY } } }, model: "builtin:zai/glm-4.6" });
const lines: string[] = [];
for (const c of [
  { name: "template-stays", personal: personal("anthropic", "claude-opus-5"), asks: [sel("anthropic", "claude-opus-5"), sel("anthropic", "nope")] },
  { name: "legacy-of-a-removed-one", user: legacy, asks: [sel("zai-api", "GLM-5.3"), sel("builtin:zai", "glm-4.6")] },
  { name: "personal-of-a-removed-one", personal: personal("deepseek", "deepseek-v4-pro"), asks: [sel("deepseek", "deepseek-v4-pro")] },
] as Any[]) {
  const dir = `${base}/${c.name}`;
  mkdirSync(dir, { recursive: true });
  const out = (label: string, value: unknown) => lines.push(`${c.name}\t${label}\t${JSON.stringify(value ?? null).replaceAll(base, "SCRATCH").replace(/[^\x20-\x7e]/g, (one) => `\\u${one.charCodeAt(0).toString(16).padStart(4, "0")}`)}`);
  if (c.user) writeFileSync(`${dir}/config.json`, c.user);
  // The directory is used again by every run: a second run reads the layer the first one imported
  // and wrote, which gives the same rows.
  if (c.personal) writeFileSync(`${dir}/provider_config.json`, c.personal);
  out("input", { user: c.user ?? null, personal: c.personal ?? null });
  const recoveries: string[] = [];
  const runtime = new PN.NodeProviderRegistryRuntime({
    zcodeBuiltinFilePath: catalog, personalFilePath: `${dir}/provider_config.json`, personalPollingIntervalMs: false, watch: false,
    onPersonalConfigRecovery: (event: Any) => recoveries.push(event.error.message),
    importLegacy: () => I.readLegacyCliPersonalProviderConfig({ filePath: `${dir}/config.json` }),
  });
  await runtime.start();
  const view = runtime.registryService.getView();
  out("recoveries", recoveries);
  out("providers", view.providers.map((p: Any) => [p.providerId, p.models.map((m: Any) => m.modelId)]));
  for (const p of runtime.registryService.getSnapshot()!.resolution.resolvedProviders as Any[])
    out("issues", [p.providerId, p.providerIssues, p.models.map((m: Any) => [m.modelId, m.executable, m.selectable, m.issues])]);
  const configured = await new PN.NodeModelSelectionConfigRepository({ personalRepository: runtime.personalRepository }).read();
  out("configured", configured);
  out("initial", P.resolveInitialModelSelection({ configuredDefault: configured, registry: view }));
  const facade = PN.createNodeModelSelectionFacade(runtime.registryService);
  for (const ask of c.asks) {
    const answer = facade.getView(undefined, undefined, { selection: ask });
    out("effective", [ask, answer.effectiveSelection ?? null, answer.selectionIssue ?? null]);
  }
  for (const p of view.providers as Any[]) for (const m of p.models) {
    const specs = (P.serializeRegistryModelConfig(m.config) as Any).optionSpecs ?? {};
    const maps = OM.compileModelOptionMaps({ reasoningLevel: specs.reasoningLevel, maxOutputTokens: specs.maxOutputTokens });
    for (const level of specs.reasoningLevel?.values ?? []) out("body", [`${p.providerId}/${m.modelId}`, level, JSON.stringify(maps.apply({}, { reasoningLevel: level, maxOutputTokens: specs.maxOutputTokens?.max ?? 32000 }))]);
  }
  runtime.dispose();
}
writeFileSync(`${root}/lanes/t18/builtin_catalog_probe.out`, `${lines.join("\n")}\n`);
console.log(`builtin_catalog_probe: ${lines.length} lines, catalog ${made.stdout.length} bytes, machine paths ${lines.filter((l) => l.includes("/media/") || l.includes("/home/")).length}`);
process.exit(0);
