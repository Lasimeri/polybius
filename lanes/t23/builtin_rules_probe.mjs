// Lane t23 run 50, item 3: what the ORIGINAL's resolver (packages/provider, dist/resolver.js) makes of
// a personal provider's model from the built-in model rules by its id. Pinned in
// crates/polybius/src/chat_runtime.rs (`screen_registry`), which applies the input formats alone.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/builtin_rules_probe.mjs [shape]
// With the word "shape" it prints the names of the answer's members and writes nothing.
// node 26.15.0; 24.14.0 is not measured. The rules are the original's config/provider/zcode-builtin.json; the
// script fails when the port's shortened copy (crates/polybius/src/zcode_builtin.json) holds other model rules.
// `modelRules` and `modelApiRules` go in (without the second no openai-compatible model has its output
// map and the resolver answers an issue); the lists by provider site and by template stay empty.
// One JSON object per row, in builtin_rules_probe.out:
//   { id, kind, own, rules, config }
//   own:    the configured model's own input format, a rule of its exact id, or null.
//   rules:  the patterns of the bundle that match the id, in the bundle's order, by this script's
//           RegExp ^(?:..)$ without regard to case (the resolver heeds no case: the row QWEN3.8-MAX).
//   config: the WHOLE resolved configuration: window, the five input switches, output, the other
//           switches, the option specs.
import { readFileSync, writeFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const BUILD = new URL("../../../ref/ZCodium-build/", import.meta.url);
const schema = await import(new URL("packages/provider/dist/config/schema.js", BUILD).href);
const { ProviderConfigResolver } = await import(new URL("packages/provider/dist/resolver.js", BUILD).href);
const bundle = (url) => JSON.parse(readFileSync(fileURLToPath(url), "utf8")).config.modelConfigRules;
const { modelRules, modelApiRules } = bundle(new URL("config/provider/zcode-builtin.json", BUILD));
if (!isDeepStrictEqual(modelRules, bundle(new URL("../../crates/polybius/src/zcode_builtin.json", import.meta.url)).modelRules)) {
  throw new Error("the port's copy holds other model rules");
}

const resolve = (id, own) => new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [{
    providerId: "local", providerName: "local",
    config: {
      group: "standard-personal", access: { type: "api-key", apiKey: "k" },
      api: { type: "openai-chat-completions", baseUrl: "http://127.0.0.1:9/v1" }, personalModelIds: [id],
    },
  }] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules, modelApiRules, providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({
    providerModelRules: own ? [{ providerId: "local", modelId: id, config: { properties: { inputFormat: own } } }] : [],
    manualProviderModelRules: [],
  }),
  accountProviders: schema.parseProviderConfigMap([]),
});

if (process.argv[2] === "shape") {
  const answer = resolve("some-model");
  const kind = answer.registryProviders?.constructor.name;
  const provider = [...(answer.registryProviders ?? [])][0];
  console.log(JSON.stringify({
    answer: Object.keys(answer), kind, issues: JSON.stringify(answer.issues).slice(0, 400), provider: Object.keys(provider ?? {}),
    models: JSON.stringify(provider?.models ?? null).slice(0, 900),
  }));
  process.exit(0);
}

const FAMILIES = [
  "glm-5", "glm-5.2", "glm-5v-turbo", "glm-4.7", "glm-4.6v", "glm-4.1v-thinking-flash", "glm-4v-flash", "codegeex-4", "charglm-4", "emohaa",
  "gpt-5.6-sol", "gpt-5.3-codex", "gpt-6-astra", "gpt-5.4", "gpt-5.4-mini", "claude-opus-5", "claude-haiku-4-5", "claude-mythos-5-1",
  "grok-4.6", "grok-build-0.1", "kimi-k3", "k3", "kimi-k2.7-code", "kimi-k2.6", "moonshot-v1-8k", "moonshot-v1-8k-vision-preview",
  "MiniMax-M3", "MiniMax-M2.7", "deepseek-v4-flash", "deepseek-flash", "qwen3.8-max", "qwen3.5-plus", "qwen3-max", "qwen-plus", "qwen-flash",
  "qwen3-vl-plus", "qwen3.7-max", "qwen3.6-flash", "qwen3.8-omni-flash", "mimo-v2.5", "mimo-v2-omni", "mimo-v2-flash",
];
const TWO = ["glm-5.3-flash", "glm-5.1-highspeed", "glm-4.6v-flash", "k3-256k", "kimi-k3-256k", "qwen3.7-max-2026-06-08", "MiniMax-M2.7-highspeed"];
const LOCAL = [
  "some-model", "qwen3.8-35b", "QWEN3.8-MAX", "Qwen3.8-Max", "minimax-m3", "Kimi-K3", "qwen3.8-max-Q4_K_M", "qwen3.8-max_Q4_K_M", "qwen3.8-flash.gguf",
  "qwen3.8-max-Q4_K_M.gguf", "/models/qwen3.8-max-Q4_K_M.gguf", "org/qwen3.8-flash", "qwen3.8-flash:latest", "/models/Kimi-K3.gguf", "gpt-5.4.gguf",
];
const format = (image, video, pdf) => ({ supportsText: true, supportsImage: image, supportsVideo: video, supportsAudio: false, supportsPdf: pdf });
const rows = [];
const add = (kind, id, own = null) => {
  const answer = resolve(id, own);
  if (answer.issues.length !== 0) throw new Error(`issues for ${id}`);
  const models = answer.registryProviders[0].models;
  if (models.length !== 1) throw new Error(`${models.length} models for ${id}`);
  const rules = modelRules.map((rule) => rule.modelMatch).filter((pattern) => new RegExp(`^(?:${pattern})$`, "i").test(id));
  rows.push({ id, kind, own, rules, config: models[0].config });
};
for (const id of FAMILIES) add("family", id);
for (const id of TWO) add("two", id);
for (const id of LOCAL) add("local", id);
add("own", "qwen3.8-max", format(false, false, false));
add("own", "some-model", format(true, true, true));
add("own", "glm-5", format(true, false, false));
add("own", "kimi-k3", format(false, true, false));

const record = rows.map((row) => JSON.stringify(row)).join("\n") + "\n";
if (/[^\x0a\x20-\x7e]/.test(record)) throw new Error("the record is not ASCII");
if (/home|1TB|NVMe|https?:|127\.0/.test(record)) throw new Error("a path or a host stands in the record");
writeFileSync(fileURLToPath(new URL("builtin_rules_probe.out", import.meta.url)), record);
const image = (row) => row.config.properties?.inputFormat?.supportsImage;
console.log(JSON.stringify({
  node: process.version, rows: rows.length, bytes: record.length, pictures: rows.filter(image).length,
  local: rows.filter((row) => row.kind === "local").map((row) => [row.id, row.rules.length, image(row)]),
  two: rows.filter((row) => row.kind === "two").map((row) => [row.id, row.rules.length, image(row)]),
  own: rows.filter((row) => row.kind === "own").map((row) => [row.id, image(row)]),
}));
