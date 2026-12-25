// Lane t18, step 4: what the engine makes of a Uint8Array where the ported `JsValue` answers for one.
// Facts of the runtime, no file of the original runs. The original pins node 24.14.0; not measured.
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/js_value_bytes_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";

const { here } = guard("js_value_bytes_probe");
const cases = { none: [], one: [5], three: [1, 2, 255], zero: [0] };
const rows = Object.entries(cases).map(([name, bytes]) => {
  const value = new Uint8Array(bytes);
  const number = Number(value);
  return asLine({
    name,
    bytes,
    text: String(value),
    number: Number.isNaN(number) ? "NaN" : number,
    truthy: Boolean(value),
    json: JSON.stringify(value),
    json_inside: JSON.stringify({ a: value, b: [value] }),
    spread: Object.entries({ before: 1, ...value, after: 2 }),
    runtime_version: process.versions.node,
    not_measured: "node 24.14.0",
  });
});
if (process.argv[2] === "record") {
  writeFileSync(`${here}/js_value_bytes_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  console.log(rows[2]);
}
