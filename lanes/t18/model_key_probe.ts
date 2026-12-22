// Lane t18 run 5, item 5 (R-T18-10): a user file that declares provider `local` with models m1
// and m2 and selects `local/m1`, and a project `zcode.json` with `{"model":"local/m2"}`. Printed:
// the merged runtime configuration's `model` key and the layer it comes from (createConfig), and
// the default model selection the standalone CLI takes from the user file (the legacy importer
// that seeds the personal provider repository, process-provider-registry-runtime.ts).
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/model_key_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const { createConfig } = await import(`${R}/adapters/src/config/config-factory.ts`);
const { readLegacyCliPersonalProviderConfig, importLegacyCliConfiguredDefault } = await import(
  `${R}/bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts`
);
const base = `${scratch}model-key-${Date.now()}`;
const project = `${base}/project`;
mkdirSync(`${project}/.git`, { recursive: true });
const user = `${base}/home/.zcodium/cli/config.json`;
mkdirSync(`${base}/home/.zcodium/cli`, { recursive: true });
const declared = {
  provider: { local: { kind: "openai-compatible", options: { baseURL: "http://127.0.0.1:9/v1", apiKey: "k-test" }, models: { m1: { limit: { context: 32768, output: 4096 } }, m2: { limit: { context: 16384, output: 2048 } } } } },
  model: "local/m1",
};
writeFileSync(user, JSON.stringify(declared));
writeFileSync(`${project}/zcode.json`, JSON.stringify({ model: "local/m2" }));
for (const withProject of [false, true]) {
  const result = createConfig({
    userConfigPath: user,
    workingDirectory: withProject ? project : `${base}/home`,
    env: { HOME: `${base}/home` },
  });
  const runtime = (result as Record<string, any>).runtimeConfig ?? (result as Record<string, any>).config;
  const model = typeof runtime?.get === "function" ? runtime.get("model") : runtime?.model;
  console.log(`createConfig project=${withProject}: result keys ${JSON.stringify(Object.keys(result))}; model ${JSON.stringify(model)}`);
  console.log(`  project files ${JSON.stringify((result as Record<string, any>).sources?.project ?? null).slice(0, 300)}`);
}
const legacy = await readLegacyCliPersonalProviderConfig({ filePath: user });
console.log(`legacy import defaultModelSelection ${JSON.stringify((legacy as Record<string, any>)?.config?.defaultModelSelection ?? (legacy as Record<string, any>)?.defaultModelSelection ?? null)}`);
console.log(`importLegacyCliConfiguredDefault(user file) ${JSON.stringify(importLegacyCliConfiguredDefault(declared))}`);
console.log(`importLegacyCliConfiguredDefault(project file) ${JSON.stringify(importLegacyCliConfiguredDefault({ model: "local/m2" }))}`);
