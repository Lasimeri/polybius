// Lane t8, step 2: the original's tool registry (registration, aliases, unregister, list order,
// metadata, provider contracts) on the original's Glob and EnterPlanMode entries.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createToolRegistry } = await import(`${R}/core/src/tool/registry.ts`);
const { globToolEntry } = await import(`${R}/core/src/tool/handlers/glob.ts`);
const { enterPlanModeToolEntry } = await import(`${R}/core/src/tool/handlers/plan-mode.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const warnings: string[] = [];
console.warn = (message: string) => warnings.push(message);

const registry = createToolRegistry();
const glob = globToolEntry;
const plan = enterPlanModeToolEntry;
out("names", [glob.metadata.name, plan.metadata.name]);
registry.register(glob);
registry.register(plan);
registry.register({ ...glob, aliases: ["g1", plan.metadata.name, glob.metadata.name] });
out("after_aliases", { list: registry.list(), g1: registry.has("g1"), warnings: warnings.splice(0) });
registry.register({ ...plan, metadata: { ...plan.metadata, name: "X" }, aliases: ["g1", "x1"] });
out("conflict", { list: registry.list(), g1: registry.get("g1")?.metadata.name, x1: registry.get("x1")?.metadata.name, warnings: warnings.splice(0) });
registry.register({ ...glob, metadata: { ...glob.metadata, name: "x1" } }, { silentDuplicateWarning: true });
out("displace_silent", { list: registry.list(), x1: registry.get("x1")?.metadata.name, warnings: warnings.splice(0) });
registry.register(glob);
out("reregister", { list: registry.list(), g1: registry.has("g1"), warnings: warnings.splice(0) });
registry.unregister("x1");
out("unregister_canonical", { list: registry.list(), x1: registry.has("x1") });
registry.register({ ...glob, aliases: ["g2"] });
registry.unregister("g2");
out("unregister_alias", { list: registry.list(), g2: registry.has("g2"), glob: registry.has(glob.metadata.name) });
registry.unregister(glob.metadata.name);
out("unregister_target", { list: registry.list(), g1: registry.has("g1"), meta: registry.getMetadata(plan.metadata.name)?.name, none: registry.getMetadata("nope") ?? null });

const contracts = createToolRegistry();
contracts.register({
  ...glob,
  metadata: {
    ...glob.metadata,
    description: "Find files.",
    modelInstructions: ["  first  ", "", " ", "second"],
    requiresUserInteraction: true,
    maxOutputBytes: 123,
    timeoutMs: 456,
  },
  strict: true,
});
contracts.register({ ...plan, metadata: { ...plan.metadata, providerVisible: false } });
contracts.register({
  ...plan,
  metadata: { ...plan.metadata, name: "P2", description: "", modelInstructions: ["only"] },
  requiresUserInteraction: false,
});
out("contracts", contracts.toContracts());
