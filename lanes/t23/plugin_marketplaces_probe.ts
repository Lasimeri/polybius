// Lane t23 run 8: the ORIGINAL's packages/shared/src/plugin-marketplaces.ts with its official
// marketplace switch off and on. One JSON object per line:
//   { switch, defaults, resolved, public, enabled, isPublic: { id: bool } }
// No network, no files but the record.
// Run: ./x js lanes/t23/plugin_marketplaces_probe.ts  (writes lanes/t23/plugin_marketplaces_probe.out)
import { writeFileSync } from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src";
const markets = await import(`${SRC}/plugin-marketplaces.ts`);
const policy = await import(`${SRC}/officialPlatformPolicy.ts`);
const lines: string[] = [];
for (const [name, input] of [["off", {}], ["on", { marketplace: true }], ["other", { clientConfig: true }]] as const) {
  policy.setOfficialServiceSwitches(input);
  const isPublic: Record<string, boolean> = {};
  for (const id of ["zcode-plugins-official", "claude-plugins-official", "", "mine"]) isPublic[id] = markets.isPublicStoreMarketplaceId(id);
  lines.push(JSON.stringify({
    switch: name,
    defaults: markets.DEFAULT_PLUGIN_MARKETPLACES,
    resolved: markets.resolveDefaultPluginMarketplaces(),
    public: markets.PUBLIC_STORE_MARKETPLACE_IDS,
    enabled: [...markets.DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS], // a Set in the original
    isPublic,
  }));
}
writeFileSync(new URL("./plugin_marketplaces_probe.out", import.meta.url), lines.join("\n") + "\n");
console.log(`plugin_marketplaces_probe: ${lines.length} states written`);
