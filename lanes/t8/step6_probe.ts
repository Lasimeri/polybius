// Lane t8, second brief step 2: the original's project memory root, memory file paths and the
// memory recall (content, manifest, selector).
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const P = await import(`${R}/core/src/memory/project-root.ts`);
const F = await import(`${R}/core/src/memory/memory-file-path.ts`);
const C = await import(`${R}/core/src/memory/recall/content.ts`);
const M = await import(`${R}/core/src/memory/recall/manifest.ts`);
const S = await import(`${R}/core/src/memory/recall/selector.ts`);
const I = await import(`${R}/core/src/memory/recall/index.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);
const attempt = (fn: () => unknown) => {
  try {
    return fn();
  } catch (error) {
    return `throw: ${(error as Error).message}`;
  }
};

// project-root.ts
const root = (label: string, input: Record<string, unknown>) => out(label, P.resolveProjectMemoryRoot(input));
root("root_identity", { cliStorageRoot: "/s", workspaceIdentity: "  my-id  ", workspacePath: "/w/a" });
root("root_blank_identity", { cliStorageRoot: "/s", workspaceIdentity: "   ", workspacePath: "/u/x/My Project!!" });
root("root_path", { cliStorageRoot: "/s/", workspacePath: "/u/x/My Project!!/" });
root("root_dots", { cliStorageRoot: "/s", workspacePath: "/w/..a.b-c_d.." });
root("root_long", { cliStorageRoot: "/s", workspacePath: `/w/${"Abc".repeat(20)}` });
root("root_unicode", { cliStorageRoot: "/s", workspacePath: `/w/${String.fromCodePoint(0xdc, 0x6e, 0xef)}code` });
root("root_only_symbols", { cliStorageRoot: "/s", workspacePath: "/w/@@@" });
root("root_root", { cliStorageRoot: "/s", workspacePath: "/" });
root("root_normalize", { cliStorageRoot: "/s", workspacePath: "/w/./b/../c" });

// memory-file-path.ts
const base = { rootDir: "/w/.mem", workingDirectory: "/w", workspaceRoot: "/w" };
for (const filePath of ["/w/.mem/a.md", ".mem/b/c.md", "/w/.mem", "/w/other/x.md", "/w/.mem/../x.md", "/w/.mem/.git/x.md", "/w/.mem/skills/s.md", "/w/.mem/Config. /x.md", "/w/.mem/x/HEAD", "~/x.md", "/elsewhere/.mem/a.md"]) {
  out(`contained ${filePath}`, attempt(() => F.resolveContainedMemoryFilePath({ ...base, filePath }) ?? null));
  out(`safe ${filePath}`, attempt(() => F.resolveSafeMemoryFilePath({ ...base, filePath }) ?? null));
}
for (const [rootDir, filePath] of [["/m", "/m/a.md"], ["/m", "/m"], ["/m", "/n/a.md"], ["/m", "/m/../m/a"], ["/m/", "/m/x/y"]]) {
  out(`relative ${rootDir} ${filePath}`, F.memoryFileRelativePath(rootDir, filePath) ?? null);
}
for (const segment of ["a/.git/x", "a/HEAD", "notes/config.md", "Config. /x", "skills:stream/x", "a\\b\\.Git", `ob${String.fromCodePoint(0x200c)}jects/x`, `x/${String.fromCodePoint(0xfeff)}.vscode`, "agents..", "plain/notes.md", "a//b", ""]) {
  out(`sensitive ${JSON.stringify(segment)}`, F.containsSensitiveMemoryPathSegment(segment));
}

// A file system of plain objects: path -> file | directory | symlink | failing.
type Node =
  | { kind: "file"; text: string; mtimeMs?: number; revision?: string; failRead?: boolean; failStat?: boolean }
  | { kind: "directory"; entries: string[] }
  | { kind: "symlink"; target: "file" | "directory" | "broken" };
const makeFs = (nodes: Record<string, Node>) => ({
  async listDirectory({ path }: { path: string }) {
    const node = nodes[path];
    if (!node || node.kind !== "directory") throw new Error(`not a directory: ${path}`);
    return {
      entries: node.entries.map((name) => {
        const child = `${path}/${name}`;
        return { kind: nodes[child]?.kind ?? "other", name, path: child };
      }),
    };
  },
  async stat({ path }: { path: string }) {
    const node = nodes[path];
    if (!node) throw new Error(`missing: ${path}`);
    if (node.kind === "symlink") {
      if (node.target === "broken") throw new Error(`broken: ${path}`);
      return { path, kind: node.target, sizeBytes: 0 };
    }
    if (node.kind === "file" && node.failStat) throw new Error(`stat failed: ${path}`);
    return { path, kind: node.kind, sizeBytes: 0, ...(node.kind === "file" && node.mtimeMs !== undefined ? { mtimeMs: node.mtimeMs } : {}) };
  },
  async readTextFileRange({ path, limitLines }: { path: string; limitLines: number }) {
    const node = nodes[path];
    if (!node || node.kind === "directory" || node.kind === "symlink" && node.target !== "file") throw new Error(`unreadable: ${path}`);
    if (node.kind === "symlink") return { content: "symlinked body", totalLines: 1, sizeBytes: 14 };
    if (node.failRead) throw new Error(`read failed: ${path}`);
    const lines = node.text.split("\n");
    return {
      content: lines.slice(0, limitLines).join("\n"),
      totalLines: lines.length,
      sizeBytes: Buffer.byteLength(node.text, "utf8"),
      ...(node.revision ? { revision: { id: node.revision } } : {}),
    };
  },
});

// recall/content.ts
const DAY = 86_400_000;
const NOW = 1_700_000_000_000;
const big = Array.from({ length: 60 }, (_, index) => `line ${index} ${"x".repeat(80)}`).join("\n");
const many = Array.from({ length: 205 }, (_, index) => `l${index}`).join("\n");
const contentFs = makeFs({
  "/m/a.md": { kind: "file", text: `${String.fromCodePoint(0xfeff)}first\r\nsecond`, revision: "rev-a" },
  "/m/big.md": { kind: "file", text: big },
  "/m/many.md": { kind: "file", text: many },
  "/m/empty.md": { kind: "file", text: "" },
  "/m/fail.md": { kind: "file", text: "x", failRead: true },
  "/m/wide.md": { kind: "file", text: `${String.fromCodePoint(0x4e2d).repeat(1365)}\nnext` },
});
const entries = [
  { filePath: "/m/a.md", filename: "a.md", mtimeMs: NOW - DAY * 1.5 },
  { filePath: "/m/big.md", filename: "big.md", mtimeMs: NOW - DAY * 3 },
  { filePath: "/m/fail.md", filename: "fail.md", mtimeMs: NOW },
  { filePath: "/m/many.md", filename: "many.md", mtimeMs: NOW + DAY * 5 },
  { filePath: "/m/empty.md", filename: "empty.md", mtimeMs: NOW - DAY * 2 },
  { filePath: "/m/wide.md", filename: "wide.md", mtimeMs: NOW - DAY * 2 - 1 },
];
const recalled = await C.readRecalledMemories({ entries, fileSystem: contentFs, nowMs: NOW });
out("recalled", recalled);
out("recalled_summary", recalled.map((memory: Record<string, unknown> & { content: string; header: string }) => ({
  filePath: memory.filePath,
  headerHead: memory.header.slice(0, 24),
  limit: memory.limit ?? null,
  revisionId: memory.revisionId ?? null,
  sizeBytes: memory.sizeBytes,
  contentUnits: memory.content.length,
  contentBytes: Buffer.byteLength(memory.content, "utf8"),
  contentTail: memory.content.slice(-150),
})));
out("request_tail", S.buildMemorySelectorRequest({ query: "find x", state: I.createMemoryRecallState() }).messages.slice(1).concat([{ schema: S.buildMemorySelectorRequest({ query: "q", state: I.createMemoryRecallState() }).responseJsonSchema }]));
out("attachment", C.formatRelevantMemoryAttachment(recalled.slice(0, 2)));
out("attachment_empty", C.formatRelevantMemoryAttachment([]));

// recall/manifest.ts
const manifestFs = makeFs({
  "/r": { kind: "directory", entries: ["MEMORY.md", "a.md", "sub", "notes.txt", "link.md", "broken.md", "dirlink.md", "bad.md", "other"] },
  "/r/MEMORY.md": { kind: "file", text: "index", mtimeMs: 9 },
  "/r/a.md": { kind: "file", text: "---\ndescription: Alpha facts\nmetadata:\n  type: feedback\ntype: user\n---\nbody", mtimeMs: 1_600_000_000_000.7 },
  "/r/sub": { kind: "directory", entries: ["b.md", "c.md", "d.md", "e.md", "f.md"] },
  "/r/sub/b.md": { kind: "file", text: `${String.fromCodePoint(0xfeff)}---\r\ntype: project\r\ndescription: ''\r\n---\r\n`, mtimeMs: 1_700_000_000_000 },
  "/r/sub/c.md": { kind: "file", text: "---\ndescription: [not, a, string]\ntype: bogus\n---", mtimeMs: 1_650_000_000_000 },
  "/r/sub/d.md": { kind: "file", text: "---\ndescription: no end\n", mtimeMs: 1_640_000_000_000 },
  "/r/sub/e.md": { kind: "file", text: "---\n: : bad yaml [\n---\n", mtimeMs: 1_630_000_000_000 },
  "/r/sub/f.md": { kind: "file", text: "---\nmetadata: { type: null }\ntype: reference\ndescription: Ref\n---\n" },
  "/r/notes.txt": { kind: "file", text: "not memory", mtimeMs: 5 },
  "/r/link.md": { kind: "symlink", target: "file" },
  "/r/broken.md": { kind: "symlink", target: "broken" },
  "/r/dirlink.md": { kind: "symlink", target: "directory" },
  "/r/bad.md": { kind: "file", text: "x", mtimeMs: 7, failStat: true },
});
const manifest = await M.scanMemoryManifest({ fileSystem: manifestFs, rootDir: "/r" });
out("manifest", manifest);
out("manifest_text", M.formatMemoryManifest(manifest));
out("manifest_missing_root", await M.scanMemoryManifest({ fileSystem: manifestFs, rootDir: "/nope" }));
const state = I.createMemoryRecallState();
const fromState = await M.getMemoryRecallManifest({ fileSystem: manifestFs, rootDir: "/r", state });
out("state_after_scan", { length: fromState.length, manifestLength: state.manifest?.length, selectorMessages: state.selectorMessages });
const emptyState = I.createMemoryRecallState();
out("state_empty_scan", { manifest: await M.getMemoryRecallManifest({ fileSystem: manifestFs, rootDir: "/nope", state: emptyState }), state: { ...emptyState, recalledPaths: [...emptyState.recalledPaths] } });

// recall/index.ts
const indexState = I.createMemoryRecallState();
out("can_start_fresh", I.canStartMemoryRecall(indexState));
I.recordRecalledMemories(indexState, [
  { content: `${String.fromCodePoint(0x1f600)}ab`, filePath: "/m/a.md", header: "", mtimeMs: 0, sizeBytes: 0 },
  { content: "x".repeat(61_436), filePath: "/m/b.md", header: "", mtimeMs: 0, sizeBytes: 0 },
]);
out("recorded", { chars: indexState.recalledContentCharacters, paths: [...indexState.recalledPaths], canStart: I.canStartMemoryRecall(indexState) });
I.recordRecalledMemories(indexState, [{ content: "y", filePath: "/m/a.md", header: "", mtimeMs: 0, sizeBytes: 0 }]);
out("recorded_limit", { chars: indexState.recalledContentCharacters, paths: [...indexState.recalledPaths], canStart: I.canStartMemoryRecall(indexState) });

// recall/selector.ts
const user = (content: unknown, extra: Record<string, unknown> = {}) => ({ kind: "message", message: { role: "user", content, ...extra } });
const queries: Array<[string, unknown[]]> = [
  ["latest_plain", [user("first question here"), { kind: "message", message: { role: "assistant", content: "a" } }, user("second question here")]],
  ["skip_attachment", [user("q one"), { kind: "attachment", content: "att", metadata: { source: "real_user" } }]],
  ["skip_tool", [user("q one"), user("tool result", { toolCallId: "c1" }), user("named", { toolName: "Read" })]],
  ["empty_tool_id", [user("q one"), user("q two", { toolCallId: "" })]],
  ["metadata_real", [user("q one"), { ...user("  <system-reminder> real"), metadata: { source: "real_user" } }]],
  ["metadata_other", [user("q one"), { ...user("q two"), metadata: { source: "legacy_synthetic" } }]],
  ["reminder_prefix", [user("q one"), user("\n\t <system-reminder>x</system-reminder>")]],
  ["blocks", [user([{ type: "text", text: "block one" }, { type: "text", text: "" }, { type: "text", text: "block two" }])]],
  ["none", [{ kind: "message", message: { role: "assistant", content: "a" } }]],
];
for (const [label, list] of queries) out(`query ${label}`, S.findLatestMemoryRecallQuery(list) ?? null);
for (const query of [undefined, "", "single", "  padded  ", "two words", `a${String.fromCodePoint(0xa0)}b`, "tab\tsep", `x${String.fromCodePoint(0x2028)}y`]) {
  out(`eligible ${JSON.stringify(query ?? null)}`, S.isMemoryRecallQueryEligible(query));
}
const selectorState = I.createMemoryRecallState();
out("request_without_manifest", S.buildMemorySelectorRequest({ query: "find x", state: selectorState }));
selectorState.manifest = manifest.slice(0, 2);
out("request_with_manifest", S.buildMemorySelectorRequest({ query: "find y", state: selectorState }).messages);
selectorState.selectorMessages = [{ role: "user", content: "kept" }];
out("request_with_messages", S.buildMemorySelectorRequest({ query: "find z", state: selectorState }).messages);
const filterManifest = [
  { filePath: "/r/a.md", filename: "a.md", mtimeMs: 1 },
  { filePath: "/r/b.md", filename: "b.md", mtimeMs: 2 },
  { filePath: "/r/b2.md", filename: "b.md", mtimeMs: 3 },
  ...Array.from({ length: 8 }, (_, index) => ({ filePath: `/r/n${index}.md`, filename: `n${index}.md`, mtimeMs: 4 })),
];
out("filter", S.filterMemorySelections({
  manifest: filterManifest,
  recalledPaths: new Set(["/r/n0.md"]),
  selectedFilenames: ["missing.md", "b.md", "a.md", "n0.md", "n1.md", "n2.md", "n3.md", "n4.md", "n5.md"],
}));
