// Lane t23 run 54, the twelfth step: lines 541 to 570 of the ORIGINAL's bootstrap/src/app/create-app.ts
// (the model adapter, given or built, and the model runtime) with the member at 1010 and 1011 and the
// disposal of 1124 and 1291. The compiled file is loaded with two marks (before `const
// modelExecutionConfig` and before `const scriptWorkflowFacade`). Between them the builder of the
// execution configuration is the original's own, told; the builder of the adapter is a double that
// records its argument and builds nothing; the governor is not asked; the model runtime is the
// original's own over a registry without a provider. No adapter is asked for a model.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_model_probe.mjs [case]
// With the name of a case it prints that row's fields and writes no record.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
// One JSON object per case:
//   { case, files, env, given, retention, title, node, calls, adapter, execution, factory }
//   env:       options.env. given: the host hands an adapter in. retention, title: the options, null
//              where the host leaves them out.
//   calls:     [name, argument] in their order: the two builders, the switch on the adapter in use, then
//              the app's own member called with true and with false.
//   adapter:   "given" or "built": the one the runtime holds.
//   execution: what the original's builder of the execution configuration answers, without the VALUES of
//              its headers: { members, network }.
//   factory:   the name and the message of the error for a selection that the registry does not know,
//              [while the runtime is started, after its disposal, after a second one]. No disposal calls
//              the adapter: the probe throws where one does.
// "undefined" is a member that is undefined. SCRATCH is the folder of the case. ASCII: a character above
// it is written as the escape of its UTF-16 units. The probe deletes nothing.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv[2];
const SCRATCH = `${TEMPORARY}/app-model-${only ? "small" : "1"}`;
const OUT = fileURLToPath(new URL("./app_model_probe.out", import.meta.url));
const HOME = process.env.HOME;
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (!HOME.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");

const once = (text, part) => {
  const parts = text.split(part);
  if (parts.length !== 2) throw new Error(`${part.trim()} stands ${parts.length - 1} times`);
  return parts;
};
await import("./node_ts_hooks.mjs");
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    const first = "        const modelExecutionConfig = ";
    const last = "        const scriptWorkflowFacade = ";
    const member = "setModelIoFullRetentionEnabled: (enabled) => modelAdapter.setModelIoFullRetentionEnabled(enabled),";
    once(source, member);
    const [before, rest] = once(source, first);
    const [range, after] = once(rest, last);
    let told = once(range, "createRuntimeAiSdkModelExecutionConfig(").join("globalThis.EXECUTION(createRuntimeAiSdkModelExecutionConfig, ");
    told = once(told, "createModelAdapter(").join("globalThis.ADAPTER(");
    told = once(told, "getWorkflowConcurrencyGovernor()").join("undefined");
    return {
      format: "module", shortCircuit: true,
      source: `${before}${first}${told}        if (globalThis.AFTER({ ${member} }, modelFactory, modelAdapter, () => { providerModelRuntime?.dispose(); })) return {};\n${last}${after}`,
    };
  },
});
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
const schema = await import(`${BUILD}/packages/provider/dist/config/schema.js`);
const { ProviderConfigResolver } = await import(`${BUILD}/packages/provider/dist/resolver.js`);
const { ProviderRegistry } = await import(`${BUILD}/packages/provider/dist/registry.js`);
globalThis.fetch = () => { throw new Error("no network"); };
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const json = (value) => JSON.stringify(value);
const config = (more = {}) => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store" }, ...more }) });
const network = (values) => config({ network: values });
const EVERY = [
  "inputHistoryStore", "artifactStore", "imageProcessorPort", "sessionMailboxPort", "mcpPort", "executionPort", "pdfDocumentPort",
  "fileSystemPort", "httpClientPort",
];
const WHOLE = { httpProxy: "http://127.0.0.1:1", noProxy: "a.test,b.test", caCertFile: "/ca.pem", timeout: 1234 };
const cases = {
  "built": {},
  "built-with-the-switch-on": { retention: true },
  "built-with-the-switch-off": { retention: false },
  "given": { given: true },
  "given-with-the-switch-on": { given: true, retention: true },
  "given-with-the-switch-off": { given: true, retention: false },
  "given-with-a-network-and-a-limit": { given: true, files: config({ network: WHOLE, modelStream: { idleTimeoutMs: 4321 } }) },
  "an-environment": { env: { A: "b", EMPTY: "" } },
  "the-whole-network": { files: network(WHOLE) },
  "a-proxy-alone": { files: network({ httpProxy: "http://127.0.0.1:1" }) },
  "no-proxy-alone": { files: network({ noProxy: "a.test" }) },
  "a-certificate-alone": { files: network({ caCertFile: "/ca.pem" }) },
  // No case with empty values: the original refuses the whole user file for one (seen in a small run,
  // where the data root fell back to the home), so none reaches the range.
  "a-time-limit-alone": { files: network({ timeout: 1234 }) },
  "an-idle-limit": { files: config({ modelStream: { idleTimeoutMs: 4321 } }) },
  "the-title-cli": { title: "cli" },
  "the-title-electron": { title: "electron" },
};

const silent = { debug() {}, info() {}, warn() {}, error() {} };
const modelLogger = { ...silent, child: () => modelLogger };
const logger = { ...silent, child: (context) => (context?.module === "adapters.model" ? modelLogger : logger) };
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const [name, asked] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const { files = config(), env = {}, given = false, retention = null, title = null } = asked;
  const place = join(SCRATCH, name);
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), text.replaceAll("SCRATCH", place));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  const names = new Map([[logger, "a logger"], [modelLogger, "the model logger"]]);
  const calls = [];
  const adapter = (called) => {
    const port = {
      setModelIoFullRetentionEnabled: (enabled) => { calls.push(["the switch", enabled]); },
      createModel: () => { throw new Error("an adapter was asked for a model"); },
    };
    names.set(port, called);
    return port;
  };
  const told = (value) => {
    if (value === undefined) return "undefined";
    if (names.has(value)) return names.get(value);
    if (value === null || typeof value !== "object" || Array.isArray(value)) return value;
    return Object.fromEntries(Object.entries(value).map(([key, member]) => [key, told(member)]));
  };
  const row = { case: name, files, env, given, retention, title, node: process.version };
  globalThis.EXECUTION = (original, environment, options) => {
    names.set(environment, "options.env");
    calls.push(["createRuntimeAiSdkModelExecutionConfig", [told(environment), told(options)]]);
    const answer = original(environment, options);
    names.set(answer, "the execution configuration");
    row.execution = { members: Object.keys(answer).sort(), network: told(answer.network) };
    return answer;
  };
  globalThis.ADAPTER = (options) => {
    calls.push(["createModelAdapter", told(options)]);
    return adapter("built");
  };
  let reached = false;
  globalThis.AFTER = (app, modelFactory, modelAdapter, dispose) => {
    const ask = () => {
      try {
        modelFactory({ selection: { providerId: "nobody", modelId: "none" } });
      } catch (error) {
        return [error.name, error.message];
      }
      throw new Error("the factory made a model");
    };
    app.setModelIoFullRetentionEnabled(true);
    app.setModelIoFullRetentionEnabled(false);
    row.calls = [...calls];
    row.adapter = names.get(modelAdapter) ?? "UNKNOWN";
    row.factory = [ask()];
    for (let time = 0; time < 2; time += 1) {
      dispose();
      row.factory.push(ask());
    }
    if (calls.length !== row.calls.length) throw new Error("the disposal called the adapter");
    return (reached = true);
  };
  await createZCodeApp({
    sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env, providerRegistry,
    loggerFactory: { createLogger: () => logger },
    userConfigPath: join(place, "user/config.json"), runtimeConfig: { workingDirectory: "/w/Project One" }, sessionStore: {},
    ...Object.fromEntries(EVERY.map((member) => [member, {}])),
    ...(given ? { modelAdapter: adapter("given") } : {}),
    ...(retention === null ? {} : { modelIoFullRetentionEnabled: retention }),
    ...(title === null ? {} : { sourceTitle: title }),
  });
  if (!reached) throw new Error(`${name}: the range was not reached`);
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const text = json(row).replaceAll(place, "SCRATCH")
    .replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
  if (/\/(media|home|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine`);
  if (text.includes("UNKNOWN")) throw new Error(`${name}: an adapter that nobody named`);
  LOG.push(text);
}
if (only) {
  const { calls, adapter, execution, factory } = JSON.parse(LOG[0]);
  for (const call of calls) console.log("call", json(call).slice(0, 700));
  console.log("adapter", adapter, "execution", json(execution));
  for (const [kind, message] of factory) console.log("factory", kind, encodeURI(message));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
