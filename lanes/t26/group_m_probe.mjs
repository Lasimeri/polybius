// Rows of the original for group M: setting/settingsWriteQueue.ts, subagents/subagentModelSelection.ts,
// subagents/subagentStorage.ts and task-groups/migration-v6.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_m_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_m_probe.mjs record
//
// Every place is invented and none is opened: the config file's reader and the working directory
// are doubles, and the reader records its calls. The one base is in memory. The original's names of
// the data root and of a project's directory are written as @ROOT@ and @PROJECT@.
import { createHash } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./group_m_probe.out", import.meta.url));
const taken = existsSync(out);
let config = null;
let read = [];
globalThis.readFileDouble = async (path, encoding) => {
  read.push([path, encoding]);
  if (config === null) throw new Error("refused");
  return config;
};
registerHooks({
  resolve: (specifier, context, next) => specifier === "node:fs/promises" && context.parentURL?.endsWith("/subagentStorage.ts")
    ? { url: "data:text/javascript,export const readFile = globalThis.readFileDouble;", format: "module", shortCircuit: true }
    : next(specifier, context),
});
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const queue = await import(`${SERVICES}/setting/settingsWriteQueue.ts`);
const { normalizeSubagentModelSelection } = await import(`${SERVICES}/subagents/subagentModelSelection.ts`);
const storage = await import(`${SERVICES}/subagents/subagentStorage.ts`);
const { TASK_GROUP_ADMISSIONS_SQL } = await import(`${SERVICES}/task-groups/migration-v6.ts`);
const rows = [{ kind: "meta", node: process.version }];
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// setting/settingsWriteQueue.ts
const LIMIT = "ZCODE_SETTING_WRITE_QUEUE_TIMEOUT_MS";
for (const value of [null, "", "  ", "5000", " 5000 ", "0", "-1", "1.5", "0.5", "1e3", "0x10", "abc", "10s", "Infinity", "NaN", "1e10", "1e400", "\u00a07\ufeff"]) {
  if (value === null) delete process.env[LIMIT];
  else process.env[LIMIT] = value;
  rows.push({ kind: "limit", value, limit: queue.getSettingsWriteQueueTimeoutMs() });
}
const temp = queue.buildSettingsTempFile("/invented/setting.json");
rows.push({ kind: "temp", form: new RegExp(`^/invented/setting\\.json\\.tmp-${process.pid}-\\d{13}-[0-9a-f]{1,14}$`).test(temp) });

process.removeAllListeners("warning");
// `before` and `after` are the update's waits in front of and behind its commit, "long" is above
// the limit; the events are written in their order, the caller's answer beside them.
const wait = { none: 0, long: 200 };
const scenario = async (name, { limit = "50", before = "none", commit = true, after = "none", fail = false }) => {
  process.env[LIMIT] = limit;
  const events = [];
  const answer = await queue.withSettingsWriteQueueTimeout(async (enterCommitPhase) => {
    events.push("run");
    if (before !== "none") await sleep(wait[before]);
    if (commit) {
      enterCommitPhase();
      events.push("enter");
    }
    if (after !== "none") await sleep(wait[after]);
    events.push("end");
    if (fail) throw new Error("the update failed");
  }, () => events.push("expire")).then(() => null, (error) => error.message);
  await sleep(300);
  rows.push({ kind: "queue", name, limit, before, commit, after, fail, answer, events });
};
await scenario("quick", {});
await scenario("quick-without-a-commit", { commit: false });
await scenario("fails", { fail: true });
await scenario("fails-without-a-commit", { commit: false, fail: true });
await scenario("too-long-before-the-commit", { before: "long" });
await scenario("too-long-without-a-commit", { before: "long", commit: false });
await scenario("too-long-and-fails", { before: "long", fail: true });
await scenario("long-after-the-commit", { after: "long" });
await scenario("long-after-the-commit-and-fails", { after: "long", fail: true });
await scenario("limit-above-the-timers-range", { limit: "1e10", before: "long" });
await scenario("limit-below-one", { limit: "0.5", before: "long" });

// subagents/subagentModelSelection.ts
const select = (name, selection) => {
  let answer;
  try {
    answer = { value: normalizeSubagentModelSelection(selection) ?? null };
  } catch (error) {
    answer = { error: { name: error.name, message: error.message } };
  }
  rows.push({ kind: "selection", name, selection: selection ?? null, answer });
};
const chosen = { providerId: "one", modelId: "alpha" };
select("none", undefined);
select("plain", chosen);
select("blanks", { providerId: " one ", modelId: "\talpha\n" });
select("empty-options", { ...chosen, options: {} });
select("level", { ...chosen, options: { reasoningLevel: "high" } });
select("level-with-blanks", { ...chosen, options: { reasoningLevel: " high " } });
select("empty-level", { ...chosen, options: { reasoningLevel: "" } });
select("blank-level", { ...chosen, options: { reasoningLevel: "  " } });
select("empty-provider", { ...chosen, providerId: "" });
select("blank-model", { ...chosen, modelId: "  " });
select("both-empty", { providerId: "", modelId: "" });

// subagents/subagentStorage.ts
process.cwd = () => "/invented/cwd";
const mask = (path) => path.replaceAll("/.zcodium", "/@ROOT@").replaceAll("/.zcode/", "/@PROJECT@/");
const place = async (name, { homeDir, env = { HOME: "/invented/user" }, text = null }) => {
  for (const key of ["HOME", "USERPROFILE"]) {
    if (env[key] === undefined) delete process.env[key];
    else process.env[key] = env[key];
  }
  config = text;
  read = [];
  const options = homeDir === undefined ? undefined : { homeDir };
  const answer = {
    user: mask(storage.resolveUserHomeDir(options)),
    root: mask(await storage.resolveZCodeStorageRoot(options)),
    agents: mask(await storage.resolveUserSubagentRoot(options)),
    state: mask(await storage.resolveSubagentStateFile(options)),
  };
  const asked = read.map(([path, encoding]) => [mask(path), encoding]);
  rows.push({ kind: "storage", name, homeDir: homeDir ?? null, env, text, answer, read: asked });
};
const dir = (value) => JSON.stringify({ storage: { dir: value } });
await place("environment", {});
await place("environment-with-blanks", { env: { HOME: " /invented/user " } });
await place("second-variable", { env: { HOME: " ", USERPROFILE: " /invented/profile " } });
await place("both-variables", { env: { HOME: "/invented/user", USERPROFILE: "/invented/profile" } });
await place("handed-in", { homeDir: "/invented/given" });
await place("handed-in-with-blanks", { homeDir: " /invented/given " });
await place("handed-in-blank", { homeDir: "  " });
await place("handed-in-empty", { homeDir: "" });
await place("handed-in-relative", { homeDir: "given" });
await place("config-of-the-place-handed-in", { homeDir: "/invented/given", text: dir("~/data") });
for (const value of ["~/data", " ~/data ", "~/", "~", "/invented/data/", "/invented/a/../b", "data", "./data", "../data", "", "  ", null, 5, ["~/data"], {}]) {
  await place(`dir ${JSON.stringify(value)}`, { text: dir(value) });
}
for (const text of ["", "{", "null", "[]", "5", "\"text\"", "{}", "{\"storage\":null}", "{\"storage\":[]}", "{\"storage\":\"~/data\"}", "\ufeff{\"storage\":{\"dir\":\"~/data\"}}"]) {
  await place(`text ${JSON.stringify(text)}`, { text });
}
for (const path of ["/invented/w", "/invented/w/", "w", "", "/invented/w/../v"]) {
  rows.push({ kind: "workspace", path, answer: mask(storage.resolveWorkspaceSubagentRoot(path)) });
}
for (const path of ["~/a", "~/../a", "~", "a", "/a/../b", "/a/", ""]) {
  rows.push({ kind: "path", path, answer: storage.resolveConfigPath(path, { homeDir: "/invented/given" }) });
}

// task-groups/migration-v6.ts
const db = new DatabaseSync(":memory:");
db.exec(TASK_GROUP_ADMISSIONS_SQL);
db.exec(TASK_GROUP_ADMISSIONS_SQL);
// The checksum as session/tasksDatabase/migrations.ts makes it of its list of texts.
const checksum = createHash("sha256").update(JSON.stringify([TASK_GROUP_ADMISSIONS_SQL])).digest("hex");
rows.push({ kind: "admissions", sql: TASK_GROUP_ADMISSIONS_SQL, checksum, tables: db.prepare("SELECT sql FROM sqlite_master WHERE type = 'table'").all().map(({ sql }) => sql) });
db.close();

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
if (process.argv[2] === "small") {
  for (const [kind, name] of [["limit"], ["temp"], ["queue", "too-long-before-the-commit"], ["queue", "long-after-the-commit"], ["queue", "limit-above-the-timers-range"], ["selection", "both-empty"], ["selection", "blank-level"], ["storage", "environment"], ["storage", "dir \"data\""], ["workspace"], ["path"], ["admissions"]]) {
    console.log(ascii(rows.find((row) => row.kind === kind && row.name === name)));
  }
  console.log(`rows ${rows.length}, leaks ${leaks}`);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(`rows ${rows.length}, leaks ${leaks}`);
  }
}
