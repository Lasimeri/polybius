// Probe (lane t10): sameModelSelection and resolveExecutionModelRetryBudget of
// runtime/methods/turn-model.ts, imported from the original and run as they are.
import {
  resolveExecutionModelRetryBudget,
  sameModelSelection,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/turn-model.ts";

const sel = (providerId: string, modelId: string, level?: string) =>
  level === undefined ? { providerId, modelId } : { providerId, modelId, options: { reasoningLevel: level } };
const a = sel("p", "m", "high");
const cases: Array<[unknown, unknown]> = [
  [undefined, sel("p", "m")],
  [a, sel("p", "m", "high")],
  [a, sel("p", "m", "low")],
  [a, sel("p", "m")],
  [a, sel("q", "m", "high")],
  [a, sel("p", "n", "high")],
  [sel("p", "m"), sel("p", "m")],
];
for (const [left, right] of cases) {
  console.log("same", sameModelSelection(left as never, right as never));
}
const declared = { providerId: "fast", rules: [] };
const budgets: Array<[unknown, unknown]> = [
  [undefined, declared],
  [sel("fast", "m"), undefined],
  [sel("fast", "m"), declared],
  [sel("slow", "m"), declared],
];
for (const [selection, selectionFallback] of budgets) {
  console.log(
    "budget",
    JSON.stringify(resolveExecutionModelRetryBudget({ selection, selectionFallback } as never) ?? null),
  );
}
