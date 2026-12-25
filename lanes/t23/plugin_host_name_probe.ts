// Lane t23 run 38: the ORIGINAL's resolveOfficialPluginNameByHostMcpServerName of
// bootstrap/src/app/official-plugin-definitions.ts (line 454).
// One JSON object per line: {kind: "name", server, name}, name is null where the original answers
// undefined. A lookup in a table: no text of an engine and no fact of this machine in it.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugin_host_name_probe.ts scout   (prints one case)
//      HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugin_host_name_probe.ts record  (writes the .out)
import fs from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const { resolveOfficialPluginNameByHostMcpServerName: nameOf } = await import(`${SRC}/app/official-plugin-definitions.ts`);
const SERVERS = ["node_repl", "plugin:browser-use:node_repl", "NODE_REPL", "node_repl ", "node", "", "browser-use", "computer-use"];
if (process.argv.includes("scout")) {
  console.log(`node_repl: ${nameOf("node_repl")}; empty: ${nameOf("")}`);
} else if (process.argv.includes("record")) {
  const rows = SERVERS.map((server) => JSON.stringify({ kind: "name", server, name: nameOf(server) ?? null }));
  fs.writeFileSync(`${process.cwd()}/lanes/t23/plugin_host_name_probe.out`, `${rows.join("\n")}\n`);
  console.log(`rows ${rows.length}`);
}
