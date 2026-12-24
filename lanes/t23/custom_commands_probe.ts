// Lane t23 run 12: the ORIGINAL's bootstrap/src/custom-commands.ts and custom-command-prompt.ts.
// One JSON object per line: { case, files, options, steps: [ { op, input, value | error } ] }
//   files: path below the case's directory -> text; options: what the case gives (the probe adds
//   userConfigPath SCRATCH/user/config.json, workingDirectory SCRATCH/work, homeDirectory
//   SCRATCH/home and env {}; null: left out).
//   op: list | inspect | load (input: the name) | prompt (input: the text; value null: undefined).
// PROJECTDIR and DATAROOT are the names of the project's directory and of the data root. The home
// directory of the configuration (the default storage) is SCRATCH/home too. No network. The record
// is ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/custom_commands_probe.ts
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
    build.onLoad({ filter: /(src\/app\/(bundled-plugins|official-plugin-definitions)\.ts|adapters\/dist\/(plugins|skills|commands)\/[^/]+\.js)$/ }, async ({ path }) => {
      const source = await Bun.file(path).text();
      const contents = source
        .replaceAll('from "node:fs"', `from "${import.meta.dir}/sorted_fs.ts"`)
        .replace('typeof __dirname === "string" ? __dirname : undefined', "undefined")
        .replace(/(const ZAI_AUTHOR = \{[^}]*?), url: "[^"]*"/, "$1");
      if (contents !== source) changed.push(path.split("/").at(-1)!);
      return { contents, loader: path.endsWith(".ts") ? "ts" : "js" };
    });
  },
});
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const c = await import(`${SRC}/custom-commands.ts`);
const { resolveZCodeCustomCommandPrompt } = await import(`${SRC}/custom-command-prompt.ts`);
for (const name of ["home", "bundled-plugins.ts", "official-plugin-definitions.ts", "index.js"])
  if (!changed.includes(name)) throw new Error(`${name} was not changed`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;
const RUN = 2;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/custom-commands-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const HERE = process.cwd();
const ARGV1 = process.argv[1]!;
const LOG: string[] = [];
let place = SCRATCH;
const mask = (text: string) =>
  text.replaceAll(place, "SCRATCH").replaceAll(process.execPath, "EXEC").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR").replace(/\.zcodium(?=[/\\"])/g, "DATAROOT");
const say = (row: Json) =>
  LOG.push(mask(JSON.stringify(row)).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const json = (value: unknown) => JSON.stringify(value);
type Files = Record<string, string>;
const U = "user/config.json", WORK = "work/PROJECTDIR/commands", HOME = "home/DATAROOT/commands";
const command = (description: string, body: string, more = "") => `---\ndescription: ${description}\n${more}---\n${body}\n`;
const PLUGIN: Files = {
  "p/.zcode-plugin/plugin.json": json({ name: "plug", version: "1.0.0" }), "p/commands/do.md": command("of the plugin", "Do $1 in ${ZCODE_PLUGIN_ROOT}\n!`ls ${ZCODE_PLUGIN_ROOT}`"),
};
const TREE: Files = {
  ...PLUGIN, [U]: json({ plugins: { dirs: ["SCRATCH/p"] } }),
  [`${WORK}/c.md`]: command("project c", "Say $ARGUMENTS now", "argument-hint: <what>\nallowed-tools: Bash, Read\nmodel: m\nskills: s1, s2\n"), [`${WORK}/plain.md`]: "Only a body.", [`${WORK}/deep/er.md`]: command("nested", "first $1 second $2"),
  [`${WORK}/shell.md`]: command("shell", "Look: !`git status`"), [`${WORK}/goal.md`]: command("takes a built-in name", "never"), [`${WORK}/quiet.md`]: command("interactive", "x", "disable-noninteractive: true\n"), [`${WORK}/broken.md`]: "---\ndescription: open\nno end", [`${WORK}/empty.md`]: "",
  [`${HOME}/c.md`]: command("user c", "the user's c"), [`${HOME}/mine.md`]: command("of the user", "mine: $ARGUMENTS"),
  "work/.agents/commands/agent.md": command("of the agents directory", "agent"), "more/PROJECTDIR/commands/extra.md": command("additional", "extra $ARGUMENTS"),
};
type Step = [string, (string | null)?];
const names = (op: string, ...inputs: string[]): Step[] => inputs.map((input): Step => [op, input]);
const cases: Record<string, { files?: Files; options?: Json; steps: Step[] }> = {
  "tree": {
    files: TREE,
    steps: [
      ["list"], ...names("inspect", "c", " //C ", "do", "plug:do","deep:er", "none", "", "goal"), ...names("load", "c", "/Mine", "none", "/", "shell"),
      ...names("prompt", "/c one  two", "/C", "  /c  x \n", "/c\nline 2\nline 3", "/c\u00a0x", "/c x\ufeff", "//c x", "/mine a $1 $& b", "/plain", "/plain with words", "/deep:er one two three", "/do it", "/plug:do it", "/shell", "/quiet", "/empty", "/broken", "/agent", "/extra x", "/none x", "/goal x", "/GOAL", "/workflow x", "/compress", "/plan", "/", "/ c", "c", "", " ", "say /c", "/c/d"),
    ],
  },
  "additional": { files: TREE, options: { additionalDirectories: ["SCRATCH/more", "SCRATCH/work", "SCRATCH/more"] }, steps: [["list"], ...names("prompt", "/more/extra x", "/extra x"), ...names("inspect", "more/extra", "extra")] },
  "disabled": { files: { ...TREE, [U]: json({ command: { [`SCRATCH/${WORK}/c.md`]: { enable: false }, [`SCRATCH/${HOME}/mine.md`]: { enable: true }, "SCRATCH/p/commands/do.md": { enable: false } }, plugins: { dirs: ["SCRATCH/p"] } }) }, steps: [["list"], ["prompt", "/c x"], ["inspect", "do"]] },
  "no-user-config": { files: TREE, options: { skipUserConfig: true }, steps: [["list"]] },
  "project-config": { files: { ...TREE, [U]: "{}", "own.json": json({ plugins: { dirs: ["SCRATCH/p"] } }) }, options: { projectConfigPath: "SCRATCH/own.json" }, steps: [["list"], ["prompt", "/do it"]] },
  "below": { files: { ...TREE, "work/sub/readme": "x" }, options: { workingDirectory: "SCRATCH/work/sub" }, steps: [["list"]] },
  "below-git": { files: { ...TREE, "work/.git/HEAD": "x", "work/sub/readme": "x" }, options: { workingDirectory: "work/sub" }, steps: [["list"]] },
  "here": { files: TREE, options: { workingDirectory: null }, steps: [["list"]] },
  "nothing": { steps: [["list"], ["inspect", "c"], ["load", "c"], ["prompt", "/c"]] },
  "broken-storage": { files: { ...TREE, [U]: json({ storage: { dir: "SCRATCH/data" } }), "data/cli/plugins/installed_plugins.json/x": "x" }, steps: [["list"], ["prompt", "/c x"], ["prompt", "/goal x"], ["prompt", "c"]] },
};
const operations: Record<string, (input: string, options: Json) => Json> = {
  list: (_, options) => c.listZCodeCustomCommands(options), inspect: (name, options) => c.inspectZCodeCustomCommand({ ...options, name }),
  load: (name, options) => c.loadZCodeCustomCommand({ ...options, name }), prompt: (text, options) => resolveZCodeCustomCommandPrompt(text, options),
};
let count = 0;
for (const [name, { files = {}, options = {}, steps }] of Object.entries(cases)) {
  place = join(SCRATCH, name);
  const real = (text: string) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode").replaceAll("DATAROOT", ".zcodium");
  for (const path of ["entry/main.js", "work/readme", "temporary/readme", ...Object.keys(files)]) {
    const full = join(place, real(path));
    fs.mkdirSync(dirname(full), { recursive: true });
    fs.writeFileSync(full, real(files[path] ?? ""));
  }
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  process.env.HOME = join(place, "home");
  const live: Json = { userConfigPath: `SCRATCH/${U}`, workingDirectory: "SCRATCH/work", homeDirectory: "SCRATCH/home", env: {}, ...options };
  for (const key of Object.keys(live)) if (live[key] === null) delete live[key];
  const rows: Json[] = [];
  for (const [op, input = null] of steps) {
    count += 1;
    const row: Json = { op, input };
    try { row.value = (await operations[op]!(input as string, JSON.parse(real(json(live))))) ?? null; } catch (error: Json) { row.error = String(error?.message); }
    rows.push(row);
  }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  say({ case: name, files, options, steps: rows });
}
fs.writeFileSync(`${HERE}/lanes/t23/custom_commands_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${count} steps, ${LOG.join("\n").length} characters`);
process.exit(0);
