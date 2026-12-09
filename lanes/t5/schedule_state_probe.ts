// Probe (lane t5, thirteenth run): runtime/methods/resume.ts toScheduleState, cut out of the
// original's source, transpiled, and run over a schedule with the extra item fields.
import { readFileSync } from "node:fs";
import ts from "typescript";

const path =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/resume.ts";
const source = readFileSync(path, "utf8");
const start = source.indexOf("export function toScheduleState(");
const end = source.indexOf("\n}\n", start) + 2;
const js = ts.transpile(source.slice(start, end).replace(/^export /, ""), {
  target: ts.ScriptTarget.ES2022,
});
const toScheduleState = new Function(`${js}\nreturn toScheduleState;`)();
const schedule = {
  items: [
    { toolCallId: "a", toolName: "Read", dependencies: [], canRunParallel: true, readOnly: true },
    { toolCallId: "b", toolName: "Edit", dependencies: ["a"], canRunParallel: false, destructive: true },
  ],
  parallelGroups: [["a"], ["b"]],
  executionOrder: ["a", "b"],
};
console.log(JSON.stringify(toScheduleState.call({}, schedule)));
