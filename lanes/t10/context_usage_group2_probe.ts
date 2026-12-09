// Probe (lane t10): group 2 of runtime/methods/context-usage.ts (tool, skill, role details).
import {
  buildMessageRoleBreakdown,
  buildSkillUsageDetails,
  buildToolUsageDetail,
  estimatedMetric,
  estimatedMetricFromKnown,
} from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts";

const self: Record<string, unknown> = { estimatedMetricFromKnown };
self.estimatedMetric = (estimatedMetric as Function).bind(self);

const messages = [
  { role: "system", content: "You are a helper." },
  { role: "user", content: "hello é" },
  {
    role: "assistant",
    content: "",
    toolCalls: [{ id: "c1", name: "read", input: { path: "a.txt" } }],
  },
  { role: "tool", content: "file text", toolCallId: "c1", toolName: "read" },
  { role: "user", content: "again" },
];
console.log(JSON.stringify((buildMessageRoleBreakdown as Function).call(self, messages)));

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
    sideEffectScope: "external",
  },
];
for (const tool of tools) {
  console.log(JSON.stringify((buildToolUsageDetail as Function).call(self, tool)));
}

self.skillLoadOutcome = {
  skills: [
    {
      name: "pdf",
      description: "PDF tools",
      whenToUse: "",
      source: "user",
      scope: "global",
      path: "skills/pdf/SKILL.md",
    },
  ],
};
console.log(JSON.stringify((buildSkillUsageDetails as Function).call(self)));
