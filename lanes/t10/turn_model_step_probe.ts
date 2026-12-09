// Probe (lane t10): the pure parts of turn-model-step.ts, copied verbatim (the function is not
// exported): buildAutomationCreateLimitFallback (lines 814-819), the iteration attribute
// (lines 172 and 212) and the step finish reason (lines 123-129). Output is ASCII: every
// character above U+007F is printed as \u{hex}, the Rust escape form.
function buildAutomationCreateLimitFallback(input: string): string {
  if (/\p{Script=Han}/u.test(input)) {
    return "定时任务已达到 20 个上限，本次未创建。请前往“自动化”手动删除一个已有任务后重试。";
  }
  return "The limit of 20 scheduled tasks has been reached, so no task was created. Manually delete an existing task on the Automations page, then try again.";
}
const escape = (text: string): string =>
  Array.from(text)
    .map((ch) => (ch.codePointAt(0)! > 0x7f ? `\\u{${ch.codePointAt(0)!.toString(16)}}` : ch))
    .join("");
// The source text of line 816 must equal the escaped literal above (the probe's own check).
const source = await Bun.file(
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/turn-model-step.ts",
).text();
const line816 = source.split("\n")[815];
console.log("line816-matches", line816.includes(buildAutomationCreateLimitFallback("汉")));
const inputs = ["", "hello", "汉", "abc 字 def", "々", "あア", "가", "\u{20000}"];
for (const input of inputs) {
  console.log(JSON.stringify(escape(input)), "->", escape(buildAutomationCreateLimitFallback(input)));
}
for (const toolCallCount of [0, 1, 9, 10, 11, 19, 20, 21, 100, 101]) {
  console.log("iteration", toolCallCount, toolCallCount === 0 ? 0 : Math.ceil(toolCallCount / 10));
}
for (const result of ["output_continuation", "continue", "break"]) {
  console.log(
    "finish",
    result,
    result === "output_continuation"
      ? "model_completed"
      : result === "continue"
        ? "tool_requested"
        : "turn_completed",
  );
}
