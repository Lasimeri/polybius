// Lane t18: the texts of the original's node_repl host (packages/node-repl-host/src/tool-contract.ts) and
// what its runtime-bridge.ts finds under the symbol in the globals that it is handed. Both files import
// nothing but types, so node loads them as they are. Node 24.14.0, which the original pins, is not measured.
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_contract_probe.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("node_repl_contract_probe");
const host = resolve(here, "../../../ref/ZCodium-build/apps/zcode-cli/packages/node-repl-host");
const contract = await import(`${host}/src/tool-contract.ts`);
const bridge = await import(`${host}/src/runtime-bridge.ts`);

const facts = {
  runtime: "node",
  runtime_version: process.versions.node,
  original: "source",
  host_version: JSON.parse(readFileSync(`${host}/package.json`, "utf8")).version,
};
const rows = Object.entries(contract).map(([name, value]) => ({
  kind: "contract",
  name,
  value,
  ...(typeof value === "string" ? { utf16_units: value.length } : {}),
  ...facts,
}));

const symbol = bridge.NODE_REPL_BROWSER_BRIDGE_SYMBOL;
rows.push({ kind: "symbol", key: Symbol.keyFor(symbol), ...facts });
const found = {
  nothing: undefined,
  null: null,
  false: false,
  number: 1,
  text: "bridge",
  function: () => {},
  empty_object: {},
  array: [],
  object_with_members: { documentationRoot: "docs", assertAvailable() {} },
};
for (const [name, value] of Object.entries(found)) {
  let answer;
  try {
    const read = bridge.readNodeReplBrowserRuntimeBridge(name === "nothing" ? {} : { [symbol]: value });
    answer = { gives_the_same_value: read === value };
  } catch (error) {
    answer = { throws: { name: error.name, message: error.message } };
  }
  rows.push({ kind: "read", found: name, answer, ...facts });
}
writeFileSync(`${here}/node_repl_contract_probe.out`, `${rows.map(asLine).join("\n")}\n`);
console.log(`${rows.length} rows`);
