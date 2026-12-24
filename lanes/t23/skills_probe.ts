// Lane t23 run 13: the ORIGINAL's bootstrap/src/app/visualize-skill-gate.ts, app/bundled-skills.ts
// and skills.ts. All skills are the probe's own; nothing comes from the original's directories.
// One JSON object per line:
//   kind "gate": { roots, include, value }: filterVisualizeSkillRoots.
//   kind "missing": { case, files, value }: findMissingBundledSkillPackPaths.
//   kind "pack": { case, steps: [ { files, links, modes, assets, bases, result | error, logs, tree,
//     gone } ] }: resolveBundledSkillRoots, the storage is SCRATCH/store.
//     files: path -> text or [text, mode]; mode 0644 when none is given. modes: set after the files
//     and set back to 0755 after the step. assets: key -> text of a packaged program (null = not
//     packaged). bases: [argv[1], __dirname, working directory], a missing one is null.
//     tree: what stands below store after the step and differs from the step before: null for a
//     directory, else [mode, text]; gone: what is not there any more.
//     THE TEXT for an asset that is missing is the probe's own (a packaged node has another).
//   kind "skills": { case, files, options, steps: [ { op, input, value | error } ], logs }: skills.ts;
//     op: list | inspect (input: the name). Files and options as in custom_commands_probe.ts.
// SCRATCH = the case's directory, STAMP = the process id and the time in a temporary name.
// The record is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/skills_probe.ts
import { createHash } from "node:crypto";
import fs from "node:fs";
import { dirname, join } from "node:path";
type Json = any;
const changed: string[] = [];
Bun.plugin({
  name: "directories of the case, sorted names, no author link",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
    // bun's homedir() keeps the home the process was started with.
    build.onLoad({ filter: /adapters\/dist\/config\/file-config\.adapter\.js$/ }, async ({ path }) => {
      changed.push("home");
      return { contents: (await Bun.file(path).text()).replaceAll("homedir()", "process.env.HOME"), loader: "js" };
    });
    build.onLoad({ filter: /(src\/app\/(bundled-plugins|bundled-skills|official-plugin-definitions)\.ts|adapters\/dist\/(plugins|skills|commands)\/[^/]+\.js)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replaceAll('from "node:fs/promises"', `from "${import.meta.dir}/sorted_fs_promises.ts"`)
        .replaceAll("homedir()", "process.env.HOME")
        .replace('typeof __dirname === "string" ? __dirname : undefined', "(globalThis as any).PROBE_RUNTIME_DIR")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1");
      if (contents !== source) changed.push(path.split("/").slice(-2).join("/"));
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const { filterVisualizeSkillRoots } = await import(`${SRC}/app/visualize-skill-gate.ts`);
const { resolveBundledSkillRoots, findMissingBundledSkillPackPaths, BUNDLED_SKILL_PACK_REQUIRED_PATHS } = await import(`${SRC}/app/bundled-skills.ts`);
const { OFFICIAL_PLUGIN_DEFINITIONS } = await import(`${SRC}/app/official-plugin-definitions.ts`);
const skills = await import(`${SRC}/skills.ts`);
for (const name of ["home", "app/bundled-plugins.ts", "app/bundled-skills.ts", "app/official-plugin-definitions.ts", "skills/roots.js", "skills/scan.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/skills-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const builtin = process.getBuiltinModule;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replaceAll(/\.tmp-\d+-\d+/g, ".tmp-STAMP").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR").replace(/\.zcodium(?=[/\\"])/g, "DATAROOT");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const json = (value: unknown) => JSON.stringify(value);

// The gate.
const VISUALIZE = "visualize@zcode-plugins-official";
const gateRoot = (path: string, pluginId?: string) => ({ path, priority: 1, scope: "user", source: "plugin", ...(pluginId === undefined ? {} : { pluginId }) });
const gateRoots = [gateRoot("/a", VISUALIZE), gateRoot("/b"), gateRoot("/c", "visualize@other"), gateRoot("/d", "visualize"), gateRoot("/e", VISUALIZE.toUpperCase()), gateRoot("/a", VISUALIZE), gateRoot("/visualize", "x@zcode-plugins-official")];
for (const include of [null, false, true]) say({ kind: "gate", roots: gateRoots, include, value: filterVisualizeSkillRoots(gateRoots, include ?? undefined) });
say({ kind: "gate", roots: [], include: null, value: filterVisualizeSkillRoots([]) });

// The pack.
type Files = Record<string, string | [string, number]>;
type Step = { files?: Files; links?: Record<string, string>; modes?: Record<string, number>; assets?: Record<string, string> | null; bases?: [string | null, string | null, string] };
const REQUIRED: string[] = [...BUNDLED_SKILL_PACK_REQUIRED_PATHS];
const [SKILL, PATTERNS, EXAMPLES] = REQUIRED as [string, string, string];
const texts = (more: Record<string, string> = {}): Record<string, string> => ({ [SKILL]: "---\nname: own\ndescription: d\n---\nbody", [PATTERNS]: "patterns", [EXAMPLES]: "examples", ...more });
const under = (directory: string, files: Files): Files => Object.fromEntries(Object.entries(files).map(([path, file]) => [`${directory}/${path}`, file]));
const sha = (text: string) => createHash("sha256").update(text).digest("hex");
const PREFIX = "zcode-bundled-skills/";
const packaged = (files: Record<string, string>, more: Json = {}, change: (file: Json) => Json = (file) => file): Record<string, string> => ({
  [`${PREFIX}manifest.json`]: json({ files: Object.entries(files).map(([path, text]) => change({ path, sha256: sha(text) })), hash: "h1", version: 1, ...more }),
  ...Object.fromEntries(Object.entries(files).map(([path, text]) => [`${PREFIX}${path}`, text])),
});
const raw = (manifest: string): Record<string, string> => ({ ...packaged(texts()), [`${PREFIX}manifest.json`]: manifest });
const without = (files: Record<string, string>, ...paths: string[]) => Object.fromEntries(Object.entries(files).filter(([path]) => !paths.includes(path)));
const MARKER = ".zcode-bundled-skills-seed.json";
const S = "store/bundled-skills";
const seeded = (name: string, hash: Json = name, files: Files = texts()) => under(`${S}/${name}`, { ...files, [MARKER]: json({ hash, version: 1 }) });
const E = "d/e/entry";
const FALLBACK = under(`${E}/packages/bundled-skills`, texts());
const wrong = (file: Json) => (file.path === PATTERNS ? { ...file, sha256: "0" } : file);
const DEGRADED = packaged(texts(), {}, wrong);
const packs: Record<string, Step[]> = {
  "nothing": [{}],
  "below-entry": [{ files: under(`${E}/packages/bundled-skills`, texts()) }],
  "beside-entry": [{ files: under("d/e/bundled-skills", texts()) }],
  "above-entry": [{ files: under("d/bundled-skills", texts()) }],
  "far-above-entry": [{ files: under("bundled-skills", texts()) }],
  "all-places": [{ files: { ...under("bundled-skills", texts()), ...under("d/bundled-skills", texts()), ...under("d/e/bundled-skills", texts()), ...FALLBACK } }],
  "runtime-directory": [{ files: under("d/e/run/packages/bundled-skills", texts()) }],
  "working-directory": [{ files: under("d/e/work/packages/bundled-skills", texts()) }],
  "entry-first": [{ files: { ...FALLBACK, ...under("d/e/run/packages/bundled-skills", texts()), ...under("d/e/work/packages/bundled-skills", texts()) } }],
  "incomplete-then-next": [{ files: { ...under(`${E}/packages/bundled-skills`, without(texts(), EXAMPLES)), ...under("d/bundled-skills", texts()) } }],
  "incomplete": [{ files: under(`${E}/packages/bundled-skills`, without(texts(), SKILL)) }],
  "no-entry": [{ bases: [null, null, "d/e/work"], files: { ...FALLBACK, ...under("d/e/bundled-skills", texts()) } }],
  "linked-pack": [{ files: under("real", texts()), links: { [`${E}/packages/bundled-skills`]: "SCRATCH/real" } }],
  "sea": [{ assets: packaged(texts()) }, { assets: packaged(texts()) }, { assets: packaged(texts({ "skills/x/more.md": "more" }), { hash: "h2" }) }, { assets: null }],
  "sea-before-directories": [{ files: FALLBACK, assets: packaged(texts()) }],
  "sea-modes": [{ assets: packaged(texts({ "skills/x/run.sh": "run", "skills/x/zero": "" }), {}, (file) => (file.path.endsWith(".sh") ? { ...file, mode: 0o755 } : file.path === SKILL ? { ...file, mode: 0o600 } : file)) }],
  "sea-extra-members": [{ assets: packaged(texts(), { more: 1 }, (file) => ({ ...file, more: 1 })) }],
  "sea-no-files": [{ assets: packaged({}) }, { assets: packaged({}) }],
  "sea-lacks-required": [{ assets: packaged(without(texts(), EXAMPLES)) }, { assets: packaged(without(texts(), EXAMPLES)) }],
  "sea-wrong-hash": [{ assets: DEGRADED }],
  "sea-wrong-hash-directories": [{ files: FALLBACK, assets: DEGRADED }],
  "sea-wrong-hash-older": [{ files: { ...FALLBACK, ...seeded("h0"), ...seeded("a0") }, assets: DEGRADED }],
  "sea-older-unusable": [{
    files: { ...seeded("a.tmp-1-2"), ...seeded("b", "b", without(texts(), PATTERNS)), ...seeded("c", 7), ...under(`${S}/d`, texts()), ...under(`${S}/e`, { ...texts(), [MARKER]: "{" }), ...under(`${S}/f`, { ...texts(), [MARKER]: "null" }), [`${S}/g`]: "a file" },
    assets: DEGRADED,
  }],
  "sea-older-other-name": [{ files: { ...seeded("a.tmp-1-2"), ...seeded("z", "another") }, assets: DEGRADED }],
  "sea-older-linked": [{ files: under("real", { ...texts(), [MARKER]: json({ hash: "l" }) }), links: { [`${S}/l`]: "SCRATCH/real" }, assets: DEGRADED }],
  "sea-asset-missing": [{ assets: without(packaged(texts()), `${PREFIX}${PATTERNS}`) }],
  "sea-target-incomplete": [{ files: seeded("h1", "h1", without(texts(), PATTERNS)), assets: packaged(texts()) }],
  "sea-target-incomplete-older": [{ files: { ...seeded("h1", "h1", without(texts(), PATTERNS)), ...seeded("h0") }, assets: packaged(texts()) }],
  "sea-target-other-marker": [{ files: seeded("h1", "h0"), assets: packaged(texts()) }],
  "sea-target-empty": [{ files: { [`${S}/x`]: "x" }, assets: packaged(texts(), { hash: "x" }) }],
  "sea-target-linked": [{ files: under("real", { ...texts(), [MARKER]: json({ hash: "h1" }) }), links: { [`${S}/h1`]: "SCRATCH/real" }, assets: packaged(texts()) }],
  "sea-store-is-file": [{ files: { [S]: "a file" }, assets: packaged(texts()) }],
  "sea-store-read-only": [{ files: { ...FALLBACK, ...seeded("h0") }, modes: { [S]: 0o555 }, assets: packaged(texts()) }],
  "sea-file-below-file": [{ assets: packaged(texts({ "a": "x", "a/b": "y" })) }],
  "sea-directory-as-file": [{ assets: packaged(texts({ "a/b": "y", "a": "x" })) }],
  "sea-path-forms": [{ assets: packaged(texts({ "//x/./y": "1", "x/../z": "2", "../h1-beside": "3" })) }],
  "sea-hash-forms": [{ assets: packaged(texts(), { hash: "a/b" }) }, { assets: packaged(texts(), { hash: "" }) }, { assets: packaged(texts(), { hash: "../up" }) }],
  "sea-no-manifest": [{ files: FALLBACK, assets: without(packaged(texts()), `${PREFIX}manifest.json`) }],
  "sea-manifest-version": [{ assets: packaged(texts(), { version: 2 }) }, { assets: packaged(texts(), { version: "1" }) }, { assets: raw('{"version":1.0,"hash":"h1","files":[]}') }],
  "sea-manifest-forms": [
    { assets: packaged(texts(), { hash: 1 }) }, { assets: packaged(texts(), { files: {} }) }, { assets: raw("null") }, { assets: raw("[]") }, { assets: raw("{") }, { assets: raw("7") }, { assets: raw("") },
  ],
  "sea-file-without-sum": [{ assets: packaged(texts(), {}, ({ path }) => ({ path })) }],
  "sea-non-ascii": [{ assets: packaged(texts({ "skills/x/\u00e9.md": "gr\u00fc\u00df" })) }],
};
const dump = (directory: string, prefix = "", tree: Record<string, Json> = {}) => {
  if (!fs.existsSync(directory)) return tree;
  for (const entry of fs.readdirSync(directory, { withFileTypes: true }).sort((a, b) => Buffer.compare(Buffer.from(a.name), Buffer.from(b.name)))) {
    const path = join(directory, entry.name), name = prefix + entry.name;
    if (entry.isDirectory()) { tree[name] = null; dump(path, `${name}/`, tree); }
    else if (entry.isSymbolicLink()) tree[name] = "a link";
    else tree[name] = [fs.statSync(path).mode & 0o777, fs.readFileSync(path, "utf8")];
  }
  return tree;
};
for (const [name, steps] of Object.entries(packs)) {
  const root = join(SCRATCH, "pack", name);
  place = root;
  const real = (text: string) => text.replaceAll("SCRATCH", root);
  const at = (path: string) => { const full = join(root, path); fs.mkdirSync(dirname(full), { recursive: true }); return full; };
  for (const directory of [E, "d/e/run", "d/e/work"]) fs.mkdirSync(join(root, directory), { recursive: true });
  const rows: Json[] = [];
  for (const step of steps) {
    const { files = {}, links = {}, modes = {}, assets = null, bases = [`SCRATCH/${E}/main.js`, "SCRATCH/d/e/run", "d/e/work"] } = step;
    for (const [path, file] of Object.entries(files)) {
      const [text, mode] = typeof file === "string" ? [file, 0o644] : file;
      fs.writeFileSync(at(path), text);
      fs.chmodSync(at(path), mode);
    }
    for (const [path, target] of Object.entries(links)) fs.symlinkSync(real(target), at(path));
    for (const [path, mode] of Object.entries(modes)) fs.chmodSync(join(root, path), mode);
    const before = dump(join(root, "store"));
    const logs: Json[] = [];
    const logger = { warn: (message: string, context: Json) => logs.push([message, context]) };
    process.chdir(join(root, bases[2]));
    process.argv[1] = (bases[0] === null ? undefined : real(bases[0])) as string;
    (globalThis as any).PROBE_RUNTIME_DIR = bases[1] === null ? undefined : real(bases[1]);
    if (assets) {
      const asset = (key: string) => {
        const text = assets[key];
        if (text === undefined) throw new Error(`Bundled skill asset is missing: ${key}`);
        return text;
      };
      const sea = { isSea: () => true, getAsset: asset, getRawAsset: (key: string) => new Uint8Array(Buffer.from(asset(key))).buffer };
      process.getBuiltinModule = ((id: string) => (id === "node:sea" ? sea : builtin.call(process, id))) as Json;
    }
    const row: Json = { files, links, modes, assets, bases };
    try { row.result = resolveBundledSkillRoots({ cliStorageRoot: join(root, "store"), logger }); }
    catch (error: Json) { row.error = String(error?.message); }
    process.getBuiltinModule = builtin;
    process.argv[1] = ARGV1;
    process.chdir(HERE);
    for (const path of Object.keys(modes)) fs.chmodSync(join(root, path), 0o755);
    const after = dump(join(root, "store"));
    row.logs = logs;
    row.tree = Object.fromEntries(Object.entries(after).filter(([path, entry]) => !(path in before) || json(before[path]) !== json(entry)));
    row.gone = Object.keys(before).filter((path) => !(path in after));
    rows.push(row);
  }
  say({ kind: "pack", case: name, steps: rows });
}
(globalThis as any).PROBE_RUNTIME_DIR = undefined;
for (const [name, files] of Object.entries({ "all": texts(), "none": {}, "two": without(texts(), SKILL), "directories": { [`${SKILL}/x`]: "x", [PATTERNS]: "" } } as Record<string, Record<string, string>>)) {
  place = join(SCRATCH, "missing", name);
  for (const [path, text] of Object.entries(files)) { fs.mkdirSync(dirname(join(place, path)), { recursive: true }); fs.writeFileSync(join(place, path), text); }
  say({ kind: "missing", case: name, files, value: findMissingBundledSkillPackPaths(place) });
}

// The skills of a workspace.
type Texts = Record<string, string>;
const U = "user/config.json", WORK = "work/PROJECTDIR/skills", HOME = "home/DATAROOT/skills";
const skill = (name: string, more = "", body = `body of ${name}`) => `---\nname: ${name}\ndescription: about ${name}\n${more}---\n${body}\n`;
const PLUGIN: Texts = { "p/.zcode-plugin/plugin.json": json({ name: "plug", version: "1.0.0" }), "p/skills/do/SKILL.md": skill("do", "", "in ${ZCODE_PLUGIN_ROOT}"), "p/skills/one/SKILL.md": skill("one", "", "the plugin's") };
const TREE: Texts = {
  ...PLUGIN, [U]: json({ plugins: { dirs: ["SCRATCH/p"] } }),
  [`${WORK}/one/SKILL.md`]: skill("one", "when_to_use: at times\nlicense: MIT\n", "the project's"), [`${WORK}/two/SKILL.md`]: skill("two"), [`${WORK}/deep/er/SKILL.md`]: skill("nested"),
  [`${WORK}/broken/SKILL.md`]: "---\nname: broken\nno end", [`${WORK}/nameless/SKILL.md`]: "---\ndescription: d\n---\nx", [`${WORK}/bare/SKILL.md`]: "Only a body.",
  [`${HOME}/one/SKILL.md`]: skill("one", "", "the user's"), [`${HOME}/mine/SKILL.md`]: skill("mine"), "work/.agents/skills/agent/SKILL.md": skill("agent"), "home/.agents/skills/agents/SKILL.md": skill("agents"),
  "more/given/SKILL.md": skill("given"), "home/own/homely/SKILL.md": skill("homely"),
};
const pack = (more: Texts = {}): Texts => Object.fromEntries(Object.entries({ [SKILL]: skill("dynamic-workflows"), [PATTERNS]: "p", [EXAMPLES]: "e", ...more }).map(([path, text]) => [`entry/packages/bundled-skills/${path}`, text]));
const visualize = OFFICIAL_PLUGIN_DEFINITIONS.find((definition: Json) => definition.name === "visualize");
const VISUAL: Texts = {
  "entry/packages/visualize-plugin/.zcode-plugin/plugin.json": json({ name: "visualize", version: visualize.version }),
  ...Object.fromEntries(visualize.requiredSeedPaths.map((path: string) => [`entry/packages/visualize-plugin/${path}`, path.endsWith("SKILL.md") ? skill("visualize") : "x"])),
  [U]: json({ storage: { dir: "SCRATCH/store" } }),
};
const inspect = (...names: string[]): [string, string?][] => names.map((name) => ["inspect", name]);
const cases: Record<string, { files?: Texts; options?: Json; steps: [string, string?][] }> = {
  "tree": { files: TREE, steps: [["list"], ...inspect("one", "two", "nested", "do", "plug:do", "plug:one", "mine", "agent", "ONE", "/one", " one", "", "none", "broken", "dynamic-workflows")] },
  "bundled": { files: { ...TREE, ...pack({ "skills/other/SKILL.md": skill("other"), "skills/one/SKILL.md": skill("one", "", "bundled") }) }, steps: [["list"], ...inspect("dynamic-workflows", "other", "one")] },
  "bundled-overridden": { files: { ...TREE, ...pack(), [`${WORK}/dynamic-workflows/SKILL.md`]: skill("dynamic-workflows", "", "the project's") }, steps: [["list"], ...inspect("dynamic-workflows")] },
  "feature-off": { files: { ...TREE, [U]: json({ features: { skill: false } }) }, steps: [["list"], ...inspect("one", "none")] },
  "skills-off": { files: { ...TREE, [U]: json({ skills: { enabled: false } }) }, steps: [["list"], ...inspect("one")] },
  "skills-on": { files: { ...TREE, [U]: json({ features: { skill: true }, skills: { enabled: true } }) }, steps: [["list"]] },
  "project-off": { files: { ...TREE, "own.json": json({ skills: { enabled: false } }) }, options: { projectConfigPath: "SCRATCH/own.json" }, steps: [["list"], ...inspect("one")] },
  "roots": { files: { ...TREE, [U]: json({ skills: { roots: ["SCRATCH/more", "../more", "~/own", "none"] } }) }, steps: [["list"], ...inspect("given", "homely")] },
  "disabled": { files: { ...TREE, [U]: json({ plugins: { dirs: ["SCRATCH/p"] }, skill: { [`SCRATCH/${WORK}/one/SKILL.md`]: { enable: false }, [`SCRATCH/${HOME}/mine/SKILL.md`]: { enable: true }, "SCRATCH/p/skills/do/SKILL.md": { enable: false } }, skills: { [`SCRATCH/${WORK}/two/SKILL.md`]: { enable: false } } }) }, steps: [["list"], ...inspect("one", "two", "do", "mine")] },
  "no-user-config": { files: TREE, options: { skipUserConfig: true }, steps: [["list"]] },
  "visualize": { files: VISUAL, steps: [["list"], ...inspect("visualize")] },
  "visualize-included": { files: VISUAL, options: { includeVisualize: true }, steps: [["list"], ...inspect("visualize", "visualize:visualize")] },
  "visualize-own": { files: { ...VISUAL, [`${WORK}/visualize/SKILL.md`]: skill("visualize", "", "the project's") }, options: { includeVisualize: false }, steps: [["list"], ...inspect("visualize")] },
  "below-git": { files: { ...TREE, "work/.git/HEAD": "x", "work/sub/readme": "x" }, options: { workingDirectory: "work/sub" }, steps: [["list"]] },
  "here": { files: TREE, options: { workingDirectory: null }, steps: [["list"]] },
  "nothing": { steps: [["list"], ...inspect("one")] },
};
let count = 0;
for (const [name, { files = {}, options = {}, steps }] of Object.entries(cases)) {
  place = join(SCRATCH, "skills", name);
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode").replaceAll("DATAROOT", ".zcodium");
  for (const path of ["entry/main.js", "work/readme", "temporary/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  process.env.HOME = join(place, "home");
  const live: Json = { userConfigPath: `SCRATCH/${U}`, workingDirectory: "SCRATCH/work", env: {}, ...options };
  for (const key of Object.keys(live)) if (live[key] === null) delete live[key];
  const logs: Json[] = [];
  const log = (level: string) => (message: string, context: Json) => logs.push([level, message, context ?? null]);
  const logger: Json = { debug: () => {}, info: () => {}, warn: log("warn"), error: log("error") };
  logger.child = () => logger;
  const rows: Json[] = [];
  for (const [op, input = null] of steps) {
    count += 1;
    const row: Json = { op, input };
    const given = { ...JSON.parse(real(json(live))), logger };
    try { row.value = op === "list" ? await skills.listZCodeSkills(given) : await skills.inspectZCodeSkill({ ...given, name: input }); } catch (error: Json) { row.error = String(error?.message); }
    rows.push(row);
  }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  say({ kind: "skills", case: name, files, options, steps: rows, logs });
}
fs.writeFileSync(`${HERE}/lanes/t23/skills_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${Object.values(packs).flat().length} pack steps, ${count} skill steps, ${LOG.join("\n").length} characters`);
process.exit(0);
