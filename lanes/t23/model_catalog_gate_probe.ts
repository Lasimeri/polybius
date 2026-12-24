// Lane t23 run 21: can a model without levels or without a context window reach the ORIGINAL's
// app/model-catalog-port.ts? One JSON object per line:
//   { case, config, gate: { ok } | { issues }, listed: { answer } | { fails } }
//     gate:   createRegistryModelConfig(parseModelConfig(config)), the only way of a model into the
//             registry (packages/provider/src/resolver.ts).
//     listed: listModels() of a port whose view holds that configuration although the gate may have
//             refused it; fails = the name of the error (its text is bun's own).
// ASCII. Writes no file but its record.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/model_catalog_gate_probe.ts
import fs from "node:fs";
type Json = any;
Bun.plugin({
  name: "no node:sea",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const { createModelCatalogPort } = await import(`${BUILD}/apps/zcode-cli/packages/bootstrap/src/app/model-catalog-port.ts`);
const { createRegistryModelConfig } = await import(`${BUILD}/packages/provider/src/resolver.ts`);
const { parseModelConfig } = await import(`${BUILD}/packages/provider/src/config/schema.ts`);

const properties = {
  requiresMfjsToolSchema: false, contextWindow: 1000,
  inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
  outputFormat: { supportsText: true },
  supportsToolCall: true, supportsJsonSchemaOutput: false, supportsNativeWebSearch: false, supportsMidConversationSystem: true,
};
const levels = { values: ["low", "high"], map: "{'reasoning': {'effort': reasoningLevel}}" };
const limit = { max: 10, map: "{'max_tokens': maxOutputTokens}" };
const complete = { enabled: true, properties, optionSpecs: { reasoningLevel: levels, maxOutputTokens: limit } };
const { contextWindow: _, ...windowless } = properties;
const cases: Record<string, Json> = {
  complete,
  "no-specifications": { enabled: true, properties },
  "no-level-specification": { ...complete, optionSpecs: { maxOutputTokens: limit } },
  "level-specification-null": { ...complete, optionSpecs: { reasoningLevel: null, maxOutputTokens: limit } },
  "no-values": { ...complete, optionSpecs: { reasoningLevel: { map: levels.map }, maxOutputTokens: limit } },
  "empty-values": { ...complete, optionSpecs: { reasoningLevel: { ...levels, values: [] }, maxOutputTokens: limit } },
  "no-window": { ...complete, properties: windowless },
  "window-null": { ...complete, properties: { ...properties, contextWindow: null } },
};
const LOG: string[] = [];
for (const [name, input] of Object.entries(cases)) {
  let parsed: Json;
  let gate: Json;
  try {
    parsed = parseModelConfig(input);
    const result = createRegistryModelConfig(parsed);
    gate = result.ok ? { ok: true } : { issues: result.issues };
  } catch (error: Json) { gate = { unreadable: error?.name }; }
  let listed: Json;
  const view = { revision: 1, providers: [{ providerId: "a", models: [{ modelId: "m", config: parsed ?? input }] }] };
  try { listed = { answer: createModelCatalogPort({ registry: { getView: () => view } as Json, currentSelection: () => undefined }).listModels() }; }
  catch (error: Json) { listed = { fails: error?.name }; }
  LOG.push(JSON.stringify({ case: name, config: input, gate, listed }).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
}
fs.writeFileSync(`${process.cwd()}/lanes/t23/model_catalog_gate_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
process.exit(0);
