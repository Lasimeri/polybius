// Rows of the original for onboarding/localUsageEvidence.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/local_usage_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/local_usage_probe.mjs record
//
// Every directory of a user is invented and none is opened: the reader of the config file is handed
// in. Every base is in memory: a double stands in the place of DatabaseSync and records the calls.
// Its file is this script, which stat finds and nothing opens. Two cases of the original's test
// file need a base on the disk (rows still in the write-ahead log, a damaged file) and have no row.
// The original's name of the data root is written as @ROOT@, the scratch directory as SCRATCH.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import sqlite from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SCRATCH = "/path/to/polybius-dev/target/t26/probe-scratch/local-usage";
const SCRIPT = fileURLToPath(import.meta.url);
const mask = (text) => text.replaceAll(SCRIPT, "SCRATCH/file").replaceAll(SCRATCH, "SCRATCH").replaceAll("/.zcode/", "/@ROOT@/").replace(/^\.zcode\//, "@ROOT@/");
const rows = [{ kind: "meta", node: process.version }];

let base = { before: [], fail: null };
let calls = [];
const Real = sqlite.DatabaseSync;
const failAt = (step) => {
  if (base.fail === step) throw new Error(`refused at ${step}`);
};
sqlite.DatabaseSync = class extends Real {
  constructor(path, options) {
    calls.push(["open", mask(path), options]);
    failAt("open");
    super(":memory:");
    for (const sql of base.before) super.exec(sql);
  }
  exec(sql) {
    calls.push(["exec", sql]);
    failAt("exec");
    return super.exec(sql);
  }
  prepare(sql) {
    calls.push(["prepare", sql]);
    failAt(sql.includes("sqlite_master") ? "master" : "rows");
    return super.prepare(sql);
  }
  close() {
    calls.push(["close"]);
    return super.close();
  }
};
// syncBuiltinESMExports does not reach node:sqlite: the original's import is resolved to the double.
globalThis.databaseDouble = sqlite.DatabaseSync;
registerHooks({
  resolve: (specifier, context, next) => specifier === "node:sqlite" && context.parentURL?.endsWith("/localUsageEvidence.ts")
    ? { url: "data:text/javascript,export const DatabaseSync = globalThis.databaseDouble;", format: "module", shortCircuit: true }
    : next(specifier, context),
});

const original = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/onboarding/localUsageEvidence.ts");
const attempt = async (work) => {
  try {
    return { value: await work() };
  } catch (error) {
    return { error: { name: error.name, code: error.code ?? null, message: mask(error.message) } };
  }
};

// resolveAgentSessionDbPath
const PLACE = "/invented/place";
const resolve = async (name, env, config, place = PLACE, userConfigPath = undefined) => {
  const read = [];
  const answer = await attempt(() => original.resolveAgentSessionDbPath({
    env: Object.fromEntries(env.map(([key, value]) => [key, value === null ? undefined : value])),
    homedirPath: place,
    userConfigPath,
    readConfigFile: async (path) => {
      read.push(mask(path));
      if (config.text !== undefined) return config.text;
      throw Object.assign(new Error(config.message), { code: config.code });
    },
  }));
  if (typeof answer.value === "string") answer.value = mask(answer.value);
  rows.push({ kind: "resolve", name, env, config, place, userConfigPath: userConfigPath ?? null, read, answer });
};
const ABSENT = { code: "ENOENT", message: "no such file" };
const LONG = "ZCODE_SESSION_DB_PATH";
const SHORT = "ZCODE_SESSION_DB";
const stored = (value) => ({ text: JSON.stringify({ storage: { sessionDbPath: value } }) });

const resolveRows = async () => {
  await resolve("env-absolute", [[LONG, "/invented/custom.sqlite"]], ABSENT);
  await resolve("env-tilde", [[SHORT, "~/session-alt.sqlite"]], ABSENT);
  await resolve("env-both-long-last", [[SHORT, "/invented/a.sqlite"], [LONG, "/invented/b.sqlite"]], ABSENT);
  await resolve("env-both-short-last", [[LONG, "/invented/b.sqlite"], [SHORT, "/invented/a.sqlite"]], ABSENT);
  await resolve("env-relative", [[LONG, "history/session.sqlite"]], ABSENT);
  await resolve("env-later-undefined", [[LONG, "/invented/b.sqlite"], [SHORT, null]], ABSENT);
  await resolve("env-later-empty", [[LONG, "/invented/b.sqlite"], [SHORT, ""]], ABSENT);
  await resolve("env-later-blank", [[LONG, "/invented/b.sqlite"], [SHORT, " \t\n"]], stored("/invented/c.sqlite"));
  await resolve("env-other-names", [["zcode_session_db", "/invented/a"], ["ZCODIUM_SESSION_DB", "/invented/b"], ["SESSION_DB", "/invented/c"]], ABSENT);
  for (const value of ["  ~/a  ", "\u00a0/invented/x\ufeff", "\u0085/invented/x", "~", "~/", "~/x/", "~/../up", "~/a//b/./c", "~other/x", "/invented//a/../b", "./x", "../x", "C:\\x", "/"]) {
    await resolve(`env-value ${JSON.stringify(value)}`, [[LONG, value]], ABSENT);
  }
  for (const place of ["/invented/place/", "/", "", "relative/place", "/invented/../other"]) {
    await resolve(`place ${JSON.stringify(place)}`, [[LONG, "~/a"]], ABSENT, place);
    await resolve(`place-default ${JSON.stringify(place)}`, [], ABSENT, place);
  }
  await resolve("config-absent", [], ABSENT);
  await resolve("config-absent-own-path", [], ABSENT, PLACE, "/invented/elsewhere/config.json");
  await resolve("config-empty-object", [], { text: "{}" });
  await resolve("config-refused", [], { code: "EACCES", message: "read denied" });
  await resolve("config-parent-is-a-file", [], { code: "ENOTDIR", message: "not a directory" });
  for (const value of ["~/data/s.sqlite", "db/rel.sqlite", "/invented/s.sqlite", " ~/s ", "", "  ", null, 5, 0, true, false, {}, { trim: 1 }, [], ["/invented/s"]]) {
    await resolve(`config-value ${JSON.stringify(value)}`, [], stored(value));
  }
  for (const text of ["null", "true", "5", "\"text\"", "[]", "{\"storage\":null}", "{\"storage\":\"text\"}", "{\"storage\":[]}", "{\"storage\":5}", "{\"Storage\":{\"sessionDbPath\":\"/invented/s\"}}", "{\"storage\":{\"sessionDbPath\":\"/invented/a\",\"sessionDbPath\":\"/invented/b\"}}", "{\"storage\":{\"sessionDbPath\":\"/invented/a\"},\"storage\":{}}", " \n{\"storage\":{\"sessionDbPath\":\"/invented/a\"}}\n "]) {
    await resolve(`config-text ${text}`, [], { text });
  }
  for (const text of ["", " ", "{broken json", "{\n  \"storage\": {\n    \"sessionDbPath\": invented\n  }\n}", "{\"storage\":{}", "{\"storage\":{},}", "\ufeff{}", "{} {}", "// note\n{}"]) {
    await resolve(`config-broken ${JSON.stringify(text)}`, [], { text });
  }
};

// hasAnyAgentSessionRow
const session = async (name, before, fail = null, path = SCRIPT) => {
  base = { before, fail };
  calls = [];
  const answer = await attempt(() => original.hasAnyAgentSessionRow(path));
  rows.push({ kind: "session", name, before, fail, path: mask(path), calls, answer });
};
const TABLE = "CREATE TABLE session (id TEXT)";
const sessionRows = async () => {
  await session("two-rows", [TABLE, "INSERT INTO session VALUES ('s0'), ('s1')"]);
  await session("no-row", [TABLE]);
  await session("no-table", ["CREATE TABLE other (a TEXT)"]);
  await session("empty-base", []);
  await session("row-of-null", [TABLE, "INSERT INTO session VALUES (NULL)"]);
  await session("table-in-capitals", ["CREATE TABLE SESSION (id TEXT)", "INSERT INTO session VALUES ('s0')"]);
  await session("a-view", ["CREATE VIEW session AS SELECT 1 AS id"]);
  await session("an-index", ["CREATE TABLE other (a TEXT)", "CREATE INDEX session ON other (a)"]);
  for (const step of ["open", "exec", "master", "rows"]) {
    await session(`refused-${step}`, [TABLE, "INSERT INTO session VALUES ('s0')"], step);
  }
  await session("file-absent", [], null, `${SCRATCH}/none/db.sqlite`);
  await session("parent-is-a-file", [], null, `${SCRIPT}/db.sqlite`);
};

// createHasExistingLocalTask
const check = async (name, tasks, row, directory) => {
  const asked = [];
  const run = original.createHasExistingLocalTask({
    listIndexTasks: async () => {
      asked.push("index");
      if (typeof tasks === "string") throw new Error(tasks);
      return Array.from({ length: tasks }, () => ({}));
    },
    hasAgentSessionRow: async () => {
      asked.push("session");
      if (typeof row === "string") throw new Error(row);
      return row;
    },
    resolveLegacyTaskSessionsDir: () => {
      asked.push("directory");
      if (directory === null) throw new Error("no directory");
      return directory;
    },
  });
  const made = asked.length;
  rows.push({ kind: "check", name, tasks, row, directory: directory === null ? null : mask(directory), made, answer: await attempt(run), asked });
};
const checkRows = async () => {
  await check("index-has-a-task", 1, false, `${SCRATCH}/empty`);
  await check("session-has-a-row", 0, true, `${SCRATCH}/empty`);
  await check("directory-has-files", 0, false, `${SCRATCH}/full`);
  await check("directory-absent", 0, false, `${SCRATCH}/none`);
  await check("directory-empty", 0, false, `${SCRATCH}/empty`);
  await check("directory-is-a-file", 0, false, SCRIPT);
  await check("directory-below-a-file", 0, false, `${SCRIPT}/below`);
  await check("directory-unknown", 0, false, null);
  await check("index-refused", "index db locked", true, `${SCRATCH}/full`);
  await check("session-refused", 0, "session db locked", `${SCRATCH}/full`);
};

mkdirSync(`${SCRATCH}/empty`, { recursive: true });
mkdirSync(`${SCRATCH}/full`, { recursive: true });
writeFileSync(`${SCRATCH}/full/task-2.deleted.json`, "{}");

await resolveRows();
await sessionRows();
await checkRows();

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\bhome\b|\/media\//i.test(line)).length;
if (process.argv[2] === "small") {
  for (const [kind, name] of [["resolve", "env-tilde"], ["resolve", "config-absent"], ["session", "two-rows"], ["session", "parent-is-a-file"], ["check", "directory-below-a-file"]]) {
    console.log(ascii(rows.find((row) => row.kind === kind && row.name === name)));
  }
  console.log(`rows ${rows.length}, leaks ${leaks}`);
} else if (process.argv[2] === "record") {
  const out = fileURLToPath(new URL("./local_usage_probe.out", import.meta.url));
  if (existsSync(out) || leaks > 0) {
    console.log(`not written: exists ${existsSync(out)}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(`rows ${rows.length}, leaks ${leaks}`);
  }
}
