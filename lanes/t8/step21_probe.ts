// Lane t8: compact/microcompact.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const M = await import(`${R}/core/src/compact/microcompact.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const big = "x".repeat(3000);
const asst = (id: string) => ({ role: "assistant", content: "", toolCalls: [{ id, input: { p: 1 }, name: "Read" }] });
const tool = (id: string, name = "Read", content: unknown = big, extra: object = {}) => ({ role: "tool", content, toolCallId: id, toolName: name, ...extra });
const msgs = [
  { role: "user", content: "hi" },
  asst("a"), tool("a"),
  asst("b"), tool("b"), tool("b2", "Bash"),
  asst("c"), tool("c", "Custom"),
  asst("d"), tool("d", "Read", big, { isError: true }),
  asst("e"), tool("e", "Read", [{ type: "image", mediaType: "image/png", dataUrl: "data:image/png;base64,AA" }]),
  asst("f"), tool("f", "Read", "[Old tool result content cleared]"),
  asst("g"), tool("g"),
  asst("h"), tool("h"),
  { role: "tool", content: big, toolCallId: "orphan", toolName: "Read" },
];
const run = (label: string, extra: object) => {
  const r = M.maybeLocalMicrocompactMessages({ messages: msgs, nowMs: 1_000_000_000, ...extra });
  out(label, { decision: r.decision, payload: r.payload, contents: r.messages.map((m: { content: unknown }) => typeof m.content === "string" ? m.content.slice(0, 12) : "blocks") });
};
out("bigLen", big.length);
out("threshold", [0, 1000, 2000, 2222, 20000, 200000, 167000].map((v) => M.buildDefaultMicrocompactThreshold(v)));
run("disabled", { config: { enabled: false, thresholdTokens: 5 } });
run("not_triggered", { config: {} });
run("time_keep2", { config: { keepRecentToolResults: 2 }, lastAssistantCompletedAtMs: 1_000_000_000 - 3_600_001 });
run("time_not_elapsed", { config: {}, lastAssistantCompletedAtMs: 1_000_000_000 - 3_600_000 });
run("pressure_keep0", { config: { thresholdTokens: 10, keepRecentToolResults: 0, clearErrorResults: true } });
run("nothing_to_clear", { config: { thresholdTokens: 10, keepRecentToolResults: 50 } });
run("below_min", { config: { thresholdTokens: 10, keepRecentToolResults: 2, minTokenSavings: 100000 } });
run("no_candidates", { config: { thresholdTokens: 10, compactableToolNames: ["None"] } });
run("resolver", { config: { thresholdTokens: 10, keepRecentToolResults: 1 }, resolveToolResultName: (_m: unknown, i: number) => (i === 7 ? "Read" : i === 2 ? undefined : (_m as { toolName?: string }).toolName) });
