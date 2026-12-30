// Rows of packages/services/src/model-provider/providerFacadeServices.ts, over values in memory
// alone: the original's own registry service and its two facades (packages/provider/src) over two
// doubled configuration sources and a doubled write target, every call recorded. Nothing is
// written, no connection is opened and no program is started. Every key, host and id is INVENTED.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/provider_facade_services_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/provider_facade_services_probe.ts record
//
// Kinds: meta (the configuration that both programs parse), descriptor, forward, event, eligible
// (the product of the switches, over a facade that is a double), eligible-real (over the real one),
// tester, catalog, selection (scripts; one entry of `after` for each step).
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const services = await import(
  `${PACKAGES}/services/src/model-provider/providerFacadeServices.ts`
);
const provider = await import(`${PACKAGES}/provider/src/index.ts`);
const parse = await import(`${PACKAGES}/provider/src/config/schema.ts`);

type Row = Record<string, any>;
const rows: Row[] = [];
const small = process.argv[2] === "small";

const warnings: string[] = [];
console.warn = (...args: unknown[]) => {
  const line = args.map(String).join(" ");
  const start = line.indexOf("ModelSelection View");
  warnings.push(start < 0 ? "NO KNOWN WARNING" : line.slice(start));
};

const completeModel = {
  properties: {
    requiresMfjsToolSchema: false,
    contextWindow: 200_000,
    inputFormat: {
      supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false,
      supportsPdf: false,
    },
    outputFormat: { supportsText: true },
    supportsToolCall: true,
    supportsJsonSchemaOutput: true,
    supportsNativeWebSearch: false,
    supportsMidConversationSystem: false,
  },
  optionSpecs: {
    reasoningLevel: { values: ["disabled"], map: "{}" },
    maxOutputTokens: { max: 32_000, map: "{'max_tokens': maxOutputTokens}" },
  },
  enabled: true,
};
const personal = (providerId: string, enabled: boolean, api: Row | undefined): Row => ({
  providerId,
  providerName: `Name ${providerId}`,
  enabled,
  config: {
    group: "standard-personal",
    access: { type: "api-key", apiKey: `invented-${providerId}` },
    ...(api ? { api } : {}),
    personalModelIds: ["m-one", "m-two", "m-off", "x-incomplete"],
  },
});
const api = (host: string): Row => ({
  type: "openai-responses", baseUrl: `https://${host}.example.com`,
});
const input = {
  personalProviders: {
    providerRules: [
      personal("on", true, api("on")),
      personal("off", false, api("off")),
      personal("bare", true, undefined),
    ],
  },
  builtinModelRules: {
    modelRules: [{ modelMatch: "m-.*", config: completeModel }],
    modelApiRules: [], providerSiteRules: [], templateModelRules: [],
    builtinProviderModelRules: [],
  },
  personalModelRules: {
    providerModelRules: [{ providerId: "on", modelId: "m-off", config: { enabled: false } }],
    manualProviderModelRules: [],
  },
};

const fixed = (snapshot: unknown) => ({ read: async () => snapshot, onDidChange: () => () => {} });
const registry = new provider.ProviderRegistryService({
  configSource: fixed({
    revision: "config-1", zcodeBuiltinRevision: "builtin-1", personalRevision: "personal-1",
    zcodeBuiltinProviders: provider.ProviderConfigMap.empty(),
    personalProviders: parse.parsePersonalProviderConfigMap(input.personalProviders),
    zcodeBuiltinModelRules: parse.parseZCodeBuiltinModelConfigRules(input.builtinModelRules),
    personalModels: parse.parsePersonalModelConfigRules(input.personalModelRules),
  }),
  accountSource: fixed({
    revision: "account-1", states: {}, basedOnZCodeBuiltinRevision: "builtin-1",
    providers: provider.ProviderConfigMap.empty(),
  }),
});
await registry.start();

/** A source over the real snapshot whose revision and changes the case decides. */
function sourceOf(calls: string[]) {
  const listeners = new Set<(event: unknown) => void>();
  // The facades take the revision from the snapshot's registry where there is a snapshot.
  const at = (revision: number) => {
    const real = registry.getSnapshot();
    return { ...real, registry: { ...real.registry, revision } };
  };
  let snapshot = at(1);
  return {
    listeners,
    getSnapshot: () => snapshot,
    getView: () => snapshot.registry,
    refresh: async (reason: string) => {
      calls.push(`source.refresh ${reason}`);
      return snapshot;
    },
    onDidChange: (listener: (event: unknown) => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    publish: (next: number | null) => {
      if (next !== null) snapshot = at(next);
      for (const listener of [...listeners]) listener({ snapshot, reasons: ["case"] });
    },
  };
}

/** The write target: a call is its name and its plain arguments. */
function targetOf(calls: string[], fails: boolean, sources: boolean) {
  const target: Row = {};
  const plain = (value: unknown) =>
    typeof value === "string" || typeof value === "boolean" || Array.isArray(value);
  for (const name of [
    "createPersonalProvider", "savePersonalProviderOverlay", "deletePersonalProvider",
    "reorderPersonalProviders", "reorderPersonalModels", "addPersonalModel",
    "renamePersonalModel", "deletePersonalModel", "savePersonalModelDraft",
    "setPersonalModelEnabled",
  ]) {
    target[name] = async (...args: unknown[]) => {
      calls.push([`target.${name}`, ...args.filter(plain).map((a) => JSON.stringify(a))].join(" "));
      if (fails) throw new Error("the target fails");
      return { providerId: "created" };
    };
  }
  target.refresh = async (reason: string) => {
    calls.push(`target.refresh ${reason}`);
    return registry.getSnapshot();
  };
  if (sources) {
    target.refreshSources = async (reason: string) => {
      calls.push(`target.refreshSources ${reason}`);
      return registry.getSnapshot();
    };
  }
  return target;
}

const settle = async () => {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((done) => setTimeout(done, 0));
};
const outcome = async (work: () => Promise<unknown>, show: (value: any) => unknown) => {
  try {
    return { value: show(await work()) };
  } catch (error) {
    return { error: (error as Error).message };
  }
};
const settingsShown = (value: any) => {
  const view = value.view ?? value;
  if (view.providers === undefined) {
    return { issues: value.issues.length, enabled: value.effectiveConfig.enabled ?? null };
  }
  return {
    ...(value.view ? { providerId: value.providerId } : {}),
    revision: view.revision, providerOrder: view.providerOrder,
  };
};

rows.push({
  kind: "meta", input,
  note: "nothing written, no connection, no program; every key, host and id is invented",
  registryProviders: registry.getView().providers.map((item: any) => item.providerId),
});
for (const [name, descriptor] of [
  ["settings", services.IProviderSettingsService], ["selection", services.IModelSelectionService],
] as const) rows.push({ kind: "descriptor", name, descriptor: { ...descriptor } });

const forwards: [string, unknown[]][] = [
  ["getView", []],
  ["refresh", ["asked"]],
  ["createPersonalProvider", [{ providerName: "New" }]],
  ["resolveModelConfig", [{ providerId: "on", modelId: "m-one" }]],
  ["savePersonalProviderOverlay", ["on", { group: "standard-personal" }, { enabled: false }]],
  ["deletePersonalProvider", ["on"]],
  ["reorderPersonalProviders", [["off", "on"]]],
  ["reorderPersonalModels", ["on", ["m-off", "m-one", "x-incomplete"]]],
  ["addPersonalModel", ["on", "m-new", { enabled: true }, true]],
  ["renamePersonalModel", ["on", "m-one", "m-renamed"]],
  ["deletePersonalModel", ["on", "m-one"]],
  ["savePersonalModelDraft", [{
    providerId: "on", originalModelId: "m-one", nextModelId: "m-one",
    personalConfig: { enabled: true }, useRecommendedConfig: true, basedOnRevision: 1,
  }]],
  ["setPersonalModelEnabled", ["on", "m-one", false]],
];
for (const [method, args] of small ? forwards.slice(0, 5) : forwards) {
  for (const mode of ["ok", "sources", "ready-fails", "target-fails", "no-target"]) {
    const calls: string[] = [];
    const facade = new provider.ProviderSettingsFacade(
      sourceOf(calls),
      mode === "no-target" ? undefined
        : targetOf(calls, mode === "target-fails", mode === "sources"),
    );
    const service = services.createProviderSettingsService(facade, async () => {
      calls.push("ready");
      if (mode === "ready-fails") throw new Error("not ready");
    });
    const result = await outcome(() => service[method](...args), settingsShown);
    rows.push({ kind: "forward", method, args, mode, calls, result });
  }
}

{
  const calls: string[] = [];
  const source = sourceOf(calls);
  const facade = new provider.ProviderSettingsFacade(source, undefined);
  const service = services.createProviderSettingsService(facade, async () => {
    calls.push("ready");
  });
  const heard: number[] = [];
  const handle = service.onDidChange((view: any) => heard.push(view.revision));
  const during = source.listeners.size;
  source.publish(null);
  source.publish(null);
  const before = heard.length;
  handle.dispose();
  source.publish(null);
  rows.push({ kind: "event", during, before, after: heard.length, left: source.listeners.size, calls });
}

const issue = { code: "required-field-missing", path: ["providers"], message: "invented" };
const providers = [null];
const models: (Row | null)[] = [null];
for (const enabled of [true, false]) for (const executable of [true, false]) {
  (providers as any[]).push({ enabled, executable });
  for (const issues of [[], [issue]]) models.push({ enabled, executable, issues });
}
for (const one of (small ? providers.slice(0, 2) : providers) as (Row | null)[]) {
  for (const model of one ? models : [null]) {
    const calls: string[] = [];
    const facade = {
      onDidChange: () => () => {},
      waitForProviderOperations: async (id: string) => { calls.push(`wait ${id}`); },
      getView: () => {
        calls.push("view");
        return {
          providers: one
            ? [{ providerId: "p", ...one, models: model ? [{ modelId: "m", ...model }] : [] }] : [],
        };
      },
    };
    const service = services.createProviderSettingsService(
      facade, async () => { calls.push("ready"); },
      async () => { calls.push("test"); return { success: true }; },
    );
    const result = await service.testModelConnectivity({
      workspacePath: "/w", providerId: "p", modelId: "m",
    });
    rows.push({ kind: "eligible", provider: one, model, calls, result });
  }
}

const connect = (more: Row = {}) => ({
  workspacePath: "/w", providerId: "on", modelId: "m-one", ...more,
});
for (const providerId of ["on", "off", "bare", "none"]) {
  for (const modelId of ["m-one", "m-off", "x-incomplete", "none"]) {
    const facade = new provider.ProviderSettingsFacade(sourceOf([]), undefined);
    const service = services.createProviderSettingsService(
      facade, undefined, async () => ({ success: true }),
    );
    const view = facade.getView().providers.find((item: any) => item.providerId === providerId);
    const model = view?.models.find((item: any) => item.modelId === modelId);
    rows.push({
      kind: "eligible-real", providerId, modelId,
      provider: view ? { enabled: view.enabled, executable: view.executable } : null,
      model: model
        ? { enabled: model.enabled, executable: model.executable, issues: model.issues.length }
        : null,
      result: await service.testModelConnectivity(connect({ providerId, modelId })),
    });
  }
}

for (const [name, request, mode] of [
  ["passed on", connect(), "ok"],
  ["identity", connect({ workspaceIdentity: "id" }), "ok"],
  ["empty identity", connect({ workspaceIdentity: "" }), "ok"],
  ["an answer of failure", connect(), "failure"],
  ["throws", connect(), "throws"],
  ["absent", connect(), "absent"],
  ["absent and no such provider", connect({ providerId: "none" }), "absent"],
  ["absent and not ready", connect(), "absent-not-ready"],
  ["not ready", connect(), "not-ready"],
] as const) {
  const calls: string[] = [];
  const given: unknown[] = [];
  const service = services.createProviderSettingsService(
    new provider.ProviderSettingsFacade(sourceOf(calls), undefined),
    async () => {
      calls.push("ready");
      if (mode.endsWith("not-ready")) throw new Error("not ready");
    },
    mode.startsWith("absent") ? undefined : async (got: unknown) => {
      calls.push("test");
      given.push(got);
      if (mode === "throws") throw new Error("the test breaks");
      return mode === "failure"
        ? { success: false, error: { message: "refused" } } : { success: true };
    },
  );
  const result = await outcome(() => service.testModelConnectivity(request), (value) => value);
  rows.push({ kind: "tester", name, mode, request, calls, given, result });
}

for (const mode of ["ok", "failure", "throws", "absent"]) {
  const calls: string[] = [];
  const given: unknown[] = [];
  const request = {
    apiType: "openai-responses", baseUrl: "https://list.example.com", apiKey: "invented-list",
  };
  const service = services.createProviderSettingsService(
    new provider.ProviderSettingsFacade(sourceOf(calls), undefined),
    async () => { calls.push("ready"); throw new Error("not ready"); },
    undefined,
    mode === "absent" ? undefined : async (got: unknown) => {
      calls.push("list");
      given.push(got);
      if (mode === "throws") throw new Error("the list breaks");
      return mode === "failure"
        ? { success: false, message: "refused" } : { success: true, models: ["m-one"] };
    },
  );
  const result = await outcome(() => service.listRemoteModels(request), (value) => value);
  rows.push({ kind: "catalog", mode, request, calls, given, result });
}

type Step = [string, ...any[]];
const selection = (modelId: string, providerId = "on") => ({ providerId, modelId });
const scripts: [string, Step[]][] = [
  ["a view", [["view"], ["view", {}], ["view", { selection: selection("m-one") }], ["view"]]],
  ["a change", [["listen"], ["publish", null], ["publish", 7], ["view"]]],
  ["the base overtakes", [["listen"], ["publish", 5], ["publish", 3], ["view"], ["publish", 40],
    ["publish", 41], ["publish", 41]]],
  ["an input stays with its caller", [["listen"], ["view", { selection: selection("none") }],
    ["publish", null], ["view", { selection: selection("m-one") }], ["publish", null]]],
  ["the default", [["listen"],
    ["default", { ...selection("m-two"), options: { reasoningLevel: "disabled" } }], ["defaultChanged"], ["view"],
    ["default", selection("none")], ["defaultChanged"], ["default", null], ["view"]]],
  ["two changes behind one ready", [["listen"], ["hold", "ready"], ["publish", 2], ["publish", 3],
    ["release", "ready"], ["view"]]],
  ["ready fails", [["listen"], ["fail", "ready", "no registry"], ["publish", null], ["view"],
    ["fail", "ready", null], ["publish", null]]],
  ["read fails", [["listen"], ["fail", "read", "no default"], ["publish", null], ["view"],
    ["fail", "read", null], ["publish", null]]],
  ["read fails by a schema", [["listen"], ["fail", "read", "SCHEMA"], ["publish", null]]],
  ["nobody listens", [["publish", null], ["view"], ["listen"], ["publish", null], ["unlisten"],
    ["publish", null], ["view"]]],
  ["disposed", [["listen"], ["publish", null], ["dispose"], ["publish", null], ["defaultChanged"],
    ["view"], ["dispose"], ["listen"], ["publish", null]]],
  ["disposed while a rebuild waits for ready", [["listen"], ["hold", "ready"], ["publish", null],
    ["dispose"], ["release", "ready"]]],
  ["disposed while a rebuild reads", [["listen"], ["hold", "read"], ["publish", null],
    ["dispose"], ["release", "read"]]],
  ["disposed while a failing rebuild waits", [["listen"], ["hold", "ready"],
    ["fail", "ready", "no registry"], ["publish", null], ["dispose"], ["release", "ready"]]],
  ["disposed while a caller waits for ready", [["hold", "ready"], ["begin"], ["dispose"],
    ["release", "ready"], ["end"]]],
  ["disposed while a caller reads", [["hold", "read"], ["begin"], ["dispose"],
    ["release", "read"], ["end"]]],
];
let schemaError: unknown;
try {
  parse.parseProviderConfig({ group: "invented-group", surplus: 1 });
} catch (error) {
  schemaError = error;
}
const shown = (view: any) => ({
  revision: view.revision,
  providers: view.providers.map((item: any) => item.providerId),
  ...("preferredSelection" in view ? { preferred: view.preferredSelection } : {}),
  ...("effectiveSelection" in view ? { effective: view.effectiveSelection } : {}),
  ...("selectionIssue" in view ? { issue: view.selectionIssue } : {}),
});
for (const [name, steps] of scripts) {
  let calls: string[] = [];
  let heard: unknown[] = [];
  warnings.length = 0;
  const source = sourceOf([]);
  const fails: Record<string, string | null> = {};
  const gates: Record<string, { wait: Promise<void>; open: () => void } | undefined> = {};
  let configured: unknown;
  const defaultListeners = new Set<() => void>();
  const step = async (which: string) => {
    calls.push(which);
    await gates[which]?.wait;
    if (fails[which] === "SCHEMA") throw schemaError;
    if (fails[which]) throw new Error(fails[which]!);
  };
  const service = services.createModelSelectionService(
    new provider.ModelSelectionFacade(source),
    () => step("ready"),
    {
      read: async () => { await step("read"); return configured; },
      onDidChange: (listener: () => void) => {
        defaultListeners.add(listener);
        return () => defaultListeners.delete(listener);
      },
    },
  );
  let handle: { dispose(): void } | undefined;
  let begun: Promise<unknown> | undefined;
  const after: Row[] = [];
  for (const [what, ...args] of steps) {
    const entry: Row = {};
    if (what === "listen") handle = service.onDidChange((view: any) => heard.push(shown(view)));
    else if (what === "unlisten") handle!.dispose();
    else if (what === "publish") source.publish(args[0]);
    else if (what === "default") configured = args[0] ?? undefined;
    else if (what === "defaultChanged") for (const listener of defaultListeners) listener();
    else if (what === "fail") fails[args[0]] = args[1];
    else if (what === "dispose") service.dispose();
    else if (what === "view") entry.result = await outcome(() => service.getView(...args), shown);
    else if (what === "begin") begun = outcome(() => service.getView(), shown);
    else if (what === "end") entry.result = await begun;
    else if (what === "hold") {
      let open = () => {};
      gates[args[0]] = { wait: new Promise<void>((done) => { open = done; }), open: () => open() };
    } else if (what === "release") {
      gates[args[0]]!.open();
      gates[args[0]] = undefined;
    } else throw new Error(`no such step: ${what}`);
    await settle();
    after.push({
      ...entry, calls, heard, warnings: warnings.splice(0),
      listeners: [source.listeners.size, defaultListeners.size],
    });
    calls = [];
    heard = [];
  }
  rows.push({ kind: "selection", name, steps, after });
}

const text = rows.map((row) =>
  JSON.stringify(row).replace(/[^\x20-\x7e]/g, (unit) =>
    `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)).join("\n") + "\n";
if (/\/home|1TB-NVMe/.test(text)) throw new Error("a path of the machine stands in a row");
const out = small
  ? "lanes/t26/scratch/provider_facade_services_small.out"
  : "lanes/t26/provider_facade_services_probe.out";
if (!small && existsSync(out)) throw new Error("the record stands already");
writeFileSync(out, text);
const counts: Record<string, number> = {};
for (const row of rows) counts[row.kind] = (counts[row.kind] ?? 0) + 1;
console.log(`${rows.length} rows: ${JSON.stringify(counts)}`);
process.exit(0);
