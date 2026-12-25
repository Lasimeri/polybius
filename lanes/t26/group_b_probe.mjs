// Rows of the original for four files of group B: project-catalog/selection-id.ts,
// session/claude-native/jsonLineRecord.ts, zcode-agent/zcodeConfigOptions.ts and
// project-storage/schema.ts (its database is in memory, always).
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_b_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_b_probe.mjs record
//
// Every name is invented; no row holds a path or a time of the machine.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const rows = [{ kind: "meta", node: process.version }];

// project-catalog/selection-id.ts
const { projectSelectionId } = await import(`${SERVICES}/project-catalog/selection-id.ts`);
for (const [hostId, id] of [
  ["local", "p1"], ["", ""], ["a\"b", "c\\d"], ["a,b", "[c]"], ["line\nend", "tab\t"], ["\u0001", "\u007f"],
  ["\u00e9", "\u4e2d"], ["\u2028", "/"],
]) rows.push({ kind: "selection", hostId, id, answer: projectSelectionId({ hostId, id }) });

// session/claude-native/jsonLineRecord.ts
const lines = await import(`${SERVICES}/session/claude-native/jsonLineRecord.ts`);
for (const value of [
  null, true, 0, 1.5, "", " ", "a", " a b ", "\t\n\r\u000b\u000ca\u000c", "\u00a0a\u3000", "\ufeffa\ufeff", "\u2028a\u2029",
  "\u0085a\u0085", "\u200ba\u200b", "\u180ea", "\u1680a\u202f", "\u0000a", [], ["a"], {}, { a: 1 },
]) {
  rows.push({
    kind: "line-value", value, isObject: lines.isObjectRecord(value), text: lines.readTrimmedString(value) ?? null,
  });
}

// zcode-agent/zcodeConfigOptions.ts
const config = await import(`${SERVICES}/zcode-agent/zcodeConfigOptions.ts`);
rows.push({
  kind: "config-constants",
  values: [config.MODEL_CONFIG_ID, config.MODE_CONFIG_ID, config.THOUGHT_LEVEL_CONFIG_ID],
  modes: config.getZCodeAgentAvailableModes(),
});
const first = { providerId: "p1", modelId: "m1" };
const second = { providerId: "p2", modelId: "m/2:free", options: { reasoningLevel: "high" } };
for (const model of [null, first, second, { ...first, options: {} }]) {
  rows.push({ kind: "picker", model, answer: config.formatModelPickerValue(model ?? undefined) });
}
for (const mode of ["plan", "build", "edit", "yolo", "guarded", "auto"]) {
  rows.push({ kind: "mode", mode, answer: config.normalizeAvailableZCodeMode(mode) });
}
const settings = (current, mode = "build", thought = { enabled: false, available: [] }) => ({
  model: { ...(current ? { current } : {}), available: [] }, thoughtLevel: thought, mode: { current: mode },
});
const levels = [{ value: "low", label: "Low" }, { value: "high", label: "High", description: "d" }];
for (const given of [
  settings(), settings(first), settings(second, "guarded"), settings(first, "edit", { enabled: true, available: levels }),
  settings(first, "plan", { enabled: true, current: "high", defaultLevel: "low", available: levels }),
]) rows.push({ kind: "options", settings: given, answer: config.settingsToConfigOptions(given) });
const user = (model) => ({
  info: { role: "user", messageId: "m", sessionId: "s", time: { created: 1 }, agent: "a", ...(model ? { model } : {}) },
  parts: [],
});
const assistant = (model) => ({
  info: {
    role: "assistant", messageId: "m", sessionId: "s", time: { created: 1 }, parentMessageId: "p", agent: "a",
    ...(model ? { model } : {}), path: { cwd: "/w", root: "/w" }, cost: 0,
    tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
  },
  parts: [],
});
for (const [name, messages, current] of [
  ["nothing", [], undefined], ["settings-alone", [], first], ["a-message-wins", [user(second)], first],
  ["the-last-with-a-model", [user(first), assistant(second), user()], undefined],
  ["the-later-of-two", [assistant(second), user(first)], undefined], ["messages-without-one", [user(), assistant()], second],
]) {
  const snapshot = { messages, settings: settings(current) };
  rows.push({ kind: "task-meta", name, ...snapshot, answer: config.formatTaskMetaModelSelectionFromSnapshot(snapshot) });
}

// project-storage/schema.ts
const schema = await import(`${SERVICES}/project-storage/schema.ts`);
rows.push({
  kind: "schema-constants",
  sql: schema.PROJECT_SCHEMA_SQL,
  columns: Object.entries(schema.TASK_PROJECT_COLUMNS),
  tables: [...schema.PROJECT_MIGRATION_TABLES],
});
const TASKS = "CREATE TABLE tasks (id TEXT, archived INTEGER, deleted INTEGER)";
const bases = [
  ["empty", []],
  ["tasks", [TASKS, "INSERT INTO tasks VALUES ('t1',0,0)"]],
  ["tasks-with-some-columns", ["CREATE TABLE tasks (id TEXT, archived INTEGER, deleted INTEGER, host_id TEXT, cli_title INTEGER)"]],
  ["tasks-with-a-column-in-capitals", ["CREATE TABLE tasks (id TEXT, archived INTEGER, deleted INTEGER, HOST_ID TEXT)"]],
  ["tasks-without-archived", ["CREATE TABLE tasks (id TEXT, deleted INTEGER)"]],
  ["automations", ["CREATE TABLE automations (id TEXT)"]],
  ["off-peak", ["CREATE TABLE off_peak_tasks (id TEXT, project_id TEXT)"]],
  ["all-three", [TASKS, "CREATE TABLE automations (id TEXT)", "CREATE TABLE off_peak_tasks (id TEXT)"]],
  ["hosts-without-membership", ["CREATE TABLE hosts (host_id TEXT PRIMARY KEY, kind TEXT NOT NULL)", "INSERT INTO hosts VALUES ('h1','local')"]],
  ["tasks-is-a-view", ["CREATE TABLE other (id TEXT)", "CREATE VIEW tasks AS SELECT id FROM other"]],
];
const master = (db) => db.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid").all()
  .map((row) => [row.type, row.name, row.tbl_name, row.sql]);
const attempt = (db) => {
  try {
    schema.addProjectSchema(db);
    return null;
  } catch (error) {
    return error.message;
  }
};
for (const [name, before] of bases) {
  const db = new DatabaseSync(":memory:");
  for (const sql of before) db.exec(sql);
  const error = attempt(db);
  const after = master(db);
  const secondError = attempt(db);
  rows.push({
    kind: "schema", name, before, error, master: after,
    second: { error: secondError, same: JSON.stringify(master(db)) === JSON.stringify(after) },
    exists: ["tasks", "TASKS", "hosts", "idx_projects_host_name", "", "x' OR '1'='1"]
      .map((table) => [table, schema.tableExists(db, table)]),
  });
  db.close();
}

const ascii = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const out = new URL("group_b_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const kind of ["selection", "line-value", "picker", "mode", "task-meta"]) {
    const row = rows.filter((it) => it.kind === kind).at(-1);
    console.log(kind, ascii(row.answer ?? [row.isObject, row.text]));
  }
  for (const row of rows.filter((it) => it.kind === "schema")) {
    console.log(row.name, row.error, row.master.length, JSON.stringify(row.second), JSON.stringify(row.exists.map(([, it]) => it)));
  }
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
