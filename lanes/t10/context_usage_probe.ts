// Probe (lane t10): the pure functions of runtime/methods/context-usage.ts.
import {
  buildContextUsageBreakdownFromSnapshot,
  estimatedMetric,
  sumMetrics,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts";

const snapshots: unknown[] = [
  {},
  { categories: "x" },
  {
    categories: [
      { source: "system_prompt", chars: 12.9 },
      { source: "messages", chars: 0 },
      { source: "skills", chars: -1 },
      { source: "nope", chars: 5 },
      { source: "tool_prompt", chars: "7" },
      null,
      { source: "mcp_tool_schemas", chars: 3 },
    ],
  },
];
for (const snapshot of snapshots) {
  console.log(JSON.stringify(buildContextUsageBreakdownFromSnapshot(snapshot as never)));
}
import { estimatedMetricFromKnown } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts";
console.log(JSON.stringify((estimatedMetric as Function).call({ estimatedMetricFromKnown }, "héllo \u{1f600} world", "low")));
console.log(JSON.stringify(sumMetrics([{ chars: 3, tokens: 1 }, { chars: 10, tokens: 4 }], "high")));
