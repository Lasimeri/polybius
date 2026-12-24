// Lane t23 run 19: what the ORIGINAL answers where the order of a directory listing can be seen.
// One JSON object per line: { site, case, files, input, out }.
//   files: [path below the case's directory, text], in the order in which they are made (never the
//   sorted order); out: the answer, with SCRATCH for the case's directory.
// bun lists a directory in the order of the file system, node sorted by the bytes of the names
// (lanes/t23/readdir_order_probe.out), so the originals read through sorted_fs_promises.ts.
// Sites: commands (adapters/commands/index), cache (shared/node/officialPluginCache), artifact
// (adapters/storage/index), retention (adapters/logging/retention), markdown
// (shared/node/subagentMarkdownMigration), rotation (adapters/model/runner-debug, through sorted_fs.ts).
// The record is ASCII. The probe deletes nothing: raise
// RUN to record again (the retention case deletes its own log files; that is what it is for).
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/listing_order_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
Bun.plugin({
  name: "names sorted as node sorts them",
  setup(build) {
    build.onLoad({ filter: /(adapters\/dist\/((commands|storage|logging)\/[^/]+|model\/runner-debug)\.js|shared\/src\/node\/(officialPluginCache|subagentMarkdownMigration)\.ts)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replaceAll('from "node:fs/promises"', `from "${import.meta.dir}/sorted_fs_promises.ts"`)
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`);
      if (contents !== source) changed.push(path.split("/").slice(-2).join("/"));
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
  },
});
const REF = "/path/to/polybius-dev/ref/ZCodium-build";
const ADAPTERS = `${REF}/apps/zcode-cli/packages/adapters/dist`;
const { createNodeCustomCommandAdapter } = await import(`${ADAPTERS}/commands/index.js`);
const { NodeToolArtifactStore } = await import(`${ADAPTERS}/storage/index.js`);
const { cleanupLogRetention } = await import(`${ADAPTERS}/logging/retention.js`);
const { scanOfficialPluginCacheRoots } = await import(`${REF}/packages/shared/src/node/officialPluginCache.ts`);
const { migrateUserSubagentMarkdown } = await import(`${REF}/packages/shared/src/node/subagentMarkdownMigration.ts`);
const { recordGenerateTextDebug } = await import(`${ADAPTERS}/model/runner-debug.js`);
for (const name of ["model/runner-debug.js", "commands/index.js","storage/index.js", "logging/retention.js", "node/officialPluginCache.ts", "node/subagentMarkdownMigration.ts"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);

const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/listing-order-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const rows: string[] = [];
const ascii = (text: string) => text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
type Files = [string, string][];
async function record(site: string, name: string, files: Files, input: Json, run: (root: string) => Promise<Json>): Promise<void> {
  const root = join(SCRATCH, `${site}-${name}`);
  for (const [path, text] of files) {
    fs.mkdirSync(dirname(join(root, path)), { recursive: true });
    fs.writeFileSync(join(root, path), text);
  }
  let out: Json;
  try { out = await run(root); } catch (error) { out = { error: (error as Error).message }; }
  rows.push(ascii(JSON.stringify({ site, case: name, files, input, out }).replaceAll(root, "SCRATCH")));
}

const command = (description: string, more = "") => `---\ndescription: ${description}\n${more}---\nbody\n`;
const commands = (name: string, files: Files) =>
  record("commands", name, files, null, async (root) => {
    const adapter = createNodeCustomCommandAdapter({});
    const outcome = await adapter.discoverCommands({
      roots: [{ path: `${root}/c`, priority: 10, scope: "project", source: "zcode" }], workingDirectory: root,
    });
    return {
      commands: outcome.commands.map((one: Json) => [one.name, one.description, one.path]),
      diagnostics: outcome.diagnostics.map((one: Json) => [one.code, one.commandName ?? null, one.path]),
      totalDiscovered: outcome.totalDiscovered,
    };
  });
await commands("one-name-three-spellings", [["c/do.md", command("lower")], ["c/DO.md", command("upper")], ["c/Do.md", command("mixed")]]);
await commands("file-and-directory", [["c/a:b.md", command("file")], ["c/a/b.md", command("nested")], ["c/A/b.md", command("nested upper")]]);
await commands("diagnostics", [
  ["c/z.md", command("z", "zeta: 1\n")], ["c/b/y.md", ""], ["c/a.md", command("a", "alpha: 1\n")], ["c/b/x.md", ""],
  ["c/B.md", command("B", "beta: 1\n")], ["c/10.md", ""], ["c/9.md", ""], ["c/_u.md", ""],
]);

const cache = (name: string, directories: string[]) =>
  record("cache", name, directories.map((path): [string, string] => [`cache/zcode-plugins-official/${path}/f`, ""]), null, (root) => scanOfficialPluginCacheRoots(root));
await cache("versions-that-compare-equal", ["p/1.0.0-rc", "p/1.0.0-RC", "p/1.0.0-Rc", "p/1.10.0", "p/1.9.0", "p/01.9.0", "p/1.09.0"]);
await cache("plugins", ["zeta/1", "Alpha/1", "beta/1", "alpha/1", "Zeta/1", "beta/2.backup", "beta/2"]);

const artifact = (name: string, id: string, files: string[]) =>
  record("artifact", name, files.map((file): [string, string] => [`artifacts/ses_1/${file}`, file]), id, async (root) => {
    const store = new NodeToolArtifactStore({ rootDir: `${root}/artifacts`, imageCacheRootDir: `${root}/i`, videoCacheRootDir: `${root}/v` });
    const stat = await store.statToolResultArtifact({ uri: `zcode-artifact://ses_1/${id}` });
    const read = await store.readToolResultArtifact({ uri: `zcode-artifact://ses_1/${id}` });
    return { stat: stat.path, read: read.path };
  });
await artifact("two-files-hold-the-id", "art_1", ["z-art_1.txt", "a-art_1.json", "B-art_1.txt"]);
await artifact("an-id-inside-another", "art_1", ["art_12.txt", "art_1.txt", "art_10.txt"]);

await record("retention", "several-old", ["2026-01-09", "2026-01-02", "2026-01-30", "2025-12-31", "2026-01-10"].map((day): [string, string] => [`log/zcode-${day}.jsonl`, ""]), null, async (root) => {
  const result = await cleanupLogRetention({ logDir: `${root}/log`, now: new Date(2026, 0, 31), retentionDays: 3 });
  return { deletedFiles: result.deletedFiles, scannedFiles: result.scannedFiles };
});

const OLD = "---\nname: helper\ndescription: test\nmodel: \"builtin:zai/glm-x\"\n---\nbody\n";
await record("markdown", "several", ["z.md", "b/y.md", "a.md", "B.md", "b/x.markdown", "10.md", "9.md"].map((path): [string, string] => [`agents/${path}`, OLD]), null, async (root) => {
  const result = await migrateUserSubagentMarkdown(`${root}/agents`);
  return { migrated: result.migrated, failures: result.failures.length };
});

// The first record of a new session removes the oldest files until two are left; all four have one
// time of change. `left`: what remains beside the new session's own file.
await record("rotation", "one-time-of-change", ["c", "A", "b", "a"].map((id): [string, string] => [`io/model-io-${id}.jsonl`, "{}\n"]), null, async (root) => {
  const time = new Date(Date.UTC(2026, 0, 1));
  for (const name of fs.readdirSync(`${root}/io`)) fs.utimesSync(`${root}/io/${name}`, time, time);
  recordGenerateTextDebug({
    attempt: 1, debugDir: `${root}/io`, isDev: false, modelIoFullRetentionEnabled: false, normalizedToolCalls: [], options: {}, recordModelIO: true,
    request: { messages: [], metadata: { sessionId: "new" } }, requestId: "r", resolved: { modelId: "m", providerId: "p" }, startedAt: 0,
  });
  const names = fs.readdirSync(`${root}/io`);
  if (!names.includes("model-io-new.jsonl")) throw new Error("the new file was not written");
  return { left: names.filter((name) => name !== "model-io-new.jsonl").sort() };
});

fs.writeFileSync("lanes/t23/listing_order_probe.out", `${rows.join("\n")}\n`);
console.log(`${rows.length} rows`);
