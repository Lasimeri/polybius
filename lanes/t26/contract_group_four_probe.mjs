// Rows of the original for marketing-touch/marketingTouch.ts, mcp-sync/mcpSync.ts,
// onboarding/onboardingRecord.ts, plugin-sync/pluginSync.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/contract_group_four_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/contract_group_four_probe.mjs record
//
// A `descriptor` row holds a contract's descriptor and the name of every value its module exports.
// Nothing is started, read or asked for.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./contract_group_four_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);

const rows = [{ kind: "meta", node: process.version }];
for (const [file, name] of [
  ["marketing-touch/marketingTouch.ts", "IMarketingTouchService"],
  ["mcp-sync/mcpSync.ts", "IMcpSyncService"],
  ["onboarding/onboardingRecord.ts", "IOnboardingRecordService"],
  ["plugin-sync/pluginSync.ts", "IPluginSyncService"],
]) {
  const contract = await import(new URL(`services/src/${file}`, packages).href);
  rows.push({ kind: "descriptor", file, name, values: Object.keys(contract), descriptor: contract[name] });
}

const lines = rows.map((row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  console.log(lines.join("\n"));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
