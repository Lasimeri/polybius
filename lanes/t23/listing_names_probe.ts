// Lane t23 run 21: the ORIGINAL's order of files whose names its own sort does not settle, or that
// only a real collation settles. One JSON object per line: { site, case, names, out }.
//   names: the files in the order in which they are made; out: the names in the order of the answer.
// bun lists a directory in the order of the file system, node sorted by the bytes of the names
// (lanes/t23/readdir_order_probe.out), so the originals read through sorted_fs_promises.ts.
// Sites: list (adapters/fs listDirectory), search (adapters/fs searchFiles "**", every file with one
//   time of change), workflow (adapters/workflow listDefinitions), profile (bootstrap/subagents
//   loadZCodeAgentProfiles, the user's directory), pdf (adapters/pdf renderPages, with a stand-in for
//   pdftoppm that writes the files; out holds [page number, name]).
// ASCII. The probe deletes nothing itself (renderPages removes its own directory): raise RUN to
// record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/listing_names_probe.ts
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
Bun.plugin({
  name: "names sorted as node sorts them",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    build.onLoad({ filter: /(adapters\/dist\/(fs|workflow|pdf)\/index\.js|bootstrap\/src\/subagents\.ts)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source.replaceAll('from "node:fs/promises"', `from "${import.meta.dir}/sorted_fs_promises.ts"`);
      if (contents !== source) changed.push(path.split("/").slice(-2).join("/"));
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createNodeFileSystemAdapter } = await import(`${PACKAGES}/adapters/dist/fs/index.js`);
const { createNodeWorkflowDefinitionStore } = await import(`${PACKAGES}/adapters/dist/workflow/index.js`);
const { createPopplerPdfDocumentAdapter } = await import(`${PACKAGES}/adapters/dist/pdf/index.js`);
const { loadZCodeAgentProfiles } = await import(`${PACKAGES}/bootstrap/src/subagents.ts`);
for (const name of ["fs/index.js", "workflow/index.js", "pdf/index.js", "src/subagents.ts"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/listing-names-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const rows: string[] = [];
const say = (row: Json) =>
  rows.push(JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const place = (name: string, files: [string, string][]) => {
  const root = join(SCRATCH, name);
  for (const [path, text] of files) {
    fs.mkdirSync(dirname(join(root, path)), { recursive: true });
    fs.writeFileSync(join(root, path), text);
    fs.utimesSync(join(root, path), 1_700_000_000, 1_700_000_000);
  }
  return root;
};

const NAMES: Record<string, string[]> = {
  // Compare equal: one letter composed and decomposed, a character without any weight.
  equal: ["caf\u00e9", "cafe\u0301", "ab", "a\u200bb", "a\u0001c", "ac"],
  punctuation: ["a-b", "a_b", "a b", "a.b", "a+b", "a(b", "a@b", "a~b", "a,b", "a=b", "ab", "a1b", "a$b", "a#b"],
  letters: ["zoo", "\u00e9lan", "elan", "Elan", "eab", "ezb", "\u00c9lan", "\u00e4", "a", "b", "\u00f1", "n", "o", "\u00df", "ss", "st"],
  scripts: ["\u4e2d", "\u0431", "z", "\u03b1", "\u0430", "\u0627", "\u3042", "\uac00", "a", "1", "\u0661"],
  case: ["B", "a", "A", "b", "Ab", "aB", "ab", "AB", "a10", "a2", "a1"],
};
const adapter = createNodeFileSystemAdapter({});
for (const [name, names] of Object.entries(NAMES)) {
  const root = place(`tree-${name}`, names.map((it) => [it, "x"]));
  const listed = await adapter.listDirectory({ path: root });
  say({ site: "list", case: name, names, out: listed.entries.map((entry: Json) => entry.name) });
  const found = await adapter.searchFiles({ path: root, pattern: "**" });
  say({ site: "search", case: name, names, out: found.files.map((path: string) => path.slice(root.length + 1)) });
  const agents = place(`profile-${name}`, names.map((it, index) => [`agents/${it}.md`, `---\nname: p${index}\ndescription: d\n---\nbody\n`]));
  const loaded = await loadZCodeAgentProfiles({ storageRoot: agents, workingDirectory: join(agents, "work") });
  say({ site: "profile", case: name, names, out: loaded.profiles.map((profile: Json) => profile.path.slice(`${agents}/agents/`.length, -3)) });
}
const ids = ["a-b", "a_b", "a.b", "ab", "A-b", "a1", "a10", "a2", "B", "b", "_z", "-z", "9"];
const definitions = place("workflow", ids.map((id) => [`${id}.json`, JSON.stringify({ id, name: id, version: "1", steps: [] })]));
{
  const read: string[] = [];
  const store = createNodeWorkflowDefinitionStore({ definitionsDir: definitions });
  const own = store.readDefinition.bind(store);
  // The order in which the definitions are read is the order of the answer; what is in them is not asked.
  store.readDefinition = async (id: string) => { read.push(id); return own(id).catch(() => null); };
  await store.listDefinitions();
  say({ site: "workflow", case: "ids", names: ids, out: read });
}
const pages = ["page-2.jpg", "page-1.jpg", "page-01.jpg", "page-001.jpg", "page-10.jpg", "page-02.JPG"];
const done = { status: "completed", exitCode: 0, stdout: { text: "" }, stderr: { text: "" } };
fs.mkdirSync(join(SCRATCH, "pdf"), { recursive: true });
const pdf = createPopplerPdfDocumentAdapter({
  tempRoot: join(SCRATCH, "pdf"),
  executionPort: { run: async ({ command }: Json) => {
    const prefix = command.args.at(-1);
    if (command.args.length > 1) for (const page of pages) fs.writeFileSync(join(dirname(prefix), page), page);
    return done;
  } } as Json,
});
const rendered = await pdf.renderPages({ filePath: "/x.pdf", firstPage: 1, lastPage: 10 });
say({ site: "pdf", case: "one-page-twice", names: pages, out: rendered.map((page: Json) => [page.pageNumber, new TextDecoder().decode(page.data)]) });
fs.writeFileSync(`${process.cwd()}/lanes/t23/listing_names_probe.out`, `${rows.join("\n")}\n`);
console.log(`${rows.length} rows, ${rows.join("\n").length} characters`);
process.exit(0);
