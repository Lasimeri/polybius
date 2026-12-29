// Lane t23 run 56, the thirteenth step: lines 794 to 834 of the ORIGINAL's bootstrap/src/app/create-app.ts
// (the two startup marks, the cleanup of logs, the input facade with its resolver). The compiled file is
// loaded with two marks: before `markRuntimeConstructed({` and before `const workflowFacade`. Between them
// everything is the original's own. The builder of the facade is told its argument and then called with
// a runtime and an input history store that record; the runtime that the lines before built is used for
// nothing. NO CLEANUP RUNS: the logger factory is a double that records the call and removes nothing.
// No model is asked, no turn runs.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_input_probe.mjs [case]
// With the name of a case it prints that row's fields and writes no record.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
// One JSON object per case:
//   { case, files, options, dynamic, given, cleanup, node, calls, deps, prompts, turns }
//   options: the host's options for the custom commands. dynamic: dynamicWorkflowEnabled of the runtime
//            configuration, null where it is absent. given: the host hands a model adapter in.
//            cleanup: the logger factory has the member that schedules the cleanup.
//   calls:   in their order: ["info", logger, message, context], ["child", logger, context],
//            ["cleanup", logger], ["createInputFacade"]. The clock of the startup answers 0 until the
//            range begins, then 5.5 and 9.
//   deps:    the argument of createInputFacade, each member by its name, sorted.
//   prompts: [text, answer or null, the error's message or null] of the resolver.
//   turns:   [text, what the runtime and the history store were called with] of submitPrompt.
// SCRATCH is the folder of the case, PROJECTDIR and DATAROOT the original's folder names. ASCII: a
// character above it is written as the escape of its UTF-16 units. The probe deletes nothing.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv[2];
const SCRATCH = `${TEMPORARY}/app-input-${only ? "small" : "1"}`;
const OUT = fileURLToPath(new URL("./app_input_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (!process.env.HOME.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");

const once = (text, part) => {
  const parts = text.split(part);
  if (parts.length !== 2) throw new Error(`${part.trim()} stands ${parts.length - 1} times`);
  return parts;
};
await import("./node_ts_hooks.mjs");
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    const first = "        markRuntimeConstructed({";
    const last = "        const workflowFacade = ";
    const [before, rest] = once(source, first);
    const [range, after] = once(rest, last);
    const told = once(range, "createInputFacade(").join("globalThis.FACADE(createInputFacade, ");
    return {
      format: "module", shortCircuit: true,
      source: `${before}        globalThis.BEGIN();\n${first}${told}        if (await globalThis.AFTER(inputFacade)) return {};\n${last}${after}`,
    };
  },
});
let now = () => 0;
performance.now = () => now();
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
globalThis.fetch = () => { throw new Error("no network"); };
const PROVIDER = "/path/to/polybius-dev/ref/ZCodium-build/packages/provider/dist";
const schema = await import(`${PROVIDER}/config/schema.js`);
const { ProviderConfigResolver } = await import(`${PROVIDER}/resolver.js`);
const { ProviderRegistry } = await import(`${PROVIDER}/registry.js`);
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const json = (value) => JSON.stringify(value);
const command = (description, body) => `---\ndescription: ${description}\n---\n${body}\n`;
const U = "user/config.json", WORK = "work/PROJECTDIR/commands";
const FILES = { [U]: json({ storage: { dir: "SCRATCH/store" } }), "work/readme": "" };
const TREE = {
  ...FILES,
  [`${WORK}/hello.md`]: command("greets", "Say hello to $1 and to $ARGUMENTS."),
  [`${WORK}/workflow.md`]: command("a reserved name", "the file named workflow"),
  [`${WORK}/init.md`]: command("a reserved name", "the file named init"),
  [`${WORK}/help.md`]: command("a reserved name", "the file named help"),
  "more/PROJECTDIR/commands/extra.md": command("of an added directory", "extra $ARGUMENTS"),
  "home/DATAROOT/commands/mine.md": command("of the user", "mine $ARGUMENTS"),
};
const EVERY = [
  "/init", "/init the tests", "/workflow", "/workflow a b", "/hello Ann Bob", "/HELLO x", "  /hello  y  ", "/help", "/help x", "/mine a",
  "/more/extra b", "/extra b", "/nobody","/nobody x", "plain text", "", "/", "hello Ann",
];
const SOME = ["/workflow a b", "/init", "/hello Ann"];
const cases = {
  "built": {},
  "given": { given: true },
  "without-the-cleanup": { cleanup: false },
  "given-without-the-cleanup": { given: true, cleanup: false },
  "commands": { files: TREE, options: { additionalDirectories: ["SCRATCH/more"] }, prompts: EVERY, turns: ["/hello Ann Bob", "/nobody x", "plain text", "/help x"] },
  "workflow-on": { files: TREE, dynamic: true, prompts: SOME },
  "workflow-off": { files: TREE, dynamic: false, prompts: SOME, turns: ["/workflow a b"] },
  "workflow-off-and-no-file": { dynamic: false, prompts: SOME },
  "no-added-directory": { files: TREE, prompts: ["/more/extra b", "/mine a"] },
  "a-command-switched-off-in-the-user-file": {
    files: { ...TREE, [U]: json({ storage: { dir: "SCRATCH/store" }, command: { [`SCRATCH/${WORK}/hello.md`]: { enable: false } } }) }, prompts: ["/hello Ann"],
  },
  "a-command-switched-off-without-the-user-file": {
    files: { ...TREE, [U]: json({ storage: { dir: "SCRATCH/store" }, command: { [`SCRATCH/${WORK}/hello.md`]: { enable: false } } }) },
    options: { skipUserConfig: true }, env: { ZCODE_STORAGE_DIR: "SCRATCH/store" }, prompts: ["/hello Ann"],
  },
  "a-command-switched-off-in-the-project-file": {
    files: { ...TREE, "project.json": json({ command: { [`SCRATCH/${WORK}/hello.md`]: { enable: false } } }) },
    options: { projectConfigPath: "SCRATCH/project.json" }, prompts: ["/hello Ann"],
  },
};

const HERE = process.cwd();
const ARGV1 = process.argv[1];
const REAL_HOME = process.env.HOME;
const LOG = [];
for (const [name, asked] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const { files = FILES, options = {}, env = {}, dynamic = null, given = false, cleanup = true, prompts = [], turns = [] } = asked;
  const place = join(SCRATCH, name);
  const real = (text) => text.replaceAll("SCRATCH", place).replaceAll("PROJECTDIR", ".zcode").replaceAll("DATAROOT", ".zcodium");
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, real(path))), { recursive: true });
    fs.writeFileSync(join(place, real(path)), real(text));
  }
  fs.mkdirSync(join(place, "home"), { recursive: true });
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  process.env.HOME = join(place, "home");
  now = () => 0;
  let calls = null;
  const names = new Map();
  const make = (label) => {
    const note = (level) => (message, context) => { calls?.push([level, label, message, context ?? null]); };
    const logger = {
      debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"),
      child: (context) => { calls?.push(["child", label, context]); return make(`${label}.child`); },
    };
    names.set(logger, label);
    return logger;
  };
  const logger = make("logger");
  const loggerFactory = {
    createLogger: () => logger,
    ...(cleanup ? { scheduleLogRetentionCleanup: (told) => { calls.push(["cleanup", names.get(told.logger)]); } } : {}),
  };
  const row = { case: name, files, options, env, dynamic, given, cleanup, node: process.version, calls: [], deps: {}, prompts: [], turns: [] };
  const artifactStore = {};
  const historyStore = { recordInputHistory: async (input) => { calls.push(["recordInputHistory", input]); return undefined; } };
  names.set(artifactStore, "options.artifactStore");
  names.set(historyStore, "options.inputHistoryStore");
  let resolver;
  globalThis.BEGIN = () => {
    calls = row.calls;
    const times = [5.5, 9];
    now = () => {
      if (times.length === 0) throw new Error("the clock was asked a third time");
      return times.shift();
    };
  };
  globalThis.FACADE = (original, deps) => {
    calls.push(["createInputFacade"]);
    now = () => 9;
    resolver = deps.customCommandPromptResolver;
    for (const key of Object.keys(deps).sort()) {
      const value = deps[key];
      row.deps[key] = names.get(value) ?? (typeof value === "function" ? "a function" : key === "runtime" ? value.constructor.name : value);
    }
    const runtime = {
      getProjectId: () => "project_a",
      executeTurn: async (text, attachments, given) => {
        calls.push(["executeTurn", text, attachments ?? null, given.displayInput ?? null, given.traceContext]);
        return {};
      },
    };
    return original({ ...deps, runtime });
  };
  let reached = false;
  globalThis.AFTER = async (facade) => {
    for (const text of prompts) {
      calls = [];
      try {
        row.prompts.push([text, (await resolver(real(text), {})) ?? null, null]);
      } catch (error) {
        row.prompts.push([text, null, error.message]);
      }
    }
    for (const text of turns) {
      calls = [];
      await facade.submitPrompt(text);
      row.turns.push([text, calls]);
    }
    calls = null;
    return (reached = true);
  };
  await createZCodeApp({
    sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" },
    env: Object.fromEntries(Object.entries(env).map(([key, value]) => [key, real(value)])),
    providerRegistry, loggerFactory, userConfigPath: join(place, U), sessionStore: {},
    runtimeConfig: { workingDirectory: join(place, "work"), ...(dynamic === null ? {} : { dynamicWorkflowEnabled: dynamic }) },
    ...Object.fromEntries(["imageProcessorPort", "sessionMailboxPort", "mcpPort", "executionPort", "pdfDocumentPort", "fileSystemPort", "httpClientPort"].map((member) => [member, {}])),
    mcpPort: { status: async () => [], listTools: async () => [] },
    artifactStore, inputHistoryStore: historyStore,
    ...(given ? { modelAdapter: { setModelIoFullRetentionEnabled() {}, createModel() { throw new Error("a model"); } } } : {}),
    ...JSON.parse(real(json(options))),
  });
  if (!reached) throw new Error(`${name}: the range was not reached`);
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  process.env.HOME = REAL_HOME;
  const text = json(row).replaceAll(place, "SCRATCH").replace(/\.zcode(?=[/\\"])/g, "PROJECTDIR").replace(/\.zcodium(?=[/\\"])/g, "DATAROOT")
    .replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
  if (/\/(media|home\/[a-z]|usr)\//.test(text)) throw new Error(`${name}: a fact of the machine`);
  LOG.push(text);
}
if (only) {
  const { calls, deps, prompts, turns } = JSON.parse(LOG[0]);
  for (const call of calls) console.log("call", json(call).slice(0, 500));
  console.log("deps", json(deps).slice(0, 900));
  for (const [text, answer, error] of prompts) console.log("prompt", json(text), answer === null ? null : `${answer.length}: ${json(answer.slice(0, 60))}`, error);
  for (const turn of turns) console.log("turn", json(turn).slice(0, 600));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
