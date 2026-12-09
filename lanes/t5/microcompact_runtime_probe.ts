// Probe (lane t5, fourteenth run): maybeLocalMicrocompactRuntimeEntries of
// runtime/helpers/compact.ts, imported from the reference build tree and run as it is.
// Run from lanes/t5/scratch: HOME=$PWD ../../../x js <absolute path of this file>
const core = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const { maybeLocalMicrocompactRuntimeEntries } = await import(`${core}/runtime/helpers/compact.ts`);

const big = "x".repeat(4000);
const msg = (message: Record<string, unknown>) => ({ type: "message", message });
const entries = [
  msg({ role: "user", content: "read the files" }),
  ...[1, 2, 3].flatMap((n) => [
    msg({
      role: "assistant",
      content: "",
      toolCalls: [{ id: `call_${n}`, name: "Read", input: { path: `f${n}` } }],
    }),
    msg({ role: "tool", content: `${big}${n}`, toolCallId: `call_${n}`, toolName: "Read" }),
  ]),
  msg({ role: "assistant", content: "done" }),
];
const show = (r: any) => ({
  decision: r.decision,
  payload: r.payload ?? null,
  contents: r.entries.map((e: any) =>
    typeof e.message.content === "string" ? e.message.content.slice(0, 40) : e.message.content,
  ),
});
const cfg = { thresholdTokens: 100, keepRecentToolResults: 1, minTokenSavings: 1 };
console.log(
  JSON.stringify({
    applied: show(maybeLocalMicrocompactRuntimeEntries({ config: cfg, entries, nowMs: 1000 })),
    disabled: show(
      maybeLocalMicrocompactRuntimeEntries({ config: { ...cfg, enabled: false }, entries, nowMs: 1000 }),
    ),
  }),
);
