// Lane t18, step 4: how Rust must start the `bun` child of the host (lanes/t18/STATUS.md, "Before the Rust:
// executors", line 10 (b) and (c)). No file of the original runs here: these are facts of the engine.
//
// start    a child that is started in a directory with `.env`, `.env.local`, `bunfig.toml` (a preload) and
//          `tsconfig.json` (a path name): which of them the engine loads by itself, and which switch stops it;
//          the same for a `.bunfig.toml` of the home and of XDG_CONFIG_HOME, and for BUN_OPTIONS and NODE_OPTIONS
// missing  a package that is not there, with `--no-install`, against a registry on 127.0.0.1 that counts what it
//          is asked. The same WITHOUT the switch is not measured: the engine could then reach outward
// text     the ways in which the child's text reaches the engine: `-e` with texts of several lengths, a file
//          outside the working directory, standard input that stays open
//
// A row holds no path (SCRATCH) and of the environment only the fixture's own names.
//
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/bun_child_start_probe.mjs one|record
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { resolve } from "node:path";
import { asLine } from "./browser_script.mjs";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`) || !process.versions.bun) {
  console.error("bun_child_start_probe: runs under ./x js with a HOME under lanes/t18/scratch/");
  process.exit(78);
}
const mode = process.argv[2];
if (mode !== "one" && mode !== "record") {
  console.error("bun_child_start_probe: one or record");
  process.exit(1);
}

// ---- the directories, made once and used again ----

const root = resolve(here, "../../../target/t18/probe-scratch/bun_child_start");
const at = (name) => `${root}/${name}`;
for (const name of ["project", "empty", "broken", "home", "own"]) mkdirSync(at(name), { recursive: true });
const preload = (name) => `globalThis.PRELOADED = [...(globalThis.PRELOADED ?? []), "${name}"];\n`;
const files = {
  "project/.env": "START_PROBE_ENV=of_the_project\n",
  "project/.env.local": "START_PROBE_ENV_LOCAL=of_the_project\n",
  "project/bunfig.toml": 'preload = ["./preload.mjs"]\n',
  "project/preload.mjs": preload("project"),
  "project/tsconfig.json": '{ "compilerOptions": { "baseUrl": ".", "paths": { "start-probe-mapped": ["./mapped.mjs"] } } }\n',
  "project/mapped.mjs": "export default 1;\n",
  "broken/bunfig.toml": "preload = [[[\n",
  "broken/tsconfig.json": "{ nothing\n",
  "broken/package.json": "{ nothing\n",
  "home/.bunfig.toml": `preload = ["${at("home/preload.mjs")}"]\n`,
  "home/preload.mjs": preload("home"),
  "own/empty.toml": "",
  "own/empty.json": "{}\n",
  "own/preload.mjs": preload("variable"),
  "own/preload.cjs": preload("variable"),
};
for (const [name, text] of Object.entries(files)) writeFileSync(at(name), text);

// ---- the child under study ----

const TELL = `
const mapped = await import("start-probe-mapped").then(() => true, () => false);
const names = ["START_PROBE_ENV", "START_PROBE_ENV_LOCAL"].filter((name) => name in process.env);
const { createRequire } = await import("node:module");
let required = true;
try { createRequire(process.cwd() + "/noop.js")("start-probe-mapped"); } catch { required = false; }
console.log(JSON.stringify({ names_of_env_files: names, preloads: globalThis.PRELOADED ?? [], path_name_of_tsconfig: mapped,
  path_name_of_tsconfig_by_require: required,
  starts_in: process.cwd().split("/").pop(), arguments: process.argv.length }));
`;
const MISSING = `
const it = await import("start-probe-no-such-package").then(() => ({ found: true }), (e) => ({ error: { name: e.name, code: e.code, message: e.message } }));
console.log(JSON.stringify(it));
`;
writeFileSync(at("own/tell.mjs"), TELL);

const asked = [];
const registry = createServer((request, response) => {
  asked.push(request.method);
  response.writeHead(404).end();
});
await new Promise((done) => registry.listen(0, "127.0.0.1", done));
const address = `http://127.0.0.1:${registry.address().port}/`;

/** Killed after 5 seconds; `input` is written to a standard input that stays open. */
function child(args, { directory = "empty", env = {}, input = "" } = {}) {
  return new Promise((done) => {
    const seen = { stdout: "", stderr: "" };
    let it;
    try {
      it = spawn(process.execPath, args, {
        cwd: at(directory),
        env: { ...process.env, BUN_CONFIG_REGISTRY: address, NPM_CONFIG_REGISTRY: address, ...env },
        stdio: ["pipe", "pipe", "pipe"],
      });
    } catch (error) {
      done({ not_started: error.code });
      return;
    }
    let killed = false;
    const limit = setTimeout(() => {
      killed = true;
      it.kill("SIGKILL");
    }, 5000);
    it.on("error", (error) => {
      clearTimeout(limit);
      done({ not_started: error.code });
    });
    it.stdin.on("error", () => {});
    if (input) it.stdin.write(input);
    it.stdout.on("data", (chunk) => (seen.stdout += chunk));
    it.stderr.on("data", (chunk) => (seen.stderr += chunk));
    it.on("close", (code) => {
      clearTimeout(limit);
      let told = {};
      try {
        told = JSON.parse(seen.stdout);
      } catch {
        told = { stdout: seen.stdout.slice(0, 200) };
      }
      done({ ...told, stderr: seen.stderr.replaceAll(root, "SCRATCH").slice(0, 400), code, killed_after_5_s: killed });
    });
  });
}

// ---- the cases ----

const OFF = ["--no-env-file", "--config=/dev/null", "--tsconfig-override=/dev/null", "--no-install"];
const [NO_ENV, NO_CONFIG, NO_TSCONFIG, NO_INSTALL] = OFF;
const OWN = [NO_ENV, `--config=${at("own/empty.toml")}`, `--tsconfig-override=${at("own/empty.json")}`, NO_INSTALL];
const THREE = [NO_ENV, NO_CONFIG, NO_INSTALL];
const project = { directory: "project" };
const home = { env: { HOME: at("home") } };
const xdg = { env: { XDG_CONFIG_HOME: at("home") } };
const bunOptions = { env: { BUN_OPTIONS: `--preload=${at("own/preload.mjs")}` } };
const nodeOptions = { env: { NODE_OPTIONS: `--require=${at("own/preload.cjs")}` } };
const starts = {
  control_in_an_empty_directory: [[], {}],
  project_as_it_is: [[], project],
  project_no_env_file: [[NO_ENV], project],
  project_no_config: [[NO_CONFIG], project],
  project_no_tsconfig: [[NO_TSCONFIG], project],
  project_no_install: [[NO_INSTALL], project],
  project_all_off: [OFF, project],
  project_all_off_but_tsconfig: [THREE, project],
  broken_all_off_but_tsconfig: [THREE, { directory: "broken" }],
  project_config_with_an_empty_value: [["--config="], project],
  project_config_an_empty_file: [[`--config=${at("own/empty.toml")}`], project],
  project_tsconfig_with_an_empty_value: [["--tsconfig-override="], project],
  project_tsconfig_an_empty_object: [[`--tsconfig-override=${at("own/empty.json")}`], project],
  project_two_files_of_the_host: [OWN, project],
  broken_two_files_of_the_host: [OWN, { directory: "broken" }],
  broken_as_it_is: [[], { directory: "broken" }],
  broken_all_off: [OFF, { directory: "broken" }],
  home_as_it_is: [[], home],
  home_all_off: [OFF, home],
  xdg_as_it_is: [[], xdg],
  xdg_all_off: [OFF, xdg],
  bun_options_as_it_is: [[], bunOptions],
  bun_options_all_off: [OFF, bunOptions],
  node_options_as_it_is: [[], nodeOptions],
  node_options_all_off: [OFF, nodeOptions],
};
/** A text of exactly `length` bytes that prints one number at its end. */
const long = (length) => {
  const end = "\nconsole.log(JSON.stringify({ ran: true }));";
  return `/*${"x".repeat(length - end.length - 4)}*/${end}`;
};
const cases = [];
for (const [name, [args, options]] of Object.entries(starts))
  cases.push(["start", name, { switches: args, variables: Object.keys(options.env ?? {}) }, () => child([...args, "-e", TELL], options)]);
cases.push(["missing", "package_with_no_install", { switches: OFF }, async () => {
  const before = asked.length;
  const it = await child([...OFF, "-e", MISSING], { directory: "empty" });
  return { ...it, registry_was_asked: asked.length - before };
}]);
for (const length of [1_000, 30_000, 131_071, 131_072])
  cases.push(["text", `eval_of_${length}_bytes`, { switches: OFF }, () => child([...OFF, "-e", long(length)])]);
cases.push(["text", "file_outside_the_directory", { switches: OFF }, () => child([...OFF, at("own/tell.mjs")], project)]);
cases.push(["text", "file_outside_the_directory_all_off_but_tsconfig", { switches: THREE }, () => child([...THREE, at("own/tell.mjs")], project)]);
cases.push(["text", "file_outside_the_directory_nothing_off", { switches: [] }, () => child([at("own/tell.mjs")], project)]);
cases.push(["text", "standard_input_that_stays_open", { switches: OFF }, () => child([...OFF, "-"], { input: `${TELL}\n` })]);

const small = ["project_all_off", "project_all_off_but_tsconfig", "file_outside_the_directory_all_off_but_tsconfig", "broken_all_off_but_tsconfig",
  "home_all_off", "bun_options_all_off", "package_with_no_install", "eval_of_131072_bytes"];
const rows = [];
for (const [kind, name, facts, run] of cases)
  if (mode === "record" || small.includes(name))
    rows.push(asLine({ kind, name, runtime: "bun", runtime_version: process.versions.bun, ...facts, ...(await run()) }).replaceAll(root, "SCRATCH"));
registry.close();
if (mode === "one") {
  for (const row of rows) {
    const { kind, name, runtime, runtime_version, switches, ...rest } = JSON.parse(row);
    console.log(`${kind} ${name}: ${JSON.stringify(rest).slice(0, 420)}`);
  }
} else {
  writeFileSync(`${here}/bun_child_start_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
}
process.exit(0);
