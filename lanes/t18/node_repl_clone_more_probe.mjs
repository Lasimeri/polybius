// Lane t18, step 4: what the ORIGINAL's host, under node, makes of a structured result whose list has keys of its
// own, or that holds a Map, a Set or an Error with something in it that has no clone or no JSON form. Beside the
// rows of kind `clone` of node_repl_late_change_probe.out.
// The original pins node 24.14.0; that version is NOT measured. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_clone_more_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_clone_more_probe");
const { call, masked, hostVersion } = await originalHost("node_repl_clone_more");
const values = {
  list_with_a_key_of_its_own: 'Object.assign([1, 2], { more: "m" })',
  list_with_a_function_of_its_own: "Object.assign([1, 2], { more: () => 1 })",
  list_with_a_big_integer_of_its_own: "Object.assign([1, 2], { more: 5n })",
  map_with_a_function: "new Map([[1, () => 1]])",
  map_with_a_big_integer: "new Map([[1, 5n]])",
  set_with_a_function: "new Set([() => 1])",
  set_with_a_big_integer: "new Set([5n])",
  error_with_a_function: 'Object.assign(new Error("e"), { more: () => 1 })',
};
const rows = [];
for (const [name, value] of Object.entries(values)) {
  if (process.argv[2] !== "record" && !/_function_of|map_with_a_big/.test(name)) continue;
  const code = `nodeRepl.emitStructuredResult({ content: [{ type: "text", text: "kept" }], structuredContent: { v: ${value} } }); undefined`;
  const { answer, stderr } = await call(code);
  const facts = { runtime: "node", runtime_version: process.versions.node, host_version: hostVersion, not_measured: "node 24.14.0" };
  rows.push(masked(asLine({ kind: "clone", name, code, answer, ...(stderr ? { stderr } : {}), ...facts })));
}
if (process.argv[2] === "record") {
  writeFileSync(`${here}/node_repl_clone_more_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { name, answer } = JSON.parse(row);
    console.log(asLine([name, answer.result?.content ?? answer, answer.result?.structuredContent, answer.result?.isError]).slice(0, 400));
  }
}
process.exit(0);
