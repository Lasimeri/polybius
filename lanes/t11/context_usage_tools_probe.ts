// Probe (lane t11, tenth run): buildToolUsageDetail of runtime/methods/context-usage.ts with a
// sideEffectScope inside the original's union ("network"); lanes/t10's probe passed
// "external", which the original's type does not admit and the Rust enum rejects.
import {
  buildToolUsageDetail,
  estimatedMetric,
  estimatedMetricFromKnown,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts";

const self: Record<string, unknown> = { estimatedMetricFromKnown };
self.estimatedMetric = (estimatedMetric as Function).bind(self);

const tools = [
  {
    name: "read",
    description: "Read a file",
    inputSchema: { type: "object", properties: { path: { type: "string" } } },
    readOnly: true,
  },
  {
    name: "mcp__srv__lookup",
    description: "Lookup",
    inputSchema: { type: "object" },
    readOnly: false,
    sideEffectScope: "network",
  },
];
for (const tool of tools) {
  console.log(JSON.stringify((buildToolUsageDetail as Function).call(self, tool)));
}
