// Lane t23 run 10: the ORIGINAL's adapters/src/plugins/index.ts (NodePluginAdapter) over small
// trees. One JSON object per line:
//   { case, files, dirs, links, request, optionStorageRoot, aborted, result | error, written }
// files: path below the case's directory -> text; dirs: empty directories; links: path -> target.
// request: what discoverPluginsSync gets (officialPluginsEnabledByDefault as a list, a Set for
// the original). written: the tree below store/data after the run (null = directory).
// SCRATCH stands for the case's directory, which is also the working directory of the run.
// node sorts the names of a directory, bun does not: the original's files get sorted_fs.ts.
// Run: ./x js lanes/t23/plugin_loader_probe.ts  (writes lanes/t23/plugin_loader_probe.out)
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
let sortedFiles = 0;
Bun.plugin({
  name: "sorted directories",
  setup(build) {
    build.onLoad({ filter: /adapters\/src\/(plugins|skills)\/[^/]+\.ts$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source.replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`);
      if (contents !== source) sortedFiles += 1;
      return { contents, loader: "ts" };
    });
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/adapters/src/plugins";
const { createNodePluginAdapter } = await import(`${SRC}/index.ts`);
if (sortedFiles < 3) throw new Error(`only ${sortedFiles} files read directories in order`);
// The probe deletes nothing: raise RUN to record again.
const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/plugin-loader-${RUN}`;
const HERE = process.cwd();
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);

const json = (value: unknown) => JSON.stringify(value);
const M = ".zcode-plugin/plugin.json";
/** The files of a plugin `name` in `dir`: its manifest and `more`. */
const plugin = (dir: string, name: string, manifest: Json = {}, more: Record<string, string> = {}) => ({
  [`${dir}/${M}`]: json({ name, version: "1.0.0", ...manifest }),
  ...Object.fromEntries(Object.entries(more).map(([path, text]) => [`${dir}/${path}`, text])),
});
const skill = (name: string) => `---\nname: ${name}\ndescription: about ${name}\n---\nbody\n`;
const installed = (...records: Json[]) => ({ "store/installed_plugins.json": json({ version: 2, plugins: records }) });
const record = (name: string, marketplace: string, more: Json = {}) => ({
  id: `${name}@${marketplace}`, name, marketplace, version: "1.0.0", installPath: `SCRATCH/installed/${marketplace}/${name}`, installedAt: "2026-01-01T00:00:00.000Z", scope: "user", ...more,
});
const bundled = (...plugins: Json[]) => ({ "store/marketplaces/zcode-plugins-official/bundled-marketplace.json": json({ version: 1, manifest: { name: "zcode-plugins-official", plugins } }) });
const CACHE = "store/cache/zcode-plugins-official";
type Case = { files?: Record<string, string>; dirs?: string[]; links?: Record<string, string>; config?: Json; request?: Json; optionStorageRoot?: string; aborted?: boolean };
/** One plugin `demo` in `p`, taken in through `dirs`, so enabled. */
const one = (manifest: Json, more: Record<string, string> = {}, rest: Case = {}): Case => ({ ...rest, files: { ...plugin("p", "demo", manifest, more), ...(rest.files ?? {}) }, config: { dirs: ["SCRATCH/p"], ...(rest.config ?? {}) } });
const hooks = (events: Json, more: Record<string, string> = {}) => one({ hooks: events }, more);
const run = (command: string, more: Json = {}) => ({ type: "command", command, ...more });

const cases: Record<string, Case> = {
  // A. Finding.
  "find-off": { files: plugin("p", "demo"), config: { enabled: false, dirs: ["SCRATCH/p"] } },
  "find-nothing": {},
  "find-dirs": { files: { ...plugin("p", "one"), ...plugin("q", "two") }, config: { dirs: ["SCRATCH/p", "q", "./q/../q", "missing", "SCRATCH/file"] }, },
  "find-no-manifest": { files: { "p/readme": "x", "q/plugin.json": json({ name: "q" }) }, dirs: [`r/${M}`], config: { dirs: ["p", "q", "r"] } },
  "find-places": {
    files: {
      [`a/${M}`]: json({ name: "from-zcode" }), "a/.claude-plugin/plugin.json": json({ name: "from-claude" }), "a/.codex-plugin/plugin.json": json({ name: "from-codex" }),
      "b/.claude-plugin/plugin.json": json({ name: "from-claude" }), "b/.codex-plugin/plugin.json": json({ name: "from-codex" }), "c/.codex-plugin/plugin.json": json({ name: "from-codex" }),
    },
    dirs: [`c/${M}`], config: { dirs: ["a", "b", "c"] },
  },
  "find-bad-manifests": {
    files: {
      [`a/${M}`]: "{ nope", [`b/${M}`]: "[1]", [`c/${M}`]: "null", [`d/${M}`]: "", [`e/${M}`]: json({}), [`f/${M}`]: json({ name: 5 }), [`g/${M}`]: json({ name: "Upper" }), [`h/${M}`]: json({ name: "-x" }),
      [`i/${M}`]: json({ name: "x".repeat(129) }), [`j/${M}`]: json({ name: "x".repeat(128) }), [`k/${M}`]: json({ name: "a b" }), [`l/${M}`]: "\ufeff{}", [`m/${M}`]: json({ name: " trimmed.name_1 ", version: 5 }), [`n/${M}`]: json({ name: "empty-version", version: "" }),
      [`o/${M}`]: json({ name: "../up" }), [`p/${M}`]: json({ name: "\ufeffmarked\u00a0" }),
    },
    config: { dirs: [..."abcdefghijklmnop"] },
  },
  "find-duplicate": { files: { ...plugin("p", "same", { version: "1.0.0", channels: [] }), ...plugin("q", "same", { version: "2.0.0", channels: [] }), ...plugin("r", "next") }, config: { dirs: ["p", "q", "r"] } },
  "find-order": {
    files: { ...plugin("inline", "all"), ...plugin("root", "all"), ...plugin(`${CACHE}/zz/1.0.0`, "zz"), ...plugin(`${CACHE}/aa/2.0.0`, "aa", { version: "2.0.0" }), ...plugin(`${CACHE}/aa/10.0.0`, "aa", { version: "10.0.0" }), ...plugin("installed/m/all", "all"), ...installed(record("all", "m")), [`${CACHE}/file`]: "x", [`${CACHE}/aa/file`]: "x" },
    links: { [`${CACHE}/ab`]: "aa" }, config: { dirs: ["inline"] }, request: { officialPluginRoots: ["root", "SCRATCH/none"] },
  },
  "find-bundled": {
    files: { ...plugin(`${CACHE}/aa/1.0.0`, "aa"), ...plugin(`${CACHE}/aa/2.0.0`, "aa", { version: "2.0.0" }), ...plugin(`${CACHE}/bb/1.0.0`, "bb"), ...bundled({ name: "aa", cachePath: `SCRATCH/${CACHE}/aa/1.0.0` }, { name: "gone", cachePath: `SCRATCH/${CACHE}/gone/1.0.0` }, { name: "bb", cachePath: "SCRATCH/elsewhere" }, { name: "bb" }) },
  },
  "find-bundled-empty": { files: { ...plugin(`${CACHE}/aa/1.0.0`, "aa"), ...bundled() } },
  "find-cache-file": { files: { [CACHE]: "a file" } },
  "find-installed": {
    files: { ...plugin("installed/m/here", "here"), ...plugin("installed/m/renamed", "other-name"), ...plugin("store/cache/m/by-place/1.0.0", "by-place"), ...installed(record("here", "m"), record("gone", "m"), record("renamed", "m"), record("by-place", "m", { installPath: "" })) },
  },
  "find-installed-broken": { dirs: ["store/installed_plugins.json"] },
  "find-suppressed": {
    files: { ...plugin(`${CACHE}/aa/1.0.0`, "aa"), ...plugin("root", "bb"), ...plugin("p", "aa"), ...plugin("installed/m/aa", "aa"), ...installed(record("aa", "m"), record("aa", "zcode-plugins-official", { installPath: "SCRATCH/installed/m/aa" })) },
    config: { dirs: ["p"], suppressedBuiltins: ["aa@zcode-plugins-official", "bb@zcode-plugins-official", "aa@inline", "aa@m"] }, request: { officialPluginRoots: ["root"] },
  },
  "find-unsupported": { files: { ...plugin("p", "demo", { settings: { a: 1 }, outputStyles: null, channels: [], lspServers: "x", agents: "a" }) }, config: { dirs: ["p"], enabledPlugins: { "demo@inline": false } } },
  // B. Enabled, metadata, priorities.
  "on-defaults": {
    files: { ...plugin("p", "in"), ...plugin("root", "off"), ...plugin("root2", "on"), ...plugin("installed/m/inst", "inst"), ...plugin("installed/m/inst2", "inst2"), ...installed(record("inst", "m"), record("inst2", "m")) },
    config: { dirs: ["p"] }, request: { officialPluginRoots: ["root", "root2"], officialPluginsEnabledByDefault: ["on@zcode-plugins-official", "inst2@m", "nobody"] },
  },
  "on-entries": {
    files: { ...plugin("p", "in"), ...plugin("root", "off"), ...plugin("root2", "on"), ...plugin("installed/m/inst", "inst"), ...installed(record("inst", "m")) },
    config: { dirs: ["p"], enabledPlugins: { "in@inline": false, "off@zcode-plugins-official": true, "on@zcode-plugins-official": false, "inst@m": true } }, request: { officialPluginRoots: ["root", "root2"], officialPluginsEnabledByDefault: ["on@zcode-plugins-official"] },
  },
  "on-priorities": {
    files: {
      ...plugin("a", "a", {}, { "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" }), ...plugin("b", "b", {}, { "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" }), ...plugin("bad", "BAD"), ...plugin("again", "a"),
      ...plugin("root", "c", { commands: { gen: { content: "g" } } }, { "skills/s/SKILL.md": skill("s"), "skills/t/SKILL.md": skill("t"), "commands/c.md": "c" }), ...plugin("installed/m/d", "d", {}, { "skills/s/SKILL.md": skill("s"), "commands/c.md": "c" }), ...installed(record("d", "m")),
    },
    config: { dirs: ["a", "b", "bad", "again"], enabledPlugins: { "b@inline": false, "c@zcode-plugins-official": true, "d@m": true } }, request: { officialPluginRoots: ["root"] },
  },
  "on-metadata": {
    files: {
      ...plugin("a", "a", { description: "the a", author: "Some One <one@example.test> (http://one.test)", homepage: "http://a.test", userConfig: { key: { type: "string", title: "K", description: "d", default: "x", required: true, sensitive: false }, n: { type: "number", default: 3 } } }),
      ...plugin("b", "b", { author: { name: " B ", url: "http://b.test", email: "b@b.test" }, homepage: "   " }), ...plugin("c", "c", { author: { url: "http://c.test" }, homepage: 5 }), ...plugin("d", "d", { author: 5, homepage: " http://d.test " }), ...plugin("e", "e", { author: { name: "E" }, userConfig: {} }),
    },
    config: { dirs: [..."abcde"], enabledPlugins: { "b@inline": false }, options: { "a@inline": { key: "v", n: 1.5, flag: true }, "b@inline": { off: "yes" }, "zz@inline": { x: 1 } } },
  },
  "on-components": {
    files: plugin("p", "demo", { mcpServers: { s: { command: "x" } }, hooks: { Stop: [{ hooks: [run("h")] }] } }, { "skills/x/SKILL.md": skill("ex"), "commands/b.md": skill("bee"), "commands/a.md": "plain", "agents/h.md": skill("help") }),
    config: { dirs: ["p"], enabledPlugins: { "demo@inline": false } },
  },
  "on-data-id": { files: { ...plugin("installed/x/demo", "demo"), ...installed(record("demo", "my market/\u00e9\ud801\udc00", { installPath: "SCRATCH/installed/x/demo" })) }, config: { enabledPlugins: { "demo@my market/\u00e9\ud801\udc00": true } } },
  "on-data-blocked": one({}, {}, { files: { "store/data": "a file" } }),
  "on-empty-root": { files: plugin("p", "demo"), config: { dirs: ["p"] }, request: { storageRoot: "" }, optionStorageRoot: "SCRATCH/other" },
  "on-other-root": { files: plugin("p", "demo"), config: { dirs: ["p"] }, optionStorageRoot: "SCRATCH/other" },
  // C. Hooks.
  "hooks-manifest": hooks({ Stop: [{ hooks: [run("a")] }, { matcher: "Bash", hooks: [run("b"), run("c")] }], SessionStart: [{ matcher: "", hooks: [run("d")] }] }),
  "hooks-file": one({}, { "hooks/hooks.json": json({ description: "x", hooks: { PreToolUse: [{ matcher: "Write|Edit", hooks: [run("a")] }] } }) }),
  "hooks-members": hooks({
    PostToolUse: [{ hooks: [
      run("all", { async: true, shell: "/bin/zsh", timeout: 7, timeoutMs: 1500, statusMessage: "wait", enabled: false }), run("shell-flag", { shell: true, async: false }), run("status", { statusMessage: "" }),
      { type: "process", command: "node", args: ["x.js", ""], timeoutMs: 20, statusMessage: "s", enabled: true }, { type: "process", command: "bare" }, { type: "process", command: "none", args: [] },
    ] }],
  }),
  "hooks-timeout-fraction": hooks({ Stop: [{ hooks: [run("a", { timeout: 1.5 })] }] }),
  "hooks-forged": hooks({ Stop: [{ extra: 1, hooks: [run("a", { plugin: { id: "forged", name: "f", rootPath: "/", dataPath: "/" }, source: { kind: "user" }, other: 2 })] }] }),
  "hooks-events": hooks({ Stop: [{ hooks: [run("a")] }], Nope: [], stop: [], 7: [], 1: {}, PreToolUse: {}, PostToolUseFailure: null, PermissionRequest: [], UserPromptSubmit: "x", "": 1 }),
  "hooks-refused": hooks({
    Stop: [1, null, "x", [], {}, { hooks: [] }, { hooks: {} }, { matcher: 5, hooks: [run("a")] }, { hooks: [{}] }, { hooks: [{ type: "other", command: "x" }] }, { hooks: [{ type: "command" }] }, { hooks: [run("")] }, { hooks: [run("a", { timeout: 0 })] }, { hooks: [run("a", { timeoutMs: 1.5 })] },
      { hooks: [run("a", { timeoutMs: "5", shell: "", async: 1 }), { type: "process", command: "x", args: "y" }] }, { hooks: [run("kept")] }],
  }),
  "hooks-not-object": one({ hooks: ["a.json", 5] }, { "a.json": json({ hooks: [] }), "hooks/hooks.json": json({ Stop: [] }) }),
  "hooks-null": one({ hooks: null }),
  "hooks-merged": one({ hooks: ["more.json", { Stop: [{ hooks: [run("inline")] }], SessionStart: [{ hooks: [run("start")] }] }] }, {
    "hooks/hooks.json": json({ hooks: { Stop: [{ hooks: [run("standard")] }], PreToolUse: [] } }), "more.json": json({ hooks: { Stop: [{ matcher: "m", hooks: [run("file")] }] } }),
  }),
  "hooks-plugins": {
    files: { ...plugin("a", "a", { hooks: { Stop: [{ hooks: [run("a")] }] } }), ...plugin("b", "b", { hooks: { Stop: [{ hooks: [run("b")] }] } }), ...plugin("c", "c", { hooks: { Stop: [{ hooks: [run("c")] }], SessionStart: [{ hooks: [run("c2")] }] } }) },
    config: { dirs: [..."abc"], enabledPlugins: { "b@inline": false } },
  },
  // D. Commands and skills.
  "roots-default": one({}, { "skills/x/SKILL.md": skill("x"), "commands/c.md": "c" }),
  "roots-text": one({ skills: "more", commands: "extra" }, { "more/x/SKILL.md": skill("x"), "extra/c.md": "c" }),
  "roots-lists": one({ skills: ["./skills", "more", "more/", "skills", "../out", "/abs", 5, ""], commands: ["commands/", "nowhere", "../../out", "commands"] }, { "skills/x/SKILL.md": skill("x"), "more/y/SKILL.md": skill("y"), "commands/c.md": "c" }),
  "roots-files": one({}, { skills: "a file", commands: "a file" }),
  "roots-object-skills": one({ skills: { a: 1 }, commands: null }, { "skills/x/SKILL.md": skill("x") }),
  "skills-empty": one({ skills: ["missing", "missing", "empty", "file.txt", "file.txt/below", "solo", "../out"] }, { "file.txt": "x", "solo/SKILL.md": skill("solo") }, { dirs: ["p/empty", "p/skills"] }),
  "skills-links": one({ skills: ["linked", "holder", "inside"] }, { "inside/a/SKILL.md": skill("a") }, { files: { "out/x/SKILL.md": skill("x") }, links: { "p/linked": "../out", "p/holder/l": "../../out/x", "p/inside/b/SKILL.md": "../../../out/x/SKILL.md", "p/broken": "nowhere" } }),
  "skills-broken-link": one({ skills: "broken" }, {}, { links: { "p/broken": "nowhere" } }),
  "skills-counted-once": one({ skills: ["skills/x", "skills"] }, { "skills/x/SKILL.md": skill("x"), "skills/x/deep/SKILL.md": skill("deep"), "skills/y/SKILL.md": skill("y"), "skills/SKILLS.md": "x" }),
  "commands-object": one({
    commands: {
      plain: { content: "text\n" }, " /Slashed ": { content: "s" }, "//two": { content: "t" }, "a:b_c-d": { content: "n" }, 7: { content: "seven" }, "from-file": { source: "./docs/f.md" }, "from-file2": { source: "docs/f.md", content: "" }, "empty-source": { source: "", content: "c" }, UPPER: { content: "first" }, upper: { content: "second" },
    },
  }, { "docs/f.md": "file text\r\n" }),
  "commands-refused": one({
    commands: {
      number: 1, nothing: null, list: ["x"], neither: {}, empty: { content: "" }, both: { source: "a.md", content: "c" }, typed: { source: 5, content: 6 }, "bad name": { content: "x" }, "": { content: "x" }, "../up": { content: "x" }, [`a${"b".repeat(64)}`]: { content: "x" }, [`a${"b".repeat(63)}`]: { content: "x" },
      out: { source: "../out.md" }, dotted: { source: "./../out.md" }, absolute: { source: "/etc/none.md" }, missing: { source: "missing.md" }, directory: { source: "./docs" }, ".x": { content: "x" },
    },
  }, { "docs/f.md": "f" }, { files: { "out.md": "x" } }),
  "commands-all-refused": one({ commands: { a: 1 } }),
  "commands-empty-object": one({ commands: {} }, { "commands/c.md": "c" }),
  "commands-metadata": one({
    commands: {
      all: { content: "body", description: " the d ", argumentHint: " [x] ", model: " m1 ", allowedTools: [" Read ", 5, "", "  ", "Bash(git:*)"] }, blank: { content: "  body", description: "  ", argumentHint: "", model: 5, allowedTools: [] }, "tools-only": { content: "b", allowedTools: ["A"] }, "tools-text": { content: "b", allowedTools: "A" },
      own: { content: "---\nname: x\nmodel: old\n---\n\n\n  body\n", model: "new" }, "own-kept": { content: "---\nname: x\n---\nbody" }, crlf: { content: "---\r\nname: x\r\n---\r\nline 1\r\nline 2\r\n", description: "d" }, marked: { content: "\ufeff---\nname: x\n---\nbody", description: "d" }, "marked-plain": { content: "\ufeff  body", description: "d" },
      open: { content: "---\nname: x\nbody", description: "d" }, longer: { content: "----\nname: x\n---\nbody", description: "d" }, spaced: { content: "--- \nname: x\n --- \nbody", description: "d" }, "only-head": { content: "---\n---", description: "d" }, "one-line": { content: "---", description: "d" }, multi: { content: "b", description: "two\nlines: x" },
      nbsp: { content: "\u00a0\ufeff\u2028body", description: "\ufeff d\u00a0" }, "head-later": { content: " ---\nname: x\n---\nbody", description: "d" },
    },
  }),
  "commands-old-files": one({ commands: { a: { content: "new" } } }, {}, { files: { "store/data/demo@inline/generated-commands/a.md": "old and longer", "store/data/demo@inline/generated-commands/b.md": "stays" } }),
  "commands-blocked": one({ commands: { a: { content: "new" } } }, {}, { files: { "store/data/demo@inline/generated-commands": "a file" } }),
  "commands-name-is-directory": one({ commands: { a: { content: "new" } } }, {}, { dirs: ["store/data/demo@inline/generated-commands/a.md"] }),
  "commands-disabled": { files: plugin("p", "demo", { commands: { a: { content: "x" }, b: 1 }, skills: ["missing", "../out"] }), config: { dirs: ["p"], enabledPlugins: { "demo@inline": false } } },
  // E. Servers, panels, cancellation.
  "servers-two": {
    files: { ...plugin("a", "same", { mcpServers: { s: { command: "from-inline" }, only: { command: "o" } } }), ...plugin("installed/m/same", "same", { mcpServers: { s: { command: "from-m", args: ["${ZCODE_PLUGIN_ROOT}", "${ZCODE_PLUGIN_DATA}", "${TOKEN}", "${user_config.key}"] } } }), ...plugin("c", "off", { mcpServers: { hidden: { command: "h" }, bad: 5 } }), ...installed(record("same", "m")) },
    config: { dirs: ["a", "c"], enabledPlugins: { "same@m": true, "off@inline": false }, options: { "same@m": { key: "opt" } } }, request: { env: { TOKEN: "tok" } },
  },
  "servers-no-env": one({ mcpServers: { s: { command: "x", env: { T: "${TOKEN}" } } } }),
  "servers-official": { files: plugin("root", "off", { mcpServers: { s: { url: "http://h.test", auth: { type: "zcode_official", provider: "jwt_token" } } } }), config: { enabledPlugins: { "off@zcode-plugins-official": true } }, request: { officialPluginRoots: ["root"] } },
  "panels-off": { files: plugin("p", "demo", { mcpServers: { s: { command: "x" } }, ui: { surfaces: [{ id: "one", title: "T", server: "s", resourceUri: "ui://a", availability: "session" }, { id: "bad" }] } }), config: { dirs: ["p"], enabledPlugins: { "demo@inline": false } } },
  "panels-none": one({ ui: { surfaces: [] } }),
  "stop-candidates": { ...one({}), aborted: true },
  "stop-nothing": { aborted: true },
  "stop-off": { config: { enabled: false }, aborted: true },
  "stop-cache": { files: plugin(`${CACHE}/aa/1.0.0`, "aa"), aborted: true },
  "stop-cache-empty": { dirs: [CACHE], aborted: true },
  "stop-bundled": { files: { ...plugin(`${CACHE}/aa/1.0.0`, "aa"), ...bundled({ name: "aa", cachePath: `SCRATCH/${CACHE}/aa/1.0.0` }) }, aborted: true },
  "stop-bundled-empty": { files: bundled(), aborted: true },
};

const LOG: string[] = [];
const dump = (directory: string, prefix = "", tree: Json = {}) => {
  if (!fs.existsSync(directory)) return tree;
  if (!fs.statSync(directory).isDirectory()) return "a file";
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const name = prefix + entry.name;
    if (entry.isDirectory()) { tree[name] = null; dump(join(directory, entry.name), `${name}/`, tree); } else tree[name] = fs.readFileSync(join(directory, entry.name), "utf8");
  }
  return tree;
};
let failed = 0;
for (const [name, spec] of Object.entries(cases)) {
  const root = join(SCRATCH, name);
  const place = (value: Json) => JSON.parse(JSON.stringify(value).replaceAll("SCRATCH", root));
  const at = (path: string) => { const full = join(root, path); fs.mkdirSync(dirname(full), { recursive: true }); return full; };
  fs.mkdirSync(root, { recursive: true });
  for (const [path, text] of Object.entries(spec.files ?? {})) fs.writeFileSync(at(path), text.replaceAll("SCRATCH", root));
  for (const path of spec.dirs ?? []) fs.mkdirSync(at(path), { recursive: true });
  for (const [path, target] of Object.entries(spec.links ?? {})) fs.symlinkSync(target, at(path));
  process.chdir(root);
  const request = {
    config: { dirs: [], enabled: true, enabledPlugins: {}, extraKnownMarketplaces: {}, options: {}, suppressedBuiltins: [], ...(spec.config ?? {}) },
    storageRoot: "SCRATCH/store", workingDirectory: "SCRATCH/work", ...(spec.request ?? {}),
  };
  const optionStorageRoot = spec.optionStorageRoot ?? "SCRATCH/store";
  const row: Json = { case: name, files: spec.files ?? {}, dirs: spec.dirs ?? [], links: spec.links ?? {}, request, optionStorageRoot, aborted: spec.aborted ?? false };
  const live = place(request);
  if (live.officialPluginsEnabledByDefault) live.officialPluginsEnabledByDefault = new Set(live.officialPluginsEnabledByDefault);
  const controller = new AbortController();
  if (spec.aborted) controller.abort();
  try {
    row.result = createNodePluginAdapter({ storageRoot: place(optionStorageRoot) }).discoverPluginsSync(live, { signal: controller.signal });
  } catch (error) {
    failed += 1;
    row.error = (error as Error).message;
  }
  row.written = dump(join(root, "store/data"));
  if (spec.optionStorageRoot) row.writtenOther = dump(join(root, "other/data"));
  // The record is ASCII: every other UTF-16 unit is written as its JSON escape.
  LOG.push(JSON.stringify(row).replaceAll(root, "SCRATCH").replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
}
process.chdir(HERE);
fs.writeFileSync(`${HERE}/lanes/t23/plugin_loader_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} cases, ${failed} thrown, ${LOG.join("\n").length} characters`);
