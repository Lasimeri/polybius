// Rows of the original for seven module.ts files and hooks/workspaceHookConfigMutation.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/module_manifests_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/module_manifests_probe.mjs record
//
// Nothing is called: the files are loaded and what they export is written down. A `module` row
// holds a file, the name of its one export and the export's value. The `reexport` row holds the
// names that workspaceHookConfigMutation.ts exports as values, and for each whether it is the very
// object that packages/shared exports under that name.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./module_manifests_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const load = (path) => import(new URL(path, packages).href);
const rows = [{ kind: "meta", node: process.version }];

for (const name of [
  "gen-ui",
  "plugin-ui-bridge",
  "project-catalog",
  "project-storage",
  "project-workspace-navigation",
  "project",
  "remote-projects",
]) {
  const file = `${name}/module.ts`;
  for (const [exported, value] of Object.entries(await load(`services/src/${file}`))) {
    rows.push({ kind: "module", file, exported, value });
  }
}

const file = "hooks/workspaceHookConfigMutation.ts";
const shared = await load("shared/src/workspace-hook-mutation.ts");
const names = Object.entries(await load(`services/src/${file}`)).map(([name, value]) => ({
  name,
  type: typeof value,
  same: value === shared[name],
}));
rows.push({ kind: "reexport", file, names });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  console.log(lines.filter((line) => line.includes('"gen-ui/') || line.includes('"reexport"')).join("\n"));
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
