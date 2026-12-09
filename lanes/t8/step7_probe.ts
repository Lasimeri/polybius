// Lane t8, second brief step 4: the original's ToolSearch history functions.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const H = await import(`${R}/core/src/tool/search/history.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

out("metadata", H.compactDiscoveryMetadata({ boundaryId: "b-1", preCompactDiscoveredTools: ["Grep", "mcp__x__y"] }));
out("metadata_empty", H.compactDiscoveryMetadata({ boundaryId: "b-2" }));
const history = H.collectToolSearchHistory([
  {
    kind: "attachment",
    content: "boundary",
    metadata: { source: "real_user", compactBoundary: { boundaryId: "b", preCompactDiscoveredTools: ["Old"] } },
  },
  {
    kind: "message",
    message: {
      role: "tool",
      toolCallId: "c1",
      toolName: "ToolSearch",
      content: [{ type: "tool_reference", toolName: "Grep" }, { type: "text", text: "x" }],
    },
  },
  { kind: "message", message: { role: "tool", isError: true, content: [{ type: "tool_reference", toolName: "Failed" }] } },
  { kind: "message", message: { role: "assistant", content: [{ type: "tool_reference", toolName: "NotTool" }] } },
  { kind: "message", message: { role: "tool", content: "plain text" } },
]);
out("history", { discovered: [...history.discovered].sort(), preCompactDiscoveredTools: [...history.preCompactDiscoveredTools].sort() });
out("discovered_empty", [...H.collectDiscoveredTools([])]);
