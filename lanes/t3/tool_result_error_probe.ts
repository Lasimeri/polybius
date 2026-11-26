// Prints the original's `isErrorForToolResult` (runtime/helpers/tool-result.ts) for successful
// results of Bash and other tools, so the screen's is_error flag is pinned (chat_tools.rs
// `is_error_output`). Run: ./x js lanes/t3/tool_result_error_probe.ts
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { isErrorForToolResult } = await import(`${P}/core/src/runtime/helpers/tool-result.ts`);

const rows: [string, unknown][] = [
  ["Bash", { interrupted: false, status: "completed", exitCode: 0 }],
  ["Bash", { interrupted: true, status: "completed", exitCode: 0 }],
  ["Bash", { interrupted: false, status: "failed", exitCode: 2 }],
  ["Bash", { interrupted: false, status: "failed", exitCode: 1, returnCodeInterpretation: "No matches found" }],
  ["Bash", { interrupted: false, status: "failed", exitCode: 1, returnCodeInterpretation: "Some other text" }],
  ["Bash", { interrupted: false, status: "failed", exitCode: 0 }],
  ["Bash", { interrupted: false, status: "failed", exitCode: "2" }],
  ["Bash", { status: "failed", exitCode: 2 }],
  ["Bash", { interrupted: "yes", status: "failed", exitCode: 2 }],
  ["Bash", { interrupted: false, isError: true }],
  ["Bash", { interrupted: true, is_error: false }],
  ["Write", { interrupted: true, status: "failed", exitCode: 2 }],
  ["Read", { isError: true }],
  ["Read", "plain text"],
  ["Read", [1, 2]],
];
for (const [toolName, output] of rows) {
  const value = isErrorForToolResult({ toolCallId: "c", toolName, success: true, output });
  console.log(JSON.stringify([toolName, output, value]));
}
console.log(JSON.stringify(["failed result", isErrorForToolResult({ toolCallId: "c", toolName: "Bash", success: false, output: null })]));
