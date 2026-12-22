// Lane t16 run 2: pins the expected values of the tests of crates/zc-tui/src/app_submit.rs with
// the original's app-submit.ts (pure functions only). Prints "label<TAB>json" lines.
// Run: HOME=$PWD/lanes/t16/scratch/home ./x js lanes/t16/submit_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t16/scratch");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const { appendAgentResult, redactSensitivePromptForTranscript } = await import(`${B}/tui/src/app-submit.ts`);
const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value ?? null)}`);

for (const text of [
  "  /login zai-coding-plan-api-key sk-123 ",
  "/login bigmodel-coding-plan-api-key a b",
  "/login zai-coding-plan-api-key",
  "/login zai-coding-plan-api-keyX secret",
  "/loginzai-coding-plan-api-key secret",
  "/login other secret",
  "hello",
]) {
  out(`redact ${JSON.stringify(text)}`, redactSensitivePromptForTranscript(text));
}
const agent = (content: string) => ({ content, role: "agent" });
out("append", appendAgentResult([agent("earlier")], { response: "Done." }));
out("blank", appendAgentResult([agent("x")], { response: "  " }));
out("reset", appendAgentResult([agent("x")], { response: "", resetSessionProjection: true }));
out(
  "restored",
  appendAgentResult([agent("x")], {
    response: "ignored? no: appended",
    restoredMessages: [
      {
        id: "m1",
        content: "",
        role: "agent",
        parts: [
          { type: "text", text: "  " },
          { type: "thought", text: "Hmm\u00e9" },
          {
            type: "tool",
            toolCallId: "call-1",
            toolName: "TodoWrite",
            input: { todos: [] },
            status: "failed",
            error: "",
            output: "out",
            title: "T",
          },
        ],
      },
      { content: "hi", role: "user" },
    ],
  }),
);
