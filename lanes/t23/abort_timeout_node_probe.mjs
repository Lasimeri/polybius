// Lane t23 run 60: node's own AbortSignal.timeout, which script-workflow-utils.ts line 121 calls, with a
// time below 0. One row, {kind, timeout, answer: {thrown}}: the name of the error alone, no text of the engine.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/abort_timeout_node_probe.mjs
import fs from "node:fs";
let thrown = null;
try {
  AbortSignal.timeout(-1);
} catch (error) {
  thrown = error.name;
}
const row = { kind: "node, a timeout below 0", timeout: -1, answer: { thrown } };
fs.writeFileSync(`${process.cwd()}/lanes/t23/abort_timeout_node_probe.out`, `${JSON.stringify(row)}\n`);
console.log(`rows 1: ${thrown}`);
