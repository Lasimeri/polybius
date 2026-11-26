// Prints what the original Write and Edit tools answer for a fixed sequence of calls on real
// files: the output, the text the model reads (or the error / handler failure), the display of
// the tool row (createToolResultDisplay + formatFileDiffDisplay), and the file afterwards. The
// scratch directory of the run is printed as <dir>. Pinned in crates/polybius/tests/file_tools.rs.
// Run: ./x js lanes/t3/file_tools_probe.ts
import * as fs from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { NodeFileSystemAdapter } = await import(`${P}/adapters/src/fs/index.ts`);
const { readToolEntry } = await import(`${P}/core/src/tool/handlers/read.ts`);
const { writeToolEntry } = await import(`${P}/core/src/tool/handlers/write.ts`);
const { editToolEntry } = await import(`${P}/core/src/tool/handlers/edit.ts`);
const { createToolResultDisplay } = await import(`${P}/core/src/tool/executor/result-display.ts`);
const { formatFileDiffDisplay } = await import(`${P}/tui/src/app-tool-diff-display.ts`);
const { isToolHandlerFailure } = await import(`${P}/core/src/tool/executor/errors.ts`);

const dir = `${import.meta.dir}/scratch/fileprobe-${process.pid}`;
fs.mkdirSync(dir, { recursive: true });
const hide = (value: unknown) => JSON.parse(JSON.stringify(value ?? null).split(dir).join("<dir>"));
const readFileState = new Map();
const context = {
  toolCallId: "call_1",
  sessionId: "s",
  traceId: "t",
  workingDirectory: dir,
  workspaceRoot: dir,
  fileSystemPort: new NodeFileSystemAdapter(),
  readFileState,
  abortSignal: new AbortController().signal,
};
const entries: Record<string, any> = { Read: readToolEntry, Write: writeToolEntry, Edit: editToolEntry };

async function call(label: string, name: string, input: Record<string, unknown>) {
  const entry = entries[name];
  const row: Record<string, unknown> = { label };
  try {
    const parsed = entry.runtimeInputSchema ? entry.runtimeInputSchema.parse(input) : input;
    const output = await entry.handler(parsed, context);
    if (isToolHandlerFailure(output)) {
      row.failure = { errorCode: output.errorCode, model: `<tool_use_error>${output.message}</tool_use_error>` };
    } else {
      const model = entry.formatModelContent ? entry.formatModelContent(output) : output;
      if (name !== "Read") {
        const { perf, ...rest } = output as Record<string, unknown>;
        row.output = rest;
        const display = createToolResultDisplay(name, output);
        row.display = display ?? null;
        const formatted = display?.kind === "file_diff" ? formatFileDiffDisplay(display as any) : null;
        row.lines = formatted?.lines ?? null;
        row.diff = formatted?.diff ?? null;
      }
      row.model = typeof model === "string" ? model : JSON.stringify(model).slice(0, 80);
    }
  } catch (error: any) {
    row.error = { type: error.type ?? error.name, message: error.message };
  }
  console.log(JSON.stringify(hide(row)));
}
const file = (name: string) => `${dir}/${name}`;
const show = (name: string) => console.log(JSON.stringify({ label: `file ${name}`, content: fs.readFileSync(file(name), "utf8") }));

await call("W1 create", "Write", { file_path: file("a.txt"), content: "hello\nworld\n" });
show("a.txt");
await call("W2 overwrite after own write", "Write", { file_path: file("a.txt"), content: "hello\nthere\nworld\n" });
fs.writeFileSync(file("b.txt"), "one\ntwo\n");
await call("W3 existing never read", "Write", { file_path: file("b.txt"), content: "x\n" });
await call("W4 read", "Read", { file_path: file("b.txt") });
await call("W4 write after read", "Write", { file_path: file("b.txt"), content: "one\n2\nthree\n" });
show("b.txt");
await call("W5 read", "Read", { file_path: file("b.txt") });
await new Promise((resolve) => setTimeout(resolve, 20));
fs.writeFileSync(file("b.txt"), "changed outside\n");
await call("W5 stale", "Write", { file_path: file("b.txt"), content: "y\n" });
await call("W6 parents", "Write", { file_path: file("sub/dir/c.txt"), content: "deep" });
show("sub/dir/c.txt");
await call("W7 relative", "Write", { file_path: "rel.txt", content: "r\n" });
show("rel.txt");
const many = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n") + "\n";
const manyChanged = Array.from({ length: 30 }, (_, i) => (i % 2 ? `LINE ${i + 1}` : `line ${i + 1}`)).join("\n") + "\n";
await call("W8 long create", "Write", { file_path: file("long.txt"), content: many });
await call("W8 long rewrite", "Write", { file_path: file("long.txt"), content: manyChanged });

fs.writeFileSync(file("e.txt"), "alpha beta\ngamma beta\ndelta\n");
await call("E1 not read", "Edit", { file_path: file("e.txt"), old_string: "delta", new_string: "DELTA" });
await call("E2 read", "Read", { file_path: file("e.txt") });
await call("E2 unique", "Edit", { file_path: file("e.txt"), old_string: "delta", new_string: "DELTA" });
show("e.txt");
await call("E3 not found", "Edit", { file_path: file("e.txt"), old_string: "xyz", new_string: "q" });
await call("E4 ambiguous", "Edit", { file_path: file("e.txt"), old_string: "beta", new_string: "B" });
await call("E5 replace all", "Edit", { file_path: file("e.txt"), old_string: "beta", new_string: "B", replace_all: true });
show("e.txt");
await call("E6 no change", "Edit", { file_path: file("e.txt"), old_string: "B", new_string: "B" });
await call("E7 missing similar", "Edit", { file_path: file("e.md"), old_string: "a", new_string: "b" });
await call("E7 missing far", "Edit", { file_path: file("zzzzzzzz.rs"), old_string: "a", new_string: "b" });
await call("E8 create with empty old", "Edit", { file_path: file("new.txt"), old_string: "", new_string: "fresh\n" });
show("new.txt");
await call("E9 empty old on existing", "Edit", { file_path: file("e.txt"), old_string: "", new_string: "x" });
fs.writeFileSync(file("del.txt"), "keep\ndrop\nkeep2\n");
await call("E10 read", "Read", { file_path: file("del.txt") });
await call("E10 delete line", "Edit", { file_path: file("del.txt"), old_string: "drop", new_string: "" });
show("del.txt");
fs.writeFileSync(file("crlf.txt"), "a\r\nb\r\nc\r\n");
await call("E11 read", "Read", { file_path: file("crlf.txt") });
await call("E11 crlf", "Edit", { file_path: file("crlf.txt"), old_string: "b", new_string: "B" });
show("crlf.txt");
await call("E12 empty path", "Edit", { file_path: "", old_string: "a", new_string: "b" });
fs.writeFileSync(file("n.ipynb"), "{}\n");
await call("E13 read", "Read", { file_path: file("n.ipynb") });
await call("E13 notebook", "Edit", { file_path: file("n.ipynb"), old_string: "{}", new_string: "[]" });
fs.writeFileSync(file("s.txt"), "s1\n");
await call("E14 read", "Read", { file_path: file("s.txt") });
await new Promise((resolve) => setTimeout(resolve, 20));
fs.writeFileSync(file("s.txt"), "s1 changed\n");
await call("E14 stale", "Edit", { file_path: file("s.txt"), old_string: "s1", new_string: "s2" });
fs.writeFileSync(file("q.txt"), "x = 1\nx = 1\n");
await call("E15 read", "Read", { file_path: file("q.txt") });
await call("E15 replace_all as text", "Edit", { file_path: file("q.txt"), old_string: "x = 1", new_string: "x = 2", replace_all: "true" });
show("q.txt");
await call("E16 dollar", "Edit", { file_path: file("q.txt"), old_string: "x = 2\nx = 2", new_string: "$& and $$" });
show("q.txt");
