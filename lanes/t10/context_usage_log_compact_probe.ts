// Probe (lane t10): compactContextUsageSnapshot of
// runtime/methods/context-usage-log-compact.ts, imported from the original and run as it is.
import { compactContextUsageSnapshot } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage-log-compact.ts";

const snapshot = {
  tokenMethod: "estimate",
  totalTokens: 120,
  model: "m",
  mcpTools: [1, 2],
  skills: [],
  warnings: "x",
  extra: true,
  categoryBreakdown: [
    7,
    {
      name: "tools",
      tokens: 50,
      other: 1,
      contributors: [
        { name: "a", chars: 9 },
        { name: "b", tokens: 30, junk: 1 },
        { name: "c", count: 40 },
        "skip",
        { name: "d" },
        { name: "e", tokens: 30 },
        { name: "f", tokens: 1 },
        { name: "g", tokens: 2 },
      ],
    },
    { name: "empty" },
  ],
};
console.log(JSON.stringify(compactContextUsageSnapshot(snapshot)));
