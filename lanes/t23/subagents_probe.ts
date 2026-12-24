// Lane t23 run 24: bootstrap/src/subagents.ts of the ORIGINAL.
// Rows { kind: "load", name, tree, additional, answer | error, logs, changed }: loadZCodeAgentProfiles
//   with storageRoot SCRATCH/home and workingDirectory SCRATCH/work. `error` is [name, message] of a
//   call that rejects; `changed` the files of the tree whose text is another one after the call.
// Rows { kind: "plugins", name, tree, plugins, reserved, overrides, templates, answer, logs }:
//   loadPluginAgentTemplates, then resolvePluginAgentProfiles. plugins: [name, enabled, root, agents];
//   `templates` = [bareName, plugin name, profile] of each template.
// tree: { files: { path: text }, dirs: [path], links: { path: target }, modes: { path: octal text } },
//   paths below SCRATCH. SCRATCH = the case's directory, PROJECTDIR = the original's name of a
//   project's directory, UUID = a random id. Each case keeps its one directory and writes it anew.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/subagents_probe.ts
import { chmodSync, existsSync, mkdirSync, readFileSync, symlinkSync, lstatSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const REPO = "/path/to/polybius-dev/Rust-Port";
const ROOT = "/path/to/polybius-dev/target/t23/probe-scratch/subagents";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
Bun.plugin({
  name: "bun has no node:sea",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const { loadZCodeAgentProfiles, loadPluginAgentTemplates, resolvePluginAgentProfiles } = await import(`${PACKAGES}/bootstrap/src/subagents.ts`);

type Tree = { files?: Record<string, string>; dirs?: string[]; links?: Record<string, string>; modes?: Record<string, string> };
const LOG: string[] = [];
const add = (place: string, row: unknown) =>
  LOG.push(
    JSON.stringify(row)
      .replaceAll(place, "SCRATCH")
      .replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR")
      .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "UUID")
      .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`),
  );
const plant = (name: string, tree: Tree) => {
  const place = join(ROOT, name);
  for (const path of Object.keys(tree.modes ?? {})) if (existsSync(join(place, path))) chmodSync(join(place, path), 0o755);
  for (const path of ["home", "work", ...(tree.dirs ?? [])]) mkdirSync(join(place, path), { recursive: true });
  for (const [path, text] of Object.entries(tree.files ?? {})) {
    mkdirSync(dirname(join(place, path)), { recursive: true });
    writeFileSync(join(place, path), text);
  }
  for (const [path, target] of Object.entries(tree.links ?? {}))
    if (!lstatSync(join(place, path), { throwIfNoEntry: false })) symlinkSync(target, join(place, path));
  for (const [path, mode] of Object.entries(tree.modes ?? {})) chmodSync(join(place, path), Number.parseInt(mode, 8));
  return place;
};
const recorder = () => {
  const logs: unknown[] = [];
  const at = (level: string) => (message: string, context: unknown) => void logs.push([level, message, context]);
  return { logs, logger: { debug: at("debug"), info: at("info"), warn: at("warn"), error: at("error") } };
};
const text = (name: string, more = "", body = "Prompt") => `---\nname: ${name}\ndescription: Does ${name}\n${more}---\n${body}`;
const legacy = "model: builtin:bigmodel-coding-plan/GLM-5\n";
const AGENTS = "work/.zcode/agents";
const STATE = "home/v2/agents-state.json";
const local = { providerId: "local", modelId: "m1" };
const high = { ...local, options: { reasoningLevel: "high" } };
const state = (value: unknown): Record<string, string> => ({ [STATE]: JSON.stringify(value) });

const loads: [string, Tree, string[]?][] = [
  ["nothing", {}],
  ["user-and-project", { files: { "home/agents/a.md": text("a", "permissionMode: plan\n"), "home/agents/b.markdown": text("b"), "home/agents/c.MD": text("c"), "home/agents/note.txt": text("no"), "home/agents/sub/d.md": text("d"), "home/agents/.hidden.md": text("hidden"), "home/agents/.md": text("bare"), [`${AGENTS}/p.md`]: text("p", "permissionMode: bypassPermissions\ntools: Read\n") } }],
  ["order-of-names", { files: Object.fromEntries(["a_1", "a-1", "B", "a", "A", "b", "10", "9", "\u00e9", "z", "a 1"].map((name) => [`home/agents/${name}.md`, text(`n${name.length}${name.charCodeAt(0)}${name.charCodeAt(1) || ""}`)])) }],
  ["same-name-in-both", { files: { "home/agents/a.md": text("a", "", "user"), [`${AGENTS}/a.md`]: text("a", "", "project") } }],
  ["added-directories", { files: { "x/.zcode/agents/r.md": text("r", "permissionMode: plan\n"), "y/lib/.zcode/agents/r.md": text("r"), [`${AGENTS}/r.md`]: text("r") } }, ["x", "y/lib/", "x", "y/../x", "work", "work/", "missing"]],
  ["diagnostics", { files: { "home/agents/1.md": "no front matter", "home/agents/2.md": text("two", "memory: elsewhere\n"), [`${AGENTS}/3.md`]: "---\nname: three\n---\nx" } }],
  ["byte-order-mark", { files: { "home/agents/a.md": `\ufeff${text("a")}` } }],
  ["lines-of-windows", { files: { "home/agents/a.md": text("a").replaceAll("\n", "\r\n") } }],
  ["empty-file", { files: { "home/agents/a.md": "" } }],
  ["links", { files: { "elsewhere/a.md": text("a"), "home/agents/b.md": text("b") }, links: { "home/agents/a.md": "../../elsewhere/a.md" } }],
  ["directory-with-the-name-of-a-file", { files: { "home/agents/a.md/b.md": text("b") } }],
  ["agents-is-a-file", { files: { "home/agents": "a file" } }],
  ["state", { files: { "home/agents/a.md": text("a"), "home/agents/b.md": text("b"), ...state({ disabledAgentIds: ["user:user:a", "user:user:a", "", "  ", 3, null], builtInModelSelectionOverrides: { "general-purpose": local, Explore: high, other: local }, pluginAgentModelSelectionOverrides: { "plugin:p@m:a": high, "user:user:a": local, "plugin:p@m:b": { providerId: "" } } }) } }],
  ["state-with-bad-values", { files: { "home/agents/a.md": text("a"), ...state({ disabledAgentIds: "user:user:a", builtInModelSelectionOverrides: [local], pluginAgentModelSelectionOverrides: 3 }) } }],
  ["state-with-one-bad-selection", { files: state({ builtInModelSelectionOverrides: { "general-purpose": "local", Explore: local } }) }],
  ["state-of-old-fields", { files: state({ disabledAgentIds: [], pluginAgentModelOverrides: { "plugin:p@m:a": "custom:local:m2" }, pluginAgentThoughtLevelOverrides: { "plugin:p@m:a": "high" } }) }],
  ["state-no-json", { files: { "home/agents/a.md": text("a"), [STATE]: "{ no json" } }],
  ["state-null", { files: { "home/agents/a.md": text("a"), [STATE]: "null" } }],
  ["state-list", { files: { [STATE]: "[1]" } }],
  ["state-is-a-directory", { files: { "home/agents/a.md": text("a") }, dirs: [STATE] }],
  ["old-provider-of-a-user", { files: { "home/agents/a.md": text("a", legacy), "home/agents/sub/b.md": text("b", legacy), [`${AGENTS}/p.md`]: text("p", legacy) } }],
  ["old-provider-that-cannot-be-written", { files: { "home/agents/a.md": text("a", legacy) }, modes: { "home/agents": "555" } }],
  ["file-that-cannot-be-read", { files: { "home/agents/a.md": text("a"), [`${AGENTS}/p.md`]: text("p") }, modes: { [`${AGENTS}/p.md`]: "000" } }],
  ["directory-that-cannot-be-read", { files: { "home/agents/a.md": text("a"), [`${AGENTS}/p.md`]: text("p") }, modes: { [AGENTS]: "000" } }],
];
for (const [name, tree, additional = []] of loads) {
  const place = plant(name, tree);
  const { logs, logger } = recorder();
  const row: Record<string, unknown> = { kind: "load", name, tree, additional };
  try {
    row.answer = await loadZCodeAgentProfiles({
      logger: logger as never,
      storageRoot: join(place, "home"),
      workingDirectory: join(place, "work"),
      ...(additional.length > 0 ? { additionalDirectories: additional.map((path) => `${place}/${path}`) } : {}),
    });
  } catch (error) {
    row.error = [(error as Error).name, (error as Error).message];
  }
  for (const path of Object.keys(tree.modes ?? {})) chmodSync(join(place, path), 0o755);
  const now = (path: string) => readFileSync(join(place, path), "utf8");
  row.logs = logs;
  row.changed = Object.fromEntries(Object.entries(tree.files ?? {}).filter(([path, before]) => now(path) !== before).map(([path]) => [path, now(path)]));
  add(place, row);
}

type Plugin = [string, boolean, string, string[] | null];
type PluginCase = { tree: Tree; plugins: Plugin[]; reserved?: string[]; overrides?: Record<string, object> };
const one = { files: { "p/agents/a.md": text("a", "permissionMode: bypassPermissions\n") } };
const pluginCases: [string, PluginCase][] = [
  ["nothing", { tree: {}, plugins: [] }],
  ["one", { tree: one, plugins: [["p", true, "p", ["a"]]] }],
  ["off", { tree: one, plugins: [["p", false, "p", ["a"]]] }],
  ["no-agents", { tree: one, plugins: [["p", true, "p", null], ["q", true, "p", []]] }],
  ["two-with-the-same-name", { tree: { files: { ...one.files, "q/agents/a.md": text("a"), "q/agents/b.md": text("b") } }, plugins: [["p", true, "p", ["a"]], ["q", true, "q", ["a", "b"]]] }],
  ["the-same-name-twice-in-one", { tree: { files: { ...one.files, "p/agents/c.md": text("a", "", "other") } }, plugins: [["p", true, "p", ["a", "c"]]] }],
  ["names-of-the-built-ins", { tree: { files: { "p/agents/1.md": text("general-purpose"), "p/agents/2.md": text("Explore"), "p/agents/3.md": text("explore") } }, plugins: [["p", true, "p", ["1", "2", "3"]]] }],
  ["reserved", { tree: one, plugins: [["p", true, "p", ["a"]]], reserved: ["a", "b"] }],
  ["reserved-and-twice", { tree: { files: { ...one.files, "q/agents/a.md": text("a") } }, plugins: [["p", true, "p", ["a"]], ["q", true, "q", ["a"]]], reserved: ["a"] }],
  ["override", { tree: { files: { "p/agents/a.md": text("a", "model: custom:local:m9\nthoughtLevel: low\n") } }, plugins: [["p", true, "p", ["a"]]], overrides: { "plugin:p@m:a": high, "plugin:q@m:a": local } }],
  ["override-of-another", { tree: { files: { "p/agents/a.md": text("a", "model: custom:local:m9\n") } }, plugins: [["p", true, "p", ["a"]]], overrides: { "plugin:q@m:a": high } }],
  ["override-and-capitals", { tree: { files: { "p/agents/a.md": text("Reviewer") } }, plugins: [["p", true, "p", ["a"]]], overrides: { "plugin:p@m:reviewer": high, "plugin:p@m:Reviewer": local } }],
  ["missing-file", { tree: one, plugins: [["p", true, "p", ["gone", "a"]]] }],
  ["directory-for-a-file", { tree: { files: one.files, dirs: ["p/agents/d.md"] }, plugins: [["p", true, "p", ["d", "a"]]] }],
  ["diagnostics", { tree: { files: { "p/agents/1.md": "nothing", "p/agents/2.md": text("two", "memory: x\n") } }, plugins: [["p", true, "p", ["1", "2"]]] }],
  ["file-that-cannot-be-read", { tree: { files: { "p/agents/z.md": text("z") }, modes: { "p/agents/z.md": "000" } }, plugins: [["p", true, "p", ["z"]]] }],
];
for (const [name, { tree, plugins, reserved, overrides }] of pluginCases) {
  const place = plant(`plugins-${name}`, tree);
  const { logs, logger } = recorder();
  const metadata = plugins.map(([plugin, enabled, root, agents]) => ({
    id: `${plugin}@m`, name: plugin, enabled, rootPath: join(place, root),
    components: agents === null ? [] : [{ kind: "skill", items: [{ name: "a" }] }, { kind: "agent", items: agents.map((agent) => ({ name: agent })) }],
  }));
  const input = { logger, plugins: metadata, ...(reserved ? { reservedProfileNames: reserved } : {}), ...(overrides ? { modelSelectionOverrides: overrides } : {}) };
  const templates = loadPluginAgentTemplates(input as never);
  const answer = resolvePluginAgentProfiles(input as never, templates);
  for (const path of Object.keys(tree.modes ?? {})) chmodSync(join(place, path), 0o755);
  add(place, {
    kind: "plugins", name, tree, plugins, reserved: reserved ?? [], overrides: overrides ?? {},
    templates: { profiles: templates.profiles.map((parsed: any) => [parsed.bareName, parsed.plugin.name, parsed.profile]), diagnostics: templates.diagnostics },
    answer, logs,
  });
}
writeFileSync(`${REPO}/lanes/t23/subagents_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
