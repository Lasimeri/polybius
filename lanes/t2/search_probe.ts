// What the original offers and answers for file search when the embedded-search branch is off
// (Bash available, Glob and Grep registered): the tool list and its order, the provider
// definitions of Bash, Glob and Grep, and the texts Glob and Grep return on a fixture tree, with
// the ripgrep engine and with the JavaScript engine. Run: ./x js lanes/t2/search_probe.ts
import { mkdirSync, writeFileSync, utimesSync, existsSync } from "node:fs";
import { join } from "node:path";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const handlers = await import(`${P}/core/src/tool/handlers/index.ts`);
const { globToolEntry } = await import(`${P}/core/src/tool/handlers/glob.ts`);
const { grepToolEntry } = await import(`${P}/core/src/tool/handlers/grep.ts`);
const { createBashToolEntry } = await import(`${P}/core/src/tool/handlers/bash.ts`);
const order = await import(`${P}/core/src/tool/provider-visible-order.ts`);
const fsAdapter = await import(`${P}/adapters/src/fs/index.ts`);
const capability = await import(`${P}/core/src/embedded-search/capability.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

// The adapter runs the bundled ripgrep WASM in an eval'd worker that imports "ripgrep" by name,
// which bun cannot resolve from there; the adapter's own test seam runs the same call in-process
// (same arguments, preopens and options as RIPGREP_WORKER_SOURCE), so the "rg" rows below are
// the real ripgrep engine, not the JavaScript fallback.
const { ripgrep } = await import("/path/to/polybius-dev/ref/ZCodium-build/node_modules/ripgrep/lib/index.mjs");
fsAdapter.setRipgrepWorkerFactoryForTests((workerData: { args: string[]; preopens: Record<string, string> }) => {
  const listeners: Record<string, (value: unknown) => void> = {};
  queueMicrotask(async () => {
    try {
      const result = await ripgrep(workerData.args, { buffer: true, env: {}, nodeWasi: false, preopens: workerData.preopens, returnOnExit: true });
      listeners.message?.({ type: "result", result });
    } catch (error) {
      listeners.message?.({ type: "error", error: { message: String(error), name: "Error" } });
    }
  });
  return { once(event: string, listener: (value: unknown) => void) { listeners[event] = listener; return this; }, terminate() { return Promise.resolve(0); } };
});

console.log("# embedded-search branch decision");
show("bash available", capability.resolveEmbeddedSearchBranchCapability({ bashAvailable: true }));
show("bash unavailable", capability.resolveEmbeddedSearchBranchCapability({ bashAvailable: false }));
show("flag off", capability.resolveEmbeddedSearchBranchCapability({ bashAvailable: true, embeddedSearchBranchEnabled: false }));

console.log("# registerBuiltInTools names");
for (const flag of [false, true]) {
  const names: string[] = [];
  handlers.registerBuiltInTools({ register: (e: { metadata: { name: string } }) => names.push(e.metadata.name) }, { embeddedSearchEnabled: flag });
  show(`registered embedded=${flag}`, names);
}
show("order of screen tools", order.orderProviderVisibleToolContracts(["Read", "Write", "Edit", "Bash", "Glob", "Grep"].map((name) => ({ name })) as never).map((t: { name: string }) => t.name));

console.log("# definitions (description, inputSchema)");
const bashOff = createBashToolEntry({ embeddedSearchEnabled: false });
show("bash description", bashOff.metadata.description);
show("bash schema", bashOff.inputSchema);
show("glob description", globToolEntry.metadata.description);
show("glob schema", globToolEntry.inputSchema);
show("grep description", grepToolEntry.metadata.description);
show("grep schema", grepToolEntry.inputSchema);
show("glob entry", { permission: globToolEntry.permission, resultBudget: globToolEntry.resultBudget, timeout: globToolEntry.timeout, cancellation: globToolEntry.cancellation, metadata: globToolEntry.metadata, capability: globToolEntry.capability });
show("grep entry", { permission: grepToolEntry.permission, resultBudget: grepToolEntry.resultBudget, timeout: grepToolEntry.timeout, cancellation: grepToolEntry.cancellation, metadata: grepToolEntry.metadata, capability: grepToolEntry.capability });

console.log("# fixture");
const root = "/path/to/polybius-dev/Rust-Port/lanes/t2/scratch/search-fixture-2";
const files: [string, string, number][] = [
  ["a.ts", "const x = 1;\nfunction foo() {\n  return x;\n}\n", 1_700_000_005],
  ["b.js", "foo bar\nFOO baz\nqux foo foo\n", 1_700_000_004],
  ["sub/c.ts", "let y = foo();\n", 1_700_000_003],
  ["sub/deep/d.md", "# Foo\nno match here\n", 1_700_000_002],
  [".git/hidden.ts", "foo\n", 1_700_000_009],
  [".hidden/e.ts", "foo hidden\n", 1_700_000_001],
  ["crlf.txt", "one\r\nfoo two\r\nthree\r\n", 1_700_000_000],
  // ripgrep honours `.ignore` files, the JavaScript engine does not.
  [".ignore", "ignored.txt\n", 1_600_000_001],
  ["ignored.txt", "foo ignored\n", 1_600_000_001],
];
for (const [name, content, mtime] of files) {
  const path = join(root, name);
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, content);
  utimesSync(path, mtime, mtime);
}
const many = join(root, "many");
mkdirSync(many, { recursive: true });
for (let i = 0; i < 105; i += 1) {
  const path = join(many, `f${String(i).padStart(3, "0")}.log`);
  if (!existsSync(path)) writeFileSync(path, "x\n");
  utimesSync(path, 1_600_000_000, 1_600_000_000);
}
show("fixture root", root);

const context = (adapter: unknown) => ({
  fileSystemPort: adapter, workingDirectory: root, workspaceRoot: root, abortSignal: new AbortController().signal,
  toolCallId: "c", traceId: "t", sessionId: "s",
});
const run = async (label: string, entry: { handler: Function; formatModelContent: Function }, input: object, adapter: unknown) => {
  try {
    const output = await entry.handler(input, context(adapter));
    const { durationMs: _d, ...rest } = output as { durationMs: number };
    show(`${label} output`, rest);
    show(`${label} model`, entry.formatModelContent(output));
  } catch (error) {
    show(`${label} error`, { name: (error as Error).name, message: (error as Error).message, code: (error as { code?: unknown }).code });
  }
};

// A directory beside the workspace: the original does not block paths outside the workspace.
const outside = join(root, "..", "search-outside");
mkdirSync(outside, { recursive: true });
writeFileSync(join(outside, "z.ts"), "foo outside\n");
utimesSync(join(outside, "z.ts"), 1_700_000_000, 1_700_000_000);

console.log("# Glob");
const jsAdapter = fsAdapter.createNodeFileSystemAdapter({ textSearchEngine: "javascript" });
for (const input of [
  { pattern: "**/*.ts" }, { pattern: "*.ts" }, { pattern: "*.{ts,js}" }, { pattern: "nomatch*" }, { pattern: "*.ts", path: "sub" },
  { pattern: "**/*.log" }, { pattern: "  " }, { pattern: "*", path: "missing" }, { pattern: "sub/**" }, { pattern: "./a.ts" }, { pattern: "**/d.md" },
  { pattern: "[a-c].ts" }, { pattern: "*.ts", path: "../search-outside" },
])
  await run(`glob ${JSON.stringify(input)}`, globToolEntry, input, jsAdapter);

console.log("# Grep (both engines)");
const grepInputs = [
  { pattern: "foo" }, { pattern: "foo", output_mode: "content" }, { pattern: "foo", output_mode: "content", "-n": false },
  { pattern: "foo", "-i": true, output_mode: "count" }, { pattern: "foo", glob: "*.ts" }, { pattern: "foo", type: "js", output_mode: "content" },
  { pattern: "return", output_mode: "content", "-C": 1 }, { pattern: "foo", output_mode: "content", "-B": 1 },
  { pattern: "foo", head_limit: 1 }, { pattern: "foo", offset: 1 }, { pattern: "foo", output_mode: "content", head_limit: 2, offset: 1 },
  { pattern: "foo\\(\\) \\{\\n  return", multiline: true, output_mode: "content" }, { pattern: "(" }, { pattern: "zzz" },
  { pattern: "zzz", output_mode: "content" }, { pattern: "zzz", output_mode: "count" }, { pattern: "fo+", "-o": true, output_mode: "content" },
  { pattern: "foo", path: "sub" }, { pattern: "foo", path: "b.js", output_mode: "content" }, { pattern: "foo", path: "missing" },
  { pattern: "two", output_mode: "content" }, { pattern: "x", output_mode: "count", head_limit: 0 },
  { pattern: "foo", path: "../search-outside", output_mode: "content" },
];
for (const input of grepInputs) {
  await run(`grep js ${JSON.stringify(input)}`, grepToolEntry, input, jsAdapter);
  await run(`grep rg ${JSON.stringify(input)}`, grepToolEntry, input, fsAdapter.createNodeFileSystemAdapter());
}
