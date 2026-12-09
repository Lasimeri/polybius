// Probe (lane t10): runtime/methods/model-token-limits.ts, the exported functions imported, the
// private inputBudgetTokens read off modelRequestTokenLimitLogContext.
import {
  modelRequestTokenLimitLogContext,
  resolveModelStepMaxOutputTokens,
  resolveNormalRequestMaxOutputTokens,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/model-token-limits.ts";

for (const value of [undefined, 64_000.7, 0, -5, NaN, Infinity]) {
  console.log("normal", value, resolveNormalRequestMaxOutputTokens({ modelMaxOutputTokens: value }));
}
const steps: Array<[number, number | undefined, number]> = [
  [32_000, undefined, 10],
  [32_000, 200_000, 10_000],
  [32_000, 40_000, 10_000.5],
  [32_000, 10_000, 9_500],
  [32_000, 0, 0],
  [32_000, 40_000, -1],
  [32_000, 40_000, NaN],
  [32_000, Infinity, 0],
];
for (const [baseline, window, usage] of steps) {
  console.log(
    "step",
    resolveModelStepMaxOutputTokens({
      baselineMaxOutputTokens: baseline,
      contextWindow: window,
      estimatedCurrentUsage: usage,
      modelContextBudgetStrategy: undefined,
    }),
  );
}
const budgets: Array<[number | undefined, number | undefined]> = [
  [200_000.9, 32_000.5],
  [1_000, 32_000],
  [undefined, 1],
  [1, undefined],
  [NaN, 1],
];
const trace = { traceId: "t", spanId: "s" };
for (const [window, max] of budgets) {
  const context = modelRequestTokenLimitLogContext({
    contextWindow: window,
    maxOutputTokens: max,
    modelContextBudgetStrategy: undefined,
    traceContext: trace as never,
  });
  console.log("budget", JSON.stringify(context.inputBudgetTokens ?? null));
}
console.log(
  "context",
  JSON.stringify(
    modelRequestTokenLimitLogContext({
      contextWindow: 200_000,
      maxOutputTokens: 32_000,
      modelContextBudgetStrategy: "legacy",
      traceContext: trace as never,
    }),
  ),
);
