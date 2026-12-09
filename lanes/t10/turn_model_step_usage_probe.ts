// Probe (lane t10): the pure functions of runtime/methods/turn-model-step-usage.ts. The
// module-private ones are cut out of the source text and transpiled by Bun (the method of
// lanes/t11/continuation_probe.ts: no runtime, no file write, no network).
import { readFileSync } from "node:fs";
import { querySourceForTask } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/turn-model-step-usage.ts";

const root =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/";
const transpiler = new Bun.Transpiler({ loader: "ts" });
const cut = (file: string, names: string[]) => {
  const source = readFileSync(root + file, "utf8");
  const parts = names.map((name) => {
    let start = source.indexOf(`export function ${name}(`);
    if (start < 0) start = source.indexOf(`function ${name}(`);
    const end = source.indexOf("\n}\n", start) + 2;
    return source.slice(start, end).replace(/^export /, "");
  });
  const js = transpiler.transformSync(
    parts.join("\n") + `\nexport const __fns = { ${names.join(", ")} };`,
  );
  return new Function(js.replace("export const __fns =", "return"))();
};
const { modelUsageInputWindowTokens } = cut("turn-model-step-usage.ts", [
  "modelUsageInputWindowTokens",
  "positiveInteger",
  "nonNegativeInteger",
]);

for (const task of [undefined, "subagent_child", "workflow_child", "nested_workflow_child", "x"]) {
  console.log("q", String(task), querySourceForTask(task as never));
}
const usages = [
  { inputTokens: 120, outputTokens: 5, totalTokens: 300 },
  { inputTokens: 0, outputTokens: 40, totalTokens: 100 },
  { outputTokens: 400, totalTokens: 100 },
  { cacheReadTokens: 7, cacheWriteTokens: 3 },
  { cacheReadTokens: 0 },
  {},
];
for (const usage of usages) {
  console.log("w", JSON.stringify(usage), String(modelUsageInputWindowTokens(usage)));
}
