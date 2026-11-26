// Prints what the original Read answers for a directory (and a few neighbours of that case):
// the model text, the error type and code, and whether it is a handler failure.
// Pinned in crates/polybius/tests/tools.rs. Run: ./x js lanes/t3/read_directory_probe.ts
import * as fs from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { NodeFileSystemAdapter } = await import(`${P}/adapters/src/fs/index.ts`);
const { readToolEntry } = await import(`${P}/core/src/tool/handlers/read.ts`);
const { isToolHandlerFailure, createErrorResult } = await import(`${P}/core/src/tool/executor/errors.ts`);
const { stringifyToolResultOutput } = await import(`${P}/core/src/runtime/helpers/tool-result.ts`);

const dir = `${import.meta.dir}/scratch/readdir-${process.pid}`;
fs.mkdirSync(`${dir}/sub/inner`, { recursive: true });
fs.writeFileSync(`${dir}/sub/a.txt`, "a\n");
const hide = (value: unknown) => JSON.parse(JSON.stringify(value ?? null).split(dir).join("<dir>"));
const context = {
  toolCallId: "call_1",
  sessionId: "s",
  traceId: "t",
  workingDirectory: dir,
  workspaceRoot: dir,
  fileSystemPort: new NodeFileSystemAdapter(),
  readFileState: new Map(),
  abortSignal: new AbortController().signal,
};
async function call(label: string, input: Record<string, unknown>) {
  const row: Record<string, unknown> = { label };
  const validation = readToolEntry.validateInput?.(input, {});
  if (validation && validation.result === false) row.validation = validation;
  try {
    const parsed = readToolEntry.runtimeInputSchema.parse(input);
    const output = await readToolEntry.handler(parsed, context);
    if (isToolHandlerFailure(output)) row.failure = output;
    else row.model = readToolEntry.formatModelContent(output);
  } catch (error: any) {
    row.error = { type: error.type ?? error.name, message: error.message, code: error.code ?? error.context?.code };
    const result = createErrorResult({ id: "call_1", name: "Read", input }, error);
    row.modelText = stringifyToolResultOutput(result);
    row.resultError = result.error;
  }
  console.log(JSON.stringify(hide(row)));
}
await call("directory absolute", { file_path: `${dir}/sub` });
await call("directory relative", { file_path: "sub" });
await call("directory trailing slash", { file_path: `${dir}/sub/` });
await call("workspace root", { file_path: dir });
await call("directory with offset", { file_path: `${dir}/sub`, offset: 2, limit: 3 });
