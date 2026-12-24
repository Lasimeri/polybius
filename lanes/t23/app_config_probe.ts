// Lane t23 run 18: the ORIGINAL's app/app-config-options.ts and app/model-catalog-port.ts.
// One JSON object per line:
//   kind "message":   { env, answer }: isMessageEnabled.
//   kind "overrides": { case, options, answer | absent }: createConfigCliOverrides.
//   kind "locale":    { requested, detected?, env, intl, answer }: resolveEffectiveLocale. detected
//     missing: the option is absent; null: it is null. intl: the locale that the stand-in for
//     Intl.DateTimeFormat answers, null for undefined, { throws: true } for one that fails. No
//     locale of this machine is read.
//   kind "result":    { case, files, detected?, same, ui, port, rest }: resolveEffectiveConfigResult
//     over createConfig: same = the very same object came back; ui = config.ui of the answer;
//     port = ui.locale of its configPort; rest = nothing but ui.locale differs from the input.
//   kind "catalog":   { case, calls: [{ view, current?, answer }] }: ONE port of
//     createModelCatalogPort, listed once per call; view = the providers the registry has then.
// ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/app_config_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
Bun.plugin({
  name: "no node:sea",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const app = await import(`${PACKAGES}/bootstrap/src/app/app-config-options.ts`);
const { createModelCatalogPort } = await import(`${PACKAGES}/bootstrap/src/app/model-catalog-port.ts`);
const { createConfig } = await import(`${PACKAGES}/adapters/dist/config/index.js`);

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/app-config-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const LOG: string[] = [];
const say = (row: Json) =>
  LOG.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

for (const value of [undefined, "1", "true", "0", "false", "TRUE", "yes", "", " 1", "1 "]) {
  const env = value === undefined ? {} : { ZCODE_MESSAGE_ENABLED: value };
  say({ kind: "message", env, answer: app.isMessageEnabled(env) });
}

const overrides: Record<string, Json> = {
  nothing: {},
  "empty-runtime-config": { runtimeConfig: {} },
  mode: { runtimeConfig: { mode: "plan" } },
  allow: { runtimeConfig: { toolAllowlist: ["Read", "Bash", "Read"] } },
  "allow-empty": { runtimeConfig: { toolAllowlist: [] } },
  disallow: { runtimeConfig: { toolDisallowlist: ["Write"] } },
  "disallow-empty": { runtimeConfig: { toolDisallowlist: [] } },
  locale: { uiLocale: "zh-CN" },
  "locale-auto": { uiLocale: "auto" },
  "detected-only": { uiDetectedLocale: "zh-CN" },
  everything: { uiLocale: "en-US", runtimeConfig: { toolDisallowlist: ["Write"], toolAllowlist: ["Read"], mode: "yolo" } },
};
for (const [name, options] of Object.entries(overrides)) {
  const answer = app.createConfigCliOverrides(options);
  say({ kind: "overrides", case: name, options, ...(answer === undefined ? { absent: true } : { answer }) });
}

const real = Intl.DateTimeFormat;
const withIntl = (intl: Json, run: () => Json) => {
  (Intl as Json).DateTimeFormat = () => {
    if (intl?.throws) throw new Error("no Intl");
    return { resolvedOptions: () => ({ locale: intl ?? undefined }) };
  };
  try { return run(); } finally { (Intl as Json).DateTimeFormat = real; }
};
const ABSENT = Symbol("absent");
const locales: [string, Json, Json, Json][] = [
  ["zh-CN", ABSENT, { LANG: "en_US.UTF-8" }, "en-US"],
  ["en-US", "zh-CN", { LANG: "zh_CN.UTF-8" }, "zh-CN"],
  ["fa-IR", null, {}, "en-US"],
  ["auto", "zh-CN", { LANG: "en_US.UTF-8" }, "en-US"],
  ["auto", "zh-TW", {}, "en-US"],
  ["auto", "fa", {}, "en-US"],
  ["auto", "de-DE", { LANG: "zh_CN.UTF-8" }, "zh-CN"],
  ["auto", "", { LANG: "zh_CN.UTF-8" }, "zh-CN"],
  ["auto", null, { LANG: "zh_CN.UTF-8" }, "zh-CN"],
  ["auto", ABSENT, { LANG: "zh_CN.UTF-8" }, "en-US"],
  ["auto", ABSENT, { LC_ALL: "fa_IR", LANG: "zh_CN.UTF-8" }, "en-US"],
  ["auto", ABSENT, { LANG: "C" }, "zh-CN"],
  ["auto", ABSENT, { LANG: "de_DE.UTF-8" }, "zh-CN"],
  ["auto", ABSENT, {}, "zh-Hans-CN"],
  ["auto", ABSENT, {}, "de-DE"],
  ["auto", ABSENT, {}, null],
  ["auto", ABSENT, { LANG: "zh_CN.UTF-8" }, { throws: true }],
  ["auto", ABSENT, {}, { throws: true }],
];
for (const [requested, detected, env, intl] of locales) {
  const options = { env, ...(detected === ABSENT ? {} : { uiDetectedLocale: detected }) };
  const answer = withIntl(intl, () => app.resolveEffectiveLocale(requested, options));
  say({ kind: "locale", requested, ...(detected === ABSENT ? {} : { detected }), env, intl, answer });
}

const json = (value: unknown) => JSON.stringify(value);
const results: Record<string, { files?: Record<string, string>; detected?: Json }> = {
  "default-detected": { detected: "zh-CN" },
  "default-null": { detected: null },
  "fixed": { files: { "user/config.json": json({ ui: { locale: "zh-CN" } }) }, detected: "en-US" },
  "auto-with-theme": { files: { "user/config.json": json({ ui: { locale: "auto", theme: "dark" }, permission: { allowedTools: ["Read"] } }) }, detected: "fa-IR" },
};
for (const [name, { files = {}, detected }] of Object.entries(results)) {
  const place = join(SCRATCH, name);
  for (const path of ["work/readme", ...Object.keys(files)]) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), files[path] ?? "");
  }
  const given = createConfig({ env: {}, userConfigPath: join(place, "user/config.json"), workingDirectory: join(place, "work") });
  const answer = app.resolveEffectiveConfigResult(given, { env: {}, uiDetectedLocale: detected });
  const without = (result: Json) => json({ ...result.config, ui: { ...result.config.ui, locale: "" } });
  say({
    kind: "result", case: name, files, detected, same: answer === given, ui: answer.config.ui,
    port: answer.configPort.getAll().ui.locale,
    rest: without(answer) === without(given) && answer.sources === given.sources && answer.configPort === given.configPort,
  });
}

// The catalog. `values`: the levels; `window`: undefined leaves the member out.
const model = (modelId: string, values: string[], window?: number) => ({
  modelId, config: { optionSpecs: { reasoningLevel: { values } }, properties: window === undefined ? {} : { contextWindow: window } },
});
const provider = (providerId: string, name: Json, ...models: Json[]) => ({ providerId, ...(name === undefined ? {} : { providerName: name }), models });
const two = [provider("a", "Name A", model("m1", ["low", "high"], 1000), model("m2", [], 2000)), provider("b", undefined, model("m1", ["max"]))];
const catalogs: Record<string, { view: Json[]; current?: Json }[]> = {
  empty: [{ view: [] }],
  "no-models": [{ view: [provider("a", "A")] }],
  "two-providers": [{ view: two }],
  "current-by-both-ids": [{ view: two, current: { providerId: "b", modelId: "m1", options: { reasoningLevel: "low" } } }],
  "current-gone": [{ view: two, current: { providerId: "b", modelId: "m2" } }],
  names: [{ view: [provider("a", null, model("m", [])), provider("b", "", model("m", [])), provider("c", "  \t", model("m", [])), provider("d", "  D d ", model("m", [])), provider("e", "\ufeff\u00a0E\u3000", model("m", []))] }],
  "changes-between-calls": [
    { view: two, current: { providerId: "a", modelId: "m1" } },
    { view: [provider("a", "Renamed", model("m2", ["one"], 5))], current: { providerId: "a", modelId: "m2" } },
    { view: [] },
  ],
};
for (const [name, calls] of Object.entries(catalogs)) {
  let now = calls[0]!;
  const port = createModelCatalogPort({ registry: { getView: () => ({ revision: 1, providers: now.view }) }, currentSelection: () => now.current });
  const rows = calls.map((call) => { now = call; return { ...call, answer: port.listModels() }; });
  say({ kind: "catalog", case: name, calls: rows });
}
fs.writeFileSync(`${process.cwd()}/lanes/t23/app_config_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
process.exit(0);
