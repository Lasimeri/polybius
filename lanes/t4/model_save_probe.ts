// Lane t4, BRIEF-4: pins what the ORIGINAL writes when `/model` or `/effort` saves the default
// selection (cli/src/tui-prompt-handler.ts `saveDefaultModelSelection` ->
// NodeModelSelectionConfigRepository.saveConfiguredDefault over the process runtime's
// NodePersonalProviderConfigRepository, whose importLegacy is readLegacyCliPersonalProviderConfig
// of the user file; process-provider-registry-runtime.ts). Polling is off (pollingIntervalMs
// false) so the probe ends; it does not change what one save writes.
// Per case, in its own directory under lanes/t4/scratch/model-save/<stamp>/<case>: the returned
// selection or the error, the personal file's text (JSON-escaped, one line), its mode, and every
// entry left under the case directory with its mode (lock or temporary files, data root marker).
// No network. Printout: lanes/t4/scratch/model-save-out/<stamp>.txt; stdout: line count and path.
// Part 2: the `/locale` save (updateUiLocaleInFileConfig on the user file), 4 cases.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/model_save_probe.ts
import { appendFileSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { PK, scratch } from "./guard.ts";

const B = `${PK}/bootstrap/src/app`;
const I = await import(`${B}/legacy-cli-personal-provider-config-importer.ts`);
const PNS = `${PK}/bootstrap/node_modules/@zcode/provider-node/src`;
const PR = await import(`${PNS}/personal-provider-config-repository.ts`);
const MR = await import(`${PNS}/model-selection-config-repository.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/model-save/${stamp}`;
const outDir = `${scratch}/model-save-out`;
mkdirSync(outDir, { recursive: true });
mkdirSync(root, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
let lines = 0;
const out = (label: string, value: unknown) => {
  lines += 1;
  const s = typeof value === "string" ? value : (JSON.stringify(value) ?? "undefined");
  appendFileSync(outFile, `${label}\t${s.split(root).join("<ROOT>").split("\n").join("\\n")}\n`);
};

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
const personalTwo = {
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
};
const sel = (providerId: string, modelId: string, reasoningLevel?: string) =>
  reasoningLevel === undefined ? { providerId, modelId } : { providerId, modelId, options: { reasoningLevel } };

const listing = (dir: string): string[] => {
  const entries: string[] = [];
  const walk = (d: string) => {
    for (const name of readdirSync(d).sort()) {
      const p = `${d}/${name}`;
      const st = lstatSync(p);
      const kind = st.isDirectory() ? "d" : st.isSymbolicLink() ? "l" : "f";
      entries.push(`${p.slice(dir.length + 1)}:${kind}:${(st.mode & 0o7777).toString(8)}${kind === "f" ? `:${st.size}` : ""}`);
      if (st.isDirectory()) walk(p);
    }
  };
  walk(dir);
  return entries;
};

type Step = { selection: unknown };
type Case = { name: string; legacy?: string; personal?: string; steps: Step[] };
const cases: Case[] = [
  { name: "legacy-first", legacy: JSON.stringify(llama), steps: [{ selection: sel("local", "m1", "disabled") }, { selection: sel("local", "m1", "enabled") }, { selection: undefined }] },
  { name: "legacy-no-level", legacy: JSON.stringify(llama), steps: [{ selection: sel("local", "m1") }] },
  { name: "personal-existing", legacy: JSON.stringify(llama), personal: JSON.stringify(personalTwo), steps: [{ selection: sel("b", "y1", "enabled") }] },
  { name: "personal-pretty", personal: JSON.stringify(personalTwo, null, 4), steps: [{ selection: sel("a", "x2", "disabled") }] },
  { name: "personal-broken", legacy: JSON.stringify(llama), personal: '{ "schemaVersion": 1, }', steps: [{ selection: sel("local", "m1", "enabled") }] },
  { name: "personal-future", personal: JSON.stringify({ ...personalTwo, schemaVersion: 9 }), steps: [{ selection: sel("a", "x1", "enabled") }] },
  { name: "legacy-broken", legacy: '{ "model": "local/m1", }', steps: [{ selection: sel("local", "m1", "enabled") }] },
  { name: "legacy-zod", legacy: JSON.stringify({ model: "nomodel" }), steps: [{ selection: sel("local", "m1", "enabled") }] },
  { name: "legacy-unsupported", legacy: JSON.stringify({ provider: { n: { kind: "openai-compatible", options: { apiKeyRequired: false } } } }), steps: [{ selection: sel("n", "m", "enabled") }] },
  { name: "legacy-template", legacy: JSON.stringify({ provider: { "builtin:zai": { kind: "anthropic", options: { apiKey: KEY } } }, model: "builtin:zai/glm-4.6" }), steps: [{ selection: sel("zai-api", "GLM-5.3", "max") }] },
  { name: "nothing", steps: [{ selection: sel("x", "y", "high") }] },
  { name: "selection-invalid", legacy: JSON.stringify(llama), steps: [{ selection: sel("local", "", "enabled") }, { selection: { providerId: "local", modelId: "m1", options: {} } }] },
];

out("umask", (process.umask() & 0o777).toString(8));
for (const c of cases) {
  const dir = `${root}/${c.name}`;
  const legacyFile = `${dir}/.zcodium/cli/config.json`;
  const personalFile = `${dir}/.zcodium/v2/provider_config.json`;
  mkdirSync(dir, { recursive: true });
  if (c.legacy !== undefined) {
    mkdirSync(`${dir}/.zcodium/cli`, { recursive: true });
    writeFileSync(legacyFile, c.legacy);
  }
  if (c.personal !== undefined) {
    mkdirSync(`${dir}/.zcodium/v2`, { recursive: true });
    writeFileSync(personalFile, c.personal);
  }
  out(`${c.name}\tbefore`, listing(dir));
  const personal = new PR.NodePersonalProviderConfigRepository({
    filePath: personalFile,
    importLegacy: () => I.readLegacyCliPersonalProviderConfig({ filePath: legacyFile }),
    pollingIntervalMs: false,
  });
  const repo = new MR.NodeModelSelectionConfigRepository({ personalRepository: personal });
  let step = 0;
  for (const s of c.steps) {
    step += 1;
    const before = existsSync(personalFile) ? readFileSync(personalFile, "utf8") : null;
    try {
      const result = await repo.saveConfiguredDefault(s.selection as never);
      out(`${c.name}\t${step}\tresult`, result ?? null);
    } catch (error) {
      out(`${c.name}\t${step}\tresult`, `THROWS ${(error as Error).name}: ${(error as Error).message}`);
    }
    const after = existsSync(personalFile) ? readFileSync(personalFile, "utf8") : null;
    out(`${c.name}\t${step}\tchanged`, before !== after);
    out(`${c.name}\t${step}\ttext`, after === null ? null : JSON.stringify(after));
    out(`${c.name}\t${step}\tlisting`, listing(dir));
  }
  repo.dispose?.();
  personal.dispose?.();
}

// `/locale` without an app (tui-prompt-handler.ts setLocale): updateUiLocaleInFileConfig on the
// user file; per case the result or error, the file's text and mode, and the listing.
const FC = await import(`${PK}/adapters/src/config/file-config.adapter.ts`);
const localeCases: Array<[string, string | undefined, string]> = [
  ["locale-llama", JSON.stringify(llama), "zh-CN"],
  ["locale-nothing", undefined, "en-US"],
  ["locale-broken", '{ "ui": { "theme": "dark" }, }', "zh-CN"],
  ["locale-ui-kept", JSON.stringify({ ui: { theme: "light", locale: "en-US" }, model: "local/m1" }), "zh-CN"],
];
for (const [name, text, locale] of localeCases) {
  const dir = `${root}/${name}`;
  const file = `${dir}/.zcodium/cli/config.json`;
  mkdirSync(dir, { recursive: true });
  if (text !== undefined) {
    mkdirSync(`${dir}/.zcodium/cli`, { recursive: true });
    writeFileSync(file, text);
  }
  out(`${name}\tbefore`, listing(dir));
  try {
    const result = await FC.updateUiLocaleInFileConfig(file, locale);
    out(`${name}\t1\tresult`, { ...result, path: result.path === file ? "<FILE>" : result.path });
  } catch (error) {
    out(`${name}\t1\tresult`, `THROWS ${(error as Error).name}: ${(error as Error).message}`);
  }
  out(`${name}\t1\ttext`, existsSync(file) ? JSON.stringify(readFileSync(file, "utf8")) : null);
  out(`${name}\t1\tlisting`, listing(dir));
}
console.log(`${lines} lines\t${outFile}`);
process.exit(0);
