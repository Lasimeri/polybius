// Lane t23 run 14: the ORIGINAL's `plugins` command as a whole program (its source entry under bun,
// a child process per command line), with HOME in a scratch directory. No server, no remote source.
// First line: { files }: what every place but `bare` starts with, path to text.
// Then one JSON object per run: { place, argv, exit, official, stdout, stderr }.
// place `bare`: a home with an empty configuration.
// place `local`: the user's file names two plugin directories; a chain of changes in one home.
// place `scoped`: the same files, one change of the project's file.
// SCRATCH is the place's directory, DATAROOT the name of the data root; no machine path is in the
// record, and it is ASCII.
// Each place has ONE home under target/t23/probe-scratch/plugins-program/, reused by every run:
// the setup writes the user's file again, so the chain of `local` starts as in a new one.
// Printed: one line. Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/plugins_program_probe.ts
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const CLI = `${ROOT}/apps/zcode-cli/packages/cli/src/main.ts`;
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const scratch = "/path/to/polybius-dev/target/t23/probe-scratch/plugins-program";
const DATA_ROOT = "." + "zcod" + "ium";
const ascii = (text: string) => text.replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const LOG: string[] = [];
let exits = "";

const files: Record<string, string> = {
  "home/DATAROOT/cli/config.json": JSON.stringify({ plugins: { dirs: ["SCRATCH/plugins/good", "SCRATCH/plugins/broken"] } }),
  "plugins/good/.claude-plugin/plugin.json": JSON.stringify({ name: "good", version: "1.2.0", description: "a plugin of the probe" }),
  "plugins/good/skills/one/SKILL.md": "---\nname: one\ndescription: the one skill\n---\nDo one thing.\n",
  "plugins/good/commands/act.md": "---\ndescription: acts\n---\nAct.\n",
  "plugins/broken/.claude-plugin/plugin.json": "{ no json",
  "plugins/nameless/.claude-plugin/plugin.json": JSON.stringify({ version: "1" }),
  "plugins/shop/.claude-plugin/marketplace.json": JSON.stringify({ name: "shop", owner: { name: "o" }, plugins: [{ name: "good", source: "./good" }] }),
};
LOG.push(ascii(JSON.stringify({ files })));

const setup = (place: string) => {
  const dir = `${scratch}/${place}`;
  const write = (path: string, text: string) => {
    const full = `${dir}/${path.replace("DATAROOT", DATA_ROOT)}`;
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, text.replaceAll("SCRATCH", dir));
  };
  mkdirSync(`${dir}/project/.git`, { recursive: true });
  write(`home/DATAROOT/${DATA_ROOT}-root.json`, `${JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-12-22T00:00:00.000Z", firstSeenVersion: "0.0.0-dev" }, null, 2)}\n`);
  if (place === "bare") write("home/DATAROOT/cli/config.json", "{}");
  else for (const [path, text] of Object.entries(files)) write(path, text);
};

// The plugins the original brings along are taken out of every list (nothing of them is copied, and
// the port has none); `official` says how many. An emptied list is written as the original writes
// one without plugins (cases list-none and disable-all-none of plugins_command_probe.out).
const withoutOfficial = (text: string) => {
  const ours = /@zcode-plugins-official\b/;
  if (!ours.test(text)) return { official: 0, stdout: text };
  if (text.startsWith("[")) {
    const all = JSON.parse(text) as { id: string }[];
    const kept = all.filter((one) => !ours.test(one.id));
    return { official: all.length - kept.length, stdout: `${JSON.stringify(kept, null, 2)}\n` };
  }
  if (text.startsWith("{\n  \"installed\": [")) {
    const all = JSON.parse(text) as { installed: { id: string }[]; diagnostics: unknown[] };
    const installed = all.installed.filter((one) => !ours.test(one.id));
    const diagnostics = all.diagnostics.filter((one) => !JSON.stringify(one).includes("zcode-plugins-official"));
    return { official: all.installed.length - installed.length, stdout: `${JSON.stringify({ ...all, installed, diagnostics }, null, 2)}\n` };
  }
  let official = 0;
  const kept =text.replace(/^(?:- \S+@zcode-plugins-official \[.*\n(?:  .*\n)*|Disabled plugin \S+@zcode-plugins-official .*\n)/gm, () => { official++; return ""; });
  if (kept === "") return { official, stdout: "No enabled plugins.\n" };
  // --verbose: the diagnostics that name one of them, or the place of one that is not packaged.
  let named = 0;
  const others = kept.replace(/^- \[(?:warning|error)\] .*zcode-plugins-official.*\n/gm, () => { named++; return ""; })
    .replace(/^Diagnostics \((\d+)\)$/m, (_, n: string) => `Diagnostics (${Number(n) - named})`);
  return { official, stdout: others.replace(/^Plugins \((\d+)\)\n/, (_, n: string) => (Number(n) === official ? "No plugins found.\n" : `Plugins (${Number(n) - official})\n`)) };
};

const run = async (place: string, ...argv: string[]) => {
  const dir = `${scratch}/${place}`;
  const child = Bun.spawn(["bun", "--preload", `${REPO}/lanes/t3/sea_stub.ts`, CLI, ...argv.map((arg) => arg.replaceAll("SCRATCH", dir))], {
    cwd: `${dir}/project`,
    env: {
      PATH: process.env.PATH ?? "", HOME: `${dir}/home`, TMPDIR: process.env.TMPDIR ?? "",
      LD_PRELOAD: process.env.LD_PRELOAD ?? "", ZCODE_NETJAIL_HOSTS: "localhost",
      NODE_PATH: process.env.NODE_PATH ?? "", ZCODE_CREDENTIAL_SECRET: "probe-placeholder", NO_COLOR: "1",
    },
    stdin: "ignore", stdout: "pipe", stderr: "pipe",
  });
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const exit = await child.exited;
  const row = JSON.stringify({ place, argv, exit, ...withoutOfficial(stdout), stderr });
  LOG.push(ascii(row.replaceAll(dir, "SCRATCH").replaceAll(DATA_ROOT, "DATAROOT").replaceAll(ROOT, "ORIGINAL").replaceAll(REPO, "REPO")));
  exits += exit;
};

setup("bare");
for (const argv of [
  [], ["list"], ["list", "--json"], ["list", "--available"], ["marketplace", "list"], ["marketplace", "list", "--json"],
  ["other"], ["list", "x"], ["install", "a@m", "--scope", "local"], ["enable", "a@m", "-s", "nonsense"], ["disable"], ["disable", "a", "--all"], ["marketplace"],
  ["disable", "-a"], ["enable", "none"], ["uninstall", "none", "--force"], ["uninstall", "a@m"], ["update", "none"], ["marketplace", "remove", "none"],
]) await run("bare", "plugins", ...argv);
await run("bare", "plugin", "list");

setup("local");
for (const argv of [
  ["list"], ["list", "--json"], ["list", "--verbose"],
  ["validate", "SCRATCH/plugins/good"], ["validate", "SCRATCH/plugins/good", "--json"], ["validate", "../plugins/good"],
  ["validate", "SCRATCH/plugins/broken"], ["validate", "SCRATCH/plugins/broken", "--json"], ["validate", "SCRATCH/plugins/nameless"],
  ["validate", "SCRATCH/plugins/shop"], ["validate", "SCRATCH/plugins/none"],
  ["disable", "good"], ["list"], ["enable", "good@inline", "--json"], ["uninstall", "good"], ["update", "good"],
]) await run("local", "plugins", ...argv);

setup("scoped");
await run("scoped", "plugins", "disable", "good", "--scope", "project");

// Run 15: the five functions that change a marketplace or install from it, through a marketplace
// that is a local directory of the place. Two more kinds of rows: { place, write, text } is a file
// written at this point of the chain, { place, read, text } a file as it stands at this point.
// The chain ends with nothing installed and no marketplace, so that the home can be used again.
const market = (version: string): Record<string, string> => ({
  "market/.claude-plugin/marketplace.json": JSON.stringify({ name: "shop", owner: { name: "o" }, metadata: { description: "a shop of the probe" }, plugins: [
    { name: "a", source: "./a", description: "the first plugin" }, { name: "b", source: "./b", description: "not there" },
  ] }),
  "market/a/.claude-plugin/plugin.json": JSON.stringify({ name: "a", version, description: "the first plugin" }),
  "market/a/commands/act.md": `---\ndescription: acts in ${version}\n---\nAct.\n`,
});
const place = "market";
const writeAll = (given: Record<string, string>) => {
  for (const [path, text] of Object.entries(given)) {
    const full = `${scratch}/${place}/${path.replace("DATAROOT", DATA_ROOT)}`;
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, text);
    LOG.push(ascii(JSON.stringify({ place, write: path, text })));
  }
};
const readAt = (path: string) => {
  const dir = `${scratch}/${place}`;
  const full = `${dir}/${path.replace("DATAROOT", DATA_ROOT)}`;
  const text = existsSync(full) ? readFileSync(full, "utf8") : null;
  LOG.push(ascii(JSON.stringify({ place, read: path, text }).replaceAll(dir, "SCRATCH").replaceAll(DATA_ROOT, "DATAROOT")));
};
const CONFIG = "home/DATAROOT/cli/config.json", PROJECT_CONFIG = "project/.zcode/config.json";
setup(place);
// The home of an earlier run knows the default marketplace already, which changes the order of the
// list: the storage starts empty, as in a new home (these two files are not in the record).
mkdirSync(`${scratch}/${place}/home/${DATA_ROOT}/cli/plugins`, { recursive: true });
writeFileSync(`${scratch}/${place}/home/${DATA_ROOT}/cli/plugins/known_marketplaces.json`, JSON.stringify({ version: 1, marketplaces: [] }));
writeFileSync(`${scratch}/${place}/home/${DATA_ROOT}/cli/plugins/installed_plugins.json`, JSON.stringify({ version: 1, plugins: [] }));
writeAll({ [CONFIG]: "{}", ...market("1.0.0") });
for (const argv of [
  ["marketplace", "add", "SCRATCH/none"], ["marketplace", "add", "SCRATCH/market"], ["marketplace", "add", "SCRATCH/market"], ["marketplace", "list"], ["marketplace", "list", "--json"],
  ["list", "--available"], ["list", "--available", "--json"], ["install", "none@shop"], ["install", "b@shop"], ["install", "a@none"], ["install", "a@shop"], ["install", "a"], ["list"], ["list", "--json"],
]) await run(place, "plugins", ...argv);
readAt(CONFIG);
await run(place, "commands", "list");
for (const argv of [["update", "a@shop"], ["marketplace", "update", "shop"], ["marketplace", "update", "none"]]) await run(place, "plugins", ...argv);
writeAll(market("1.1.0"));
for (const argv of [["update", "a"], ["marketplace", "update", "shop"], ["update", "a@shop"], ["update", "a@shop", "--json"], ["list"]]) await run(place, "plugins", ...argv);
await run(place, "commands", "list");
for (const argv of [["uninstall", "a@shop"], ["uninstall", "a@shop", "--keep-data", "--force"], ["uninstall", "a@shop", "--force"], ["list"]]) await run(place, "plugins", ...argv);
readAt(CONFIG);
for (const argv of [["install", "a@shop", "--scope", "project"], ["install", "a@shop", "--json"], ["list"]]) await run(place, "plugins", ...argv);
readAt(PROJECT_CONFIG);
for (const argv of [["uninstall", "a", "--force", "--scope", "project"], ["uninstall", "a", "--force"], ["marketplace", "remove", "shop"], ["marketplace", "list"], ["list"]]) await run(place, "plugins", ...argv);
readAt(CONFIG);
readAt(PROJECT_CONFIG);

writeFileSync(`${REPO}/lanes/t23/plugins_program_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length - 1} runs, exit statuses ${exits}`);
process.exit(0);
