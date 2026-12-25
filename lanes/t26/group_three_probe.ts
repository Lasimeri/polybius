// Rows of two service files: memoryDiagnostics.ts and plugins/pluginManagement.ts.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/group_three_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/group_three_probe.ts record
//
// `memory`: one row is one case, a list of steps that a test can run again. A counter that JSON
// cannot hold is a text ("NaN", "Infinity"). A provider given as "throws" throws.
// `plugin`: one row is one call of one method through withPluginTelemetry: what the inner service
// was handed. `descriptor`: the channel name.
import { existsSync, writeFileSync } from "node:fs";

const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const memory = await import(`${SERVICES}/memoryDiagnostics.ts`);
const plugins = await import(`${SERVICES}/plugins/pluginManagement.ts`);

type Values = [string, number | string][] | "throws";
type Step =
  | { op: "register"; handle: string; name: string; values: Values }
  | { op: "register-again"; handle: string; name: string; of: string }
  | { op: "dispose"; handle: string }
  | { op: "collect" };

const register = (handle: string, name: string, values: Values): Step => ({
  op: "register", handle, name, values,
});
const dispose = (handle: string): Step => ({ op: "dispose", handle });
const collect: Step = { op: "collect" };

const memoryCases: [string, Step[]][] = [
  ["register-and-collect", [register("a", "t26-one", [["open", 2], ["bytes", 1.5]]), collect]],
  ["nothing-registered", [collect]],
  ["two-names", [
    register("a", "t26-one", [["open", 1]]), register("b", "t26-two", [["open", 2]]), collect,
  ]],
  ["replaced-keeps-its-place", [
    register("a", "t26-one", [["open", 1]]), register("b", "t26-two", [["open", 2]]),
    register("c", "t26-one", [["open", 3]]), collect,
  ]],
  ["old-handle-leaves-the-new-provider", [
    register("a", "t26-one", [["open", 1]]), register("b", "t26-one", [["open", 2]]),
    dispose("a"), collect, dispose("b"), collect,
  ]],
  ["present-handle-removes", [
    register("a", "t26-one", [["open", 1]]), register("b", "t26-two", [["open", 2]]),
    dispose("a"), collect,
  ]],
  ["handle-twice", [
    register("a", "t26-one", [["open", 1]]), dispose("a"), dispose("a"), collect,
  ]],
  ["old-handle-after-a-new-registration", [
    register("a", "t26-one", [["open", 1]]), dispose("a"),
    register("b", "t26-one", [["open", 2]]), dispose("a"), collect,
  ]],
  ["registered-again-goes-to-the-end", [
    register("a", "t26-one", [["open", 1]]), register("b", "t26-two", [["open", 2]]),
    dispose("a"), register("c", "t26-one", [["open", 3]]), collect,
  ]],
  ["same-provider-twice", [
    register("a", "t26-one", [["open", 1]]),
    { op: "register-again", handle: "b", name: "t26-one", of: "a" }, dispose("a"), collect,
  ]],
  ["one-throws", [
    register("a", "t26-one", "throws"), register("b", "t26-two", [["open", 2]]), collect,
  ]],
  ["not-finite", [
    register("a", "t26-one", [["nan", "NaN"], ["inf", "Infinity"], ["zero", 0], ["minus", -3]]),
    collect,
  ]],
  ["same-full-name", [
    register("a", "t26-one", [["x.open", 1], ["last", 5]]),
    register("b", "t26-one.x", [["open", 2]]), collect,
  ]],
];

const runMemory = ([name, steps]: [string, Step[]]) => {
  const handles = new Map<string, { dispose(): void }>();
  const providers = new Map<string, () => Record<string, number>>();
  let calls = 0;
  const told = steps.map((step) => {
    if (step.op === "register") {
      const provider = () => {
        calls += 1;
        if (step.values === "throws") throw new Error("provider");
        return Object.fromEntries(step.values.map(([key, value]) => [key, Number(value)]));
      };
      providers.set(step.handle, provider);
      handles.set(step.handle, memory.registerMemoryDiagnosticsProvider(step.name, provider));
      return step;
    }
    if (step.op === "register-again") {
      const provider = providers.get(step.of)!;
      handles.set(step.handle, memory.registerMemoryDiagnosticsProvider(step.name, provider));
      return step;
    }
    if (step.op === "dispose") {
      handles.get(step.handle)!.dispose();
      return step;
    }
    const counters = Object.entries(memory.collectServiceMemoryDiagnostics());
    const callsSoFar = calls;
    const byRegistry = Object.entries(memory.memoryDiagnosticsRegistry.collect());
    calls = callsSoFar;
    return {
      ...step, counters, calls,
      registry_answers_the_same: JSON.stringify(counters) === JSON.stringify(byRegistry),
    };
  });
  for (const handle of handles.values()) handle.dispose();
  const left = Object.keys(memory.collectServiceMemoryDiagnostics()).length;
  return { kind: "memory", name, steps: told, left };
};

const METHODS = [
  "listPlugins", "getPluginReferenceCatalog", "resolveSuggestedPluginReference",
  "getPluginsOverview", "addPluginMarketplace", "removePluginMarketplace",
  "updatePluginMarketplace", "installPlugin", "cancelPluginOperation", "uninstallPlugin",
  "updatePlugin", "restoreBuiltinPlugin", "configurePlugin", "resetPluginConfig",
  "validatePlugin", "describePlugin", "setPluginEnabled",
];
const EVENT = "onDynamicPluginOperationProgress";
const TELEMETRY = { clientKind: "mobile", trigger: "sync" };
const OWN = { entry: "store_list", trigger: "user" };
const answer = { answer: true };

// The methods stand on the prototype, as those of a class do.
class Inner {
  seen: unknown[][] = [];
  itself: boolean[] = [];
  fails = false;
}
for (const method of [...METHODS, EVENT]) {
  Object.defineProperty(Inner.prototype, method, {
    value(this: Inner, ...args: unknown[]) {
      this.seen.push(args);
      this.itself.push(this === inner);
      if (method === EVENT) return answer;
      return this.fails ? Promise.reject(new Error(`inner ${method}`)) : Promise.resolve(answer);
    },
  });
}
let inner = new Inner();

const withoutTelemetry = (value: Record<string, unknown>) => {
  const { telemetry: _telemetry, ...rest } = value;
  return JSON.stringify(rest);
};
const runPlugin = async (method: string, own: object | null, fails: boolean, twice: boolean) => {
  inner = new Inner();
  inner.fails = fails;
  let service = plugins.withPluginTelemetry(inner, TELEMETRY);
  if (twice) service = plugins.withPluginTelemetry(service, OWN);
  const params = { workspacePath: "/work", marketplace: "m", ...(own ? { telemetry: own } : {}) };
  const before = JSON.stringify(params);
  let outcome: string;
  try {
    outcome = (await service[method](params)) === answer ? "own-answer" : "other-answer";
  } catch (error) {
    outcome = `error ${(error as Error).message}`;
  }
  const handed = inner.seen[0]![0] as Record<string, unknown>;
  return {
    kind: "plugin", method, own, twice, wrapped_with: TELEMETRY, calls: inner.seen.length,
    arguments: inner.seen[0]!.length, handed_telemetry: handed.telemetry ?? null,
    rest_same: withoutTelemetry(handed) === withoutTelemetry(params),
    given_unchanged: JSON.stringify(params) === before, inner_is_this: inner.itself[0], outcome,
  };
};
const runEvent = () => {
  inner = new Inner();
  const event = plugins.withPluginTelemetry(inner, TELEMETRY)[EVENT]("operation-1");
  return {
    kind: "plugin-event", method: EVENT, handed: inner.seen[0], calls: inner.seen.length,
    inner_is_this: inner.itself[0], outcome: event === answer ? "own-answer" : "other-answer",
  };
};

const mode = process.argv[2];
const small = mode === "small";
const rows: object[] = [];
for (const entry of small ? memoryCases.slice(0, 1) : memoryCases) rows.push(runMemory(entry));
for (const method of small ? ["listPlugins", "installPlugin"] : METHODS) {
  rows.push(await runPlugin(method, null, false, false));
}
if (!small) {
  for (const method of METHODS) rows.push(await runPlugin(method, null, true, false));
  rows.push(await runPlugin("installPlugin", OWN, false, false));
  rows.push(await runPlugin("installPlugin", null, false, true));
}
rows.push(runEvent());
rows.push({
  kind: "descriptor", name: "IPluginManagementService",
  channel_name: plugins.IPluginManagementService.channelName,
});

const text = `${[{ kind: "meta", rows: rows.length }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`;
if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a row is not ASCII");
if (small) {
  const one = rows[0] as { steps: { counters?: unknown }[]; left: number };
  console.log("counters", JSON.stringify(one.steps.at(-1)!.counters), "left", one.left);
  for (const row of rows.slice(1) as Record<string, unknown>[]) {
    console.log(row.kind, row.method ?? row.channel_name, row.outcome ?? "",
      JSON.stringify(row.handed_telemetry ?? null), row.rest_same ?? "", row.inner_is_this ?? "");
  }
} else if (mode === "record") {
  const out = new URL("./group_three_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${rows.length + 1}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}
