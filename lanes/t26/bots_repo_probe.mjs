// Rows of the original for bots/repo.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/bots_repo_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/bots_repo_probe.mjs record
//
// NO FILE IS READ, WRITTEN OR LOCKED FOR A CASE: doubles stand in the place of readFile, of
// withFileLock, of atomicWritePrivateTextFile and of getAppConfigDir. They keep the files in a map
// in memory and record every call. THE ORIGINAL'S LOCK AND WRITER ARE THEREFORE NOT RUN. The index
// of @zcode/shared is not loaded: a stand-in hands on the five files that hold what bots/config.ts
// and bots/storageMigration.ts import. Any original outside LOADED ends the probe; the ledger was
// asked for each of them and none carries a flag.
// The one file that this script writes is its own record. Every id, name, path and text is invented.
import * as realFs from "node:fs";
import * as realPromises from "node:fs/promises";
import { registerHooks } from "node:module";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

for (const name of Object.keys(process.env)) {
  if (/^(ZCODE|ZCODIUM)_/.test(name)) delete process.env[name];
}
await import("../t23/node_ts_hooks.mjs");
const PACKAGES = "/ZCodium-build/packages/";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const SUBJECT = "/services/src/bots/repo.ts";
const small = process.argv[2] === "small";
const LOADED = [
  "services/src/bots/repo.ts", "services/src/bots/config.ts", "services/src/bots/storageMigration.ts",
  "shared/src/bots.ts", "shared/src/zcode-protocol/trace.ts", "shared/src/channel-mention.ts",
  "shared/src/model-selection.ts", "shared/src/conversationSelection.ts", "shared/src/zcode-agent-policy.ts",
  "shared/src/zcode-task-types-core.ts", "shared/src/zcode-protocol-legacy-types.ts", "shared/src/protocol.ts",
  "shared/src/custom-model-value.ts", "shared/src/legacy-model-provider-identity.ts",
  "shared/src/model-provider-types.ts", "shared/src/official-glm-model-id.ts", "shared/src/attachment-source.ts",
  "shared/src/background-task-controls.ts", "shared/src/command-types.ts",
];

let calls = [];
let files = new Map();
let refused = {};
const DIR = "/invented/config";
const base = (path) => {
  if (!path.startsWith(`${DIR}/`)) throw new Error("a path lies outside the invented directory");
  return path.slice(DIR.length + 1);
};
const enter = (name, path) => {
  const call = `${name} ${base(path)}`;
  calls.push(call);
  const code = refused[call];
  if (code) throw Object.assign(new Error(`${code}: invented`), { code });
};
const ends = (module, name) => () => {
  process.stderr.write(`THE PROBE ENDS: ${module} ${name} was called by a file of the packages\n`);
  process.exit(70);
};
const refusing = (module, real) => Object.fromEntries(Object.entries(real).map(([name, value]) => [name, typeof value === "function" ? ends(module, name) : value]));
globalThis.botsRepoDoubles = {
  promises: {
    ...refusing("node:fs/promises", realPromises),
    readFile: async (path, encoding) => {
      if (encoding !== "utf8") throw new Error("another encoding");
      enter("read", path);
      if (!files.has(base(path))) throw Object.assign(new Error("ENOENT: invented"), { code: "ENOENT" });
      return files.get(base(path));
    },
  },
  fs: refusing("node:fs", realFs),
  persistence: {
    withFileLock: async (path, task) => {
      enter("lock", path);
      try {
        return await task();
      } finally {
        calls.push(`unlock ${base(path)}`);
      }
    },
    atomicWritePrivateTextFile: async (path, text) => {
      enter("write", path);
      files.set(base(path), text);
    },
  },
  paths: { getAppConfigDir: () => DIR },
  shared: {},
};
const stand = (key) => ({
  url: `data:text/javascript,${encodeURIComponent(`const d = globalThis.botsRepoDoubles.${key};\n${Object.keys(globalThis.botsRepoDoubles[key]).map((name) => name === "default" ? "export default d;" : `export const ${name} = d.${name};`).join("\n")}`)}`,
  format: "module",
  shortCircuit: true,
});
registerHooks({
  resolve: (specifier, context, next) => {
    const parent = context.parentURL ?? "";
    if (parent.includes(PACKAGES) && !parent.includes("/node_modules/")) {
      if (specifier === "node:fs/promises" || specifier === "fs/promises") return stand("promises");
      if (specifier === "node:fs" || specifier === "fs") return stand("fs");
      if (specifier === "@zcode/shared/node") return stand("persistence");
      if (specifier === "@zcode/shared") return stand("shared");
      if (specifier === "../paths.js" && parent.endsWith(SUBJECT)) return stand("paths");
    }
    const found = next(specifier, context);
    if (found.url.includes(PACKAGES) && !found.url.includes("/node_modules/") && !LOADED.some((name) => found.url.endsWith(PACKAGES + name))) {
      process.stderr.write(`THE PROBE ENDS: ${found.url.split(PACKAGES)[1]} is not on the list\n`);
      process.exit(71);
    }
    return found;
  },
});
for (const name of ["bots", "model-selection", "custom-model-value", "legacy-model-provider-identity", "zcode-agent-policy"]) {
  Object.assign(globalThis.botsRepoDoubles.shared, await import(`${ROOT}/shared/src/${name}.ts`));
}
const { createDefaultBotCommands } = await import(`${ROOT}/services/src/bots/config.ts`);
const { BotsRepo } = await import(`${ROOT}${SUBJECT}`);

const CONFIG = "bot-config.v3.json";
const OLD_CONFIG = "bot-config.json";
const STATE = "bot-state.v3.json";
const V2_STATE = "bot-state.v2.json";
const OLD_STATE = "bot-state.json";
const rows = [{
  kind: "meta",
  node: process.version,
  note: "readFile, withFileLock, atomicWritePrivateTextFile and getAppConfigDir are doubles in memory: the original's lock and its writer were not run, and no file was read, written or locked for a row",
}];

// `op` is one of the five methods; `input` is what it is given; for updateContext `bot` is the id
// and `give` what the function answers: "none", "same" or a context.
const run = async (kind, name, stored, op, { input, bot, give, refuse = {} } = {}) => {
  calls = [];
  files = new Map(Object.entries(stored));
  refused = refuse;
  const repo = new BotsRepo();
  const row = { kind, name, files: stored, op };
  if (input !== undefined) row.input = structuredClone(input);
  if (bot !== undefined) Object.assign(row, { bot, give });
  if (Object.keys(refuse).length) row.refuse = refuse;
  const seen = [];
  try {
    const answer = op === "updateContext"
      ? await repo.updateContext(bot, (current) => {
        calls.push("update");
        seen.push(current === undefined ? "absent" : Object.hasOwn(current, "botId") ? structuredClone(current) : `inherited ${typeof current}`);
        return give === "none" ? undefined : give === "same" ? current : give;
      })
      : await repo[op](input);
    row.answer = answer === undefined ? "absent" : op === "updateContext" && !Object.hasOwn(answer, "botId") ? `inherited ${typeof answer}` : answer;
  } catch (error) {
    row.error = error.code ?? error.name;
    if (error.issues) row.issues = error.issues.length;
  }
  if (op === "updateContext") row.seen = seen;
  row.calls = calls;
  row.after = Object.fromEntries([...files].filter(([name_, text]) => stored[name_] !== text));
  rows.push(row);
  return row;
};

const text = (value) => JSON.stringify(value);
const bot = (more = {}) => ({
  id: "b-1", name: "first bot", provider: "webhook", enabled: true, allowedWorkspaces: ["/work/alpha"],
  allowedCommands: createDefaultBotCommands(), currentOptions: {}, replyMode: "assistant_changes", ...more,
});
const config = (...bots) => ({ version: 3, bots });
const context = (more = {}) => ({ botId: "b-1", workspacePath: "/work/alpha", mode: "draft", activeTaskId: null, updatedAt: 1700000000000, ...more });
const state = (bots) => ({ version: 3, bots });
const backwards = (value) => Array.isArray(value) ? value.map(backwards)
  : value && typeof value === "object" ? Object.fromEntries(Object.entries(value).reverse().map(([key, inner]) => [key, backwards(inner)])) : value;
const texts = "\u00e9 \u2028 \u0001 \" \\ / \ud834\udd1e\ttab\nline\u007f";
const full = bot({
  credentialRef: "ref-1", webhookSecretRef: "ref-2", webhookUrl: "http://bot.example.test/in", webhookAuthHeaderName: "x-invented",
  providerUserId: "u-1", displayName: texts, currentOptions: { modelSelection: { providerId: "custom-1", modelId: "model-1", options: { reasoningLevel: "high" } }, mode: "plan" },
});
const fullContext = context({
  mode: "task", activeTaskId: "t-1", workspaceIdentity: "identity-1", projectId: null, additionalDirectories: ["/work/beta"],
  draftOptions: { provider: "glm", modelSelection: { providerId: "custom-1", modelId: "model-1" }, mode: "plan" },
  pendingElicitation: {
    taskId: "t-1", requestId: "r-1", runId: "run-1", currentQuestionIndex: 0,
    questions: [{ question: texts, header: "head", options: [{ value: "v", label: "l" }], multiSelect: true }],
    answers: { 10: ["b"], 9: ["a"], "a question": ["c"] },
  },
});

// THE DOUBLE IS PROVEN FIRST: an empty directory must give two reads and one write under one lock.
{
  const { calls: made, after } = await run("config", "nothing stands", {}, "readConfig");
  const wanted = [`lock ${CONFIG}`, `read ${CONFIG}`, `read ${OLD_CONFIG}`, `write ${CONFIG}`, `unlock ${CONFIG}`];
  if (made.join() !== wanted.join() || Object.keys(after).join() !== CONFIG) throw new Error(`the double does not hold: ${made.join()}`);
}

const good = text(config(bot({ id: "old", name: "old bot" })));
for (const [name, stored, refuse] of [
  ["v3 stands", { [CONFIG]: text(config(bot())), [OLD_CONFIG]: good }],
  ["v3 in another order", { [CONFIG]: text(backwards(config(full))) }],
  ["v3 of version 2", { [CONFIG]: text({ version: 2, bots: [] }), [OLD_CONFIG]: good }],
  ["v3 with an unknown member", { [CONFIG]: text({ ...config(bot()), unknown: 1 }) }],
  ["v3 with two faults", { [CONFIG]: text(config(bot({ id: "" }), bot({ enabled: 1 }))) }],
  ["v3 is damaged", { [CONFIG]: "{\"version\": 3,\n \"bots\": [", [OLD_CONFIG]: good }],
  ["v3 is empty", { [CONFIG]: "", [OLD_CONFIG]: good }],
  ["v3 is null", { [CONFIG]: "null", [OLD_CONFIG]: good }],
  ["v3 begins with a mark of order", { [CONFIG]: `\ufeff${text(config())}` }],
  ["v3 cannot be read", { [CONFIG]: text(config()), [OLD_CONFIG]: good }, { [`read ${CONFIG}`]: "EACCES" }],
  ["v3 cannot be locked", { [CONFIG]: text(config()) }, { [`lock ${CONFIG}`]: "EACCES" }],
  ["the old file is imported", { [OLD_CONFIG]: text({ version: 1, bots: [full, bot({ id: "b-2" })] }) }],
  ["the old file loses members", { [OLD_CONFIG]: text({ version: 1, bots: [bot({ currentOptions: { model: "custom-1/model-1", cli: "claude", unknown: 1 } })] }) }],
  ["the old file is in another order", { [OLD_CONFIG]: text(backwards({ version: 1, bots: [full] })) }],
  ["the old file is damaged", { [OLD_CONFIG]: "{\"bots\": [" }],
  ["the old file is a number", { [OLD_CONFIG]: "7" }],
  ["the old file has an unknown member", { [OLD_CONFIG]: text({ version: 1, bots: [], unknown: 1 }) }],
  ["the old file cannot be read", { [OLD_CONFIG]: good }, { [`read ${OLD_CONFIG}`]: "EACCES" }],
  ["the import cannot be written", { [OLD_CONFIG]: good }, { [`write ${CONFIG}`]: "ENOSPC" }],
]) await run("config", name, stored, "readConfig", { refuse });

for (const [name, input, refuse] of [
  ["empty", config()],
  ["full", config(full, bot({ id: "b-2" }))],
  ["another version", { version: 2, bots: [] }],
  ["an empty id", config(bot({ id: "" }))],
  ["the write is refused", config(), { [`write ${CONFIG}`]: "ENOSPC" }],
]) await run("write-config", name, { [CONFIG]: good }, "writeConfig", { input, refuse });

const one = text(state({ "b-1": context() }));
const older = text({ version: 2, bots: { "b-2": context({ botId: "b-2", workspacePath: "/work/two" }) } });
const oldest = text({ version: 1, bots: { "b-3": context({ botId: "b-3", workspacePath: "/work/three" }) } });
for (const [name, stored, refuse] of [
  ["nothing stands", {}],
  ["v3 stands", { [STATE]: one, [V2_STATE]: older, [OLD_STATE]: oldest }],
  ["v3 is full", { [STATE]: text(state({ "b-1": fullContext })) }],
  ["v3 is damaged", { [STATE]: "{\"version\": 3,\n \"bots\": {", [V2_STATE]: older, [OLD_STATE]: oldest }],
  ["v3 of version 2", { [STATE]: older }],
  ["v3 with an unknown member in a context", { [STATE]: text(state({ "b-1": context({ unknown: 1 }) })) }],
  ["v2 before the oldest", { [V2_STATE]: older, [OLD_STATE]: oldest }],
  ["the oldest alone", { [OLD_STATE]: oldest }],
  ["v2 is damaged", { [V2_STATE]: "{\"bots\": {", [OLD_STATE]: oldest }],
  ["the oldest is damaged", { [OLD_STATE]: "{\"bots\": {" }],
  ["v2 is null", { [V2_STATE]: "null", [OLD_STATE]: oldest }],
  ["v2 cannot be read", { [V2_STATE]: older, [OLD_STATE]: oldest }, { [`read ${V2_STATE}`]: "EACCES" }],
  ["the import is full and in another order", { [V2_STATE]: text(backwards({ version: 2, bots: { "b-1": fullContext, 10: context({ botId: "10" }), 9: context({ botId: "9" }) } })) }],
  ["the import loses members", { [V2_STATE]: text({ version: 2, bots: { "b-1": context({ unknown: 1, draftOptions: { provider: "claude", model: "custom-1/model-1", sandboxMode: "invented" } }) } }) }],
  ["the import cannot be written", { [V2_STATE]: older }, { [`write ${STATE}`]: "ENOSPC" }],
  ["a time that is not whole", { [V2_STATE]: text({ version: 2, bots: { "b-1": context({ updatedAt: 1.5 }) } }) }],
  ["a handled time that is not whole", { [V2_STATE]: text({ version: 2, bots: { "b-1": context({ pendingElicitation: { ...fullContext.pendingElicitation, handledAt: 1.5 } }) } }) }],
  ["an id __proto__", { [V2_STATE]: `{"version":2,"bots":{"__proto__":${text(context())},"b-1":${text(context())}}}` }],
]) await run("state", name, stored, "readState", { refuse });

for (const [name, input, refuse] of [
  ["empty", state({})],
  ["full", state({ "b-1": fullContext, 10: context({ botId: "10" }), 9: context({ botId: "9" }) })],
  ["another version", { version: 2, bots: {} }],
  ["an empty workspace", state({ "b-1": context({ workspacePath: "" }) })],
  ["the write is refused", state({}), { [`write ${STATE}`]: "ENOSPC" }],
]) await run("write-state", name, { [STATE]: one }, "writeState", { input, refuse });

const two = text(state({ "b-1": context(), "b-2": context({ botId: "b-2", unknown: 1 }) }));
const next = context({ workspacePath: "/work/next", updatedAt: 1700000000001 });
for (const [name, stored, id, give, refuse] of [
  ["a context is replaced", { [STATE]: two }, "b-1", next],
  ["a context is added", { [STATE]: two }, "b-3", { ...next, botId: "b-3" }],
  ["a context is removed", { [STATE]: two }, "b-1", "none"],
  ["nothing is removed", { [STATE]: two }, "b-3", "none"],
  ["a context is kept", { [STATE]: two }, "b-1", "same"],
  ["nothing stands", {}, "b-1", next],
  ["over an import", { [V2_STATE]: older, [OLD_STATE]: oldest }, "b-2", next],
  ["an answer that the form refuses", { [STATE]: two }, "b-1", context({ workspacePath: "" })],
  ["v3 is damaged", { [STATE]: "{", [V2_STATE]: older }, "b-1", next],
  ["the write is refused", { [STATE]: two }, "b-1", next, { [`write ${STATE}`]: "ENOSPC" }],
  ["the id constructor is set", { [STATE]: two }, "constructor", next],
  ["the id constructor is removed", { [STATE]: two }, "constructor", "none"],
  ["the id __proto__ is set", { [STATE]: two }, "__proto__", next],
  ["the id __proto__ is removed", { [STATE]: two }, "__proto__", "none"],
]) await run("update", name, stored, "updateContext", { bot: id, give, refuse });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
if (lines.some((line) => line.includes(homedir()) || /\/media\//.test(line))) throw new Error("a row holds a path of the machine");
const kinds = Object.entries(rows.reduce((sum, { kind }) => ({ ...sum, [kind]: (sum[kind] ?? 0) + 1 }), {})).map(([kind, count]) => `${count} ${kind}`).join(", ");
if (small) {
  const short = (value) => ascii(value ?? "-").slice(0, 60);
  for (const row of rows.slice(1)) {
    const made = row.calls.map((call) => call.replace("bot-", "").replace(".json", "")).join(", ");
    console.log(`${row.kind} | ${row.name} | ${row.error ? `ERROR ${row.error} ${row.issues ?? ""}` : short(row.answer)} | ${made}${row.seen ? ` | seen ${short(row.seen)}` : ""}`);
  }
} else {
  realFs.writeFileSync(fileURLToPath(new URL("./bots_repo_probe.out", import.meta.url)), `${lines.join("\n")}\n`, { flag: "wx" });
}
console.log(`${small ? "small, nothing recorded" : "recorded"}: ${rows.length} rows: ${kinds}`);
