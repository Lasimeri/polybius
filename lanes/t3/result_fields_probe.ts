// BRIEF-14: what the original's call-runner pieces produce for the result fields, pinned in
// crates/zc-core (read_file_state_metadata.rs, read_file_state_hydrator.rs,
// executor/result_serialization.rs) and crates/polybius/tests/agent_loop.rs.
// Part A: the read-file state metadata a Read (whole, range, unchanged), a Write and an Edit
// record (recordReadFileStateMetadata), times masked as relations.
// Part B: hydrateReadFileStateFromSession over those parts (restored entries, counts), then an
// Edit on the restored state: unchanged file (succeeds), file changed outside (refused text).
// Part C: serializeOutput (no artifact store) for empty, small, over-budget head and tail
// outputs, multibyte text cut at the byte budget.
// Run: ./x js lanes/t3/result_fields_probe.ts
import * as fs from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { NodeFileSystemAdapter } = await import(`${P}/adapters/src/fs/index.ts`);
const { readToolEntry } = await import(`${P}/core/src/tool/handlers/read.ts`);
const { writeToolEntry } = await import(`${P}/core/src/tool/handlers/write.ts`);
const { editToolEntry } = await import(`${P}/core/src/tool/handlers/edit.ts`);
const { grepToolEntry } = await import(`${P}/core/src/tool/handlers/grep.ts`);
const { bashToolEntry } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const { serializeOutput } = await import(`${P}/core/src/tool/executor/result-serialization.ts`);
const { hydrateReadFileStateFromSession } = await import(`${P}/core/src/agent/read-file-state-hydrator.ts`);
const { isToolHandlerFailure } = await import(`${P}/core/src/tool/executor/errors.ts`);

const dir = `${import.meta.dir}/scratch/resultfields-${process.pid}`;
fs.mkdirSync(dir, { recursive: true });
const hide = (value: unknown) => JSON.parse(JSON.stringify(value ?? null).split(dir).join("<dir>"));
const file = (name: string) => `${dir}/${name}`;
const entries: Record<string, any> = { Read: readToolEntry, Write: writeToolEntry, Edit: editToolEntry };
const parts: any[] = [];

function context(readFileState: Map<string, unknown>, record: (m: any) => void) {
  return {
    toolCallId: "call_1",
    sessionId: "s",
    traceId: "t",
    workingDirectory: dir,
    workspaceRoot: dir,
    fileSystemPort: new NodeFileSystemAdapter(),
    readFileState,
    recordReadFileStateMetadata: record,
    abortSignal: new AbortController().signal,
  };
}

async function call(label: string, state: Map<string, unknown>, name: string, input: Record<string, unknown>) {
  let metadata: any;
  const before = Date.now();
  const row: Record<string, unknown> = { label };
  try {
    const output = await entries[name].handler(input, context(state, (m) => (metadata = m)));
    if (isToolHandlerFailure(output)) row.failure = output.message;
    else row.type = (output as any).type ?? "ok";
  } catch (error: any) {
    row.error = error.message;
  }
  const after = Date.now();
  if (metadata) {
    const stat = fs.statSync(String(metadata.path));
    row.keys = Object.keys(metadata).join(",");
    row.metadata = {
      ...metadata,
      readAtMs: metadata.readAtMs >= before && metadata.readAtMs <= after ? "<in call>" : metadata.readAtMs,
      mtimeMs: metadata.mtimeMs === Math.floor(stat.mtimeMs) ? "<floor(stat.mtimeMs)>" : metadata.mtimeMs,
      revisionId:
        metadata.revisionId === `mtime:${Math.floor(stat.mtimeMs)}:size:${stat.size}`
          ? "mtime:<floor(stat.mtimeMs)>:size:<size>"
          : metadata.revisionId,
    };
    parts.push({ id: `p${parts.length}`, type: "tool", tool: name, state: { status: "completed", input, output: "x", metadata: { readFileState: metadata } } });
  } else {
    row.metadata = null;
  }
  console.log(JSON.stringify(hide(row)));
}

// Part A
fs.writeFileSync(file("a.txt"), "alpha\nbeta\ngamma\n");
const live = new Map();
await call("A1 Read whole", live, "Read", { file_path: file("a.txt") });
await call("A2 Read range", live, "Read", { file_path: file("a.txt"), offset: 2, limit: 1 });
await call("A3 Read unchanged", live, "Read", { file_path: file("a.txt") });
await call("A4 Write new", live, "Write", { file_path: file("b.txt"), content: "one\ntwo\n" });
await call("A5 Edit", live, "Edit", { file_path: file("b.txt"), old_string: "two", new_string: "three" });
await call("A6 Read offset 1", live, "Read", { file_path: file("a.txt"), offset: 1 });

// Part B
const restored = new Map();
const result = await hydrateReadFileStateFromSession({
  messages: [{ info: { id: "m1", role: "assistant" }, parts }],
  readFileState: restored,
  workingDirectory: dir,
  workspaceRoot: dir,
});
console.log(JSON.stringify({ label: "B1 hydrate", result }));
for (const [key, entry] of restored) {
  const e = entry as any;
  console.log(JSON.stringify(hide({
    label: "B2 entry",
    key: key.split("\0").join("|"),
    keys: Object.keys(e).join(","),
    path: e.path, content: e.content, offset: e.offset ?? "undefined", limit: e.limit ?? "undefined",
    isPartialView: e.isPartialView, sourceTool: e.sourceTool,
    readAtIsDate: e.readAt instanceof Date,
  })));
}
await call("B3 Edit after reopen, unchanged", restored, "Edit", { file_path: file("b.txt"), old_string: "one", new_string: "uno" });
const fresh = new Map();
await hydrateReadFileStateFromSession({ messages: [{ info: { id: "m1", role: "assistant" }, parts }], readFileState: fresh, workingDirectory: dir, workspaceRoot: dir });
await new Promise((resolve) => setTimeout(resolve, 20));
fs.writeFileSync(file("a.txt"), "alpha\nBETA\ngamma\n");
await call("B4 Edit after reopen, changed outside", fresh, "Edit", { file_path: file("a.txt"), old_string: "gamma", new_string: "delta" });
await call("B5 Edit never read", new Map(), "Edit", { file_path: file("a.txt"), old_string: "gamma", new_string: "delta" });

// Part C
const signal = new AbortController().signal;
const trace = { traceId: "t", spanId: "s" };
const plainGrep = { ...grepToolEntry, formatModelContent: undefined };
const plainBash = { ...bashToolEntry, formatModelContent: undefined };
const ser = async (label: string, entry: any, output: unknown) => {
  const s = await serializeOutput({}, output, entry, trace, "call_1", signal);
  const content = String(s.content);
  console.log(JSON.stringify({
    label, keys: Object.keys(s).join(","), originalBytes: s.originalBytes, returnedBytes: s.returnedBytes,
    truncated: s.truncated, budgetStrategy: s.budgetStrategy, artifactPath: s.artifactPath ?? "undefined",
    sameModel: s.modelContent === s.content,
    head: content.slice(0, 40), tail: content.slice(-140), length: content.length,
  }));
};
console.log(JSON.stringify({ label: "C0 budgets", grep: grepToolEntry.resultBudget, bash: bashToolEntry.resultBudget, read: readToolEntry.resultBudget, maxModelChars: [grepToolEntry.maxModelChars ?? null, bashToolEntry.maxModelChars ?? null] }));
await ser("C1 empty", plainGrep, "");
await ser("C2 blank", plainGrep, " \n\t ");
await ser("C3 small object", plainGrep, { a: 1, b: "x" });
await ser("C4 grep over budget", plainGrep, "line\n".repeat(30_000));
await ser("C5 bash over budget tail", plainBash, "0123456789".repeat(4_000) + "END");
await ser("C6 multibyte head", plainGrep, String.fromCodePoint(0xe9).repeat(60_000));
await ser("C7 artifact path in output", plainGrep, { rawOutputPath: "/x/raw.log", text: "y".repeat(10) });
await ser("C8 undefined", plainGrep, undefined);
