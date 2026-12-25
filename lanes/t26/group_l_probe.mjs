// Rows of the original for two files of group L: session/tasksDatabase/schema-v1.ts and
// session/tasksDatabase/source-server-schema-v5.ts. Every database is in memory, always.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_l_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/group_l_probe.mjs record
//
// Every name, path and key is invented; the clock is the probe's own. A value of a base is written
// as SQLite's quote() writes it, so that 2, 2.0 and '2' stay apart.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";

await import("../t23/node_ts_hooks.mjs");
const TASKS_DATABASE = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/session/tasksDatabase";
const NOW = 1_700_000_000_000;
Date.now = () => NOW;
const rows = [{ kind: "meta", node: process.version }];

const master = (db) => db.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid").all()
  .map((row) => [row.type, row.name, row.tbl_name, row.sql]);

// session/tasksDatabase/schema-v1.ts
const schema = await import(`${TASKS_DATABASE}/schema-v1.ts`);
for (const name of ["TASK_INDEX_SCHEMA", "AUTOMATION_SCHEMA", "OFF_PEAK_SCHEMA"]) {
  const db = new DatabaseSync(":memory:");
  db.exec(schema[name]);
  const once = master(db);
  db.exec(schema[name]);
  rows.push({ kind: "schema-v1", name, sql: schema[name], once, same: JSON.stringify(master(db)) === JSON.stringify(once) });
  db.close();
}

// session/tasksDatabase/source-server-schema-v5.ts
const { SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT, adoptSourceServerWorkspaceSchema } = await import(`${TASKS_DATABASE}/source-server-schema-v5.ts`);
rows.push({ kind: "checksum-input", texts: SOURCE_SERVER_SCHEMA_CHECKSUM_INPUT });
const dump = (db) => ({
  master: master(db),
  tables: db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY rowid").all().map(({ name }) => {
    const columns = db.prepare(`PRAGMA table_info("${name}")`).all().map((column) => column.name);
    const quoted = columns.map((column, at) => `quote("${column}") AS c${at}`).join(", ");
    return [name, db.prepare(`SELECT ${quoted} FROM "${name}" ORDER BY rowid`).all().map((row) => Object.values(row))];
  }),
});
const attempt = (db) => {
  try {
    adoptSourceServerWorkspaceSchema(db);
    return null;
  } catch (error) {
    return error.message;
  }
};
const adopt = (name, before) => {
  const db = new DatabaseSync(":memory:");
  for (const sql of before) db.exec(sql);
  const error = attempt(db);
  const after = dump(db);
  const second = attempt(db);
  rows.push({ kind: "adopt", name, before, now: NOW, error, after, second: { error: second, same: JSON.stringify(dump(db)) === JSON.stringify(after) } });
  db.close();
};
const versions = (value, type = "INTEGER") => [
  `CREATE TABLE workspace_migration_schema_version (schema_name TEXT PRIMARY KEY, version ${type}, updated_at INTEGER NOT NULL)`,
  `INSERT INTO workspace_migration_schema_version VALUES ('workspace-migration', ${value}, 5)`,
];
const LEDGER = [
  "migration_id TEXT PRIMARY KEY", "path TEXT", "canonical_key TEXT", "variant_keys_json TEXT", "status TEXT", "task_backup_path TEXT",
  "session_backup_path TEXT", "error TEXT", "created_at", "updated_at",
];
const LEDGER_MORE = ["phase", "abandoned_at", "abandoned_trigger", "abandoned_activity_json", "session_db_generation"];
const ledger = (more) => `CREATE TABLE workspace_migration_ledger (${[...LEDGER, ...more].join(", ")})`;
const CONFLICTS = ["migration_id TEXT", "path TEXT", "task_id TEXT", "source_key TEXT", "canonical_key TEXT", "reason TEXT", "created_at INTEGER"];
const CONFLICTS_MORE = ["conflict_kind", "conflict_key", "relative_path"];
const conflicts = (more) => `CREATE TABLE workspace_migration_conflicts (${[...CONFLICTS, ...more].join(", ")})`;
const put = (table, values) => `INSERT INTO ${table} (${Object.keys(values).join(", ")}) VALUES (${Object.values(values).join(", ")})`;
const entry = (id, values = {}) => put("workspace_migration_ledger", {
  migration_id: `'${id}'`, path: `'/w/${id}'`, canonical_key: "'k'", variant_keys_json: "'[]'", status: "'running'",
  task_backup_path: "'/b/t'", session_backup_path: "NULL", error: "NULL", created_at: 1, updated_at: 2, ...values,
});
const conflict = (id, values = {}) => put("workspace_migration_conflicts", {
  migration_id: `'${id}'`, path: "'/w'", task_id: `'t-${id}'`, source_key: "'s'", canonical_key: "'k'", reason: "'r'", created_at: 3, ...values,
});
const MORE_VALUES = {
  phase: "'task-db-merged'", abandoned_at: 7, abandoned_trigger: "'user'", abandoned_activity_json: "'{\"a\":1}'", session_db_generation: "'g1'",
  conflict_kind: "'config-file'", conflict_key: "'c1'", relative_path: "'a/b'",
};
const pick = (names) => Object.fromEntries(names.map((name) => [name, MORE_VALUES[name]]));

adopt("empty", []);
adopt("another-table", ["CREATE TABLE own (id TEXT)", "INSERT INTO own VALUES ('kept')"]);
for (const value of ["-1", "0", "1", "2", "3", "4", "10", "3.5", "2.5", "'abc'", "'0x10'", "'Infinity'", "''", "x'05'", "x'02'", "NULL", "1152921504606846976"]) {
  adopt(`version ${value} alone`, versions(value));
}
for (const value of ["'2'", "'3'", "'4'"]) adopt(`version ${value} as text`, versions(value, "TEXT"));
adopt("the version of another schema", [versions("4")[0], "INSERT INTO workspace_migration_schema_version VALUES ('other', 4, 5)"]);
adopt("a version table without version", ["CREATE TABLE workspace_migration_schema_version (schema_name TEXT PRIMARY KEY, updated_at INTEGER)"]);
for (const version of ["2", "3"]) {
  for (const more of [[], ["session_db_generation"], LEDGER_MORE]) {
    adopt(`version ${version}, ledger with ${more.length}`, [...versions(version), ledger(more), entry("m1", pick(more))]);
    adopt(`version ${version}, both, ledger with ${more.length}`, [
      ...versions(version), ledger(more), conflicts(CONFLICTS_MORE), entry("m1", pick(more)), conflict("m1", pick(CONFLICTS_MORE)),
    ]);
  }
}
for (const more of [[], ...LEDGER_MORE.map((name) => [name]), LEDGER_MORE]) {
  adopt(`ledger with ${more.join(" ") || "none"}`, [ledger(more), entry("m1", pick(more)), entry("m2")]);
}
for (let mask = 0; mask < 8; mask += 1) {
  const more = CONFLICTS_MORE.filter((_, at) => mask & (1 << at));
  adopt(`conflicts with ${more.join(" ") || "none"}`, [conflicts(more), conflict("m1", pick(more)), conflict("m2", pick(more))]);
}
const STATUSES = ["running", "completed", "failed", "abandoned"];
const ERRORS = ["NULL", "'workspace-task-identity-conflict'", "'workspace-config-file-conflict'", "'other'"];
const states = (phases) => STATUSES.flatMap((status) => ERRORS.flatMap((error) => phases.map((phase) => ({
  status: `'${status}'`, error, ...(phase === undefined ? {} : { phase }),
}))));
adopt("every state without phase", [ledger([]), ...states([undefined]).map((values, at) => entry(`m${at}`, values))]);
adopt("every state with phase", [ledger(["phase"]), ...states(["NULL", "'backups-created'"]).map((values, at) => entry(`m${at}`, values))]);
adopt("a phase of no list", [ledger(["phase"]), entry("m1", { phase: "'odd'" })]);
adopt("a completed one with a phase of no list", [ledger(["phase"]), entry("m1", { phase: "'odd'", status: "'completed'" })]);
adopt("a status of no list", [ledger([]), entry("m1"), entry("m2", { status: "'odd'" })]);
adopt("a ledger row without path", [ledger([]), entry("m1", { path: "NULL" })]);
adopt("values of every type", [ledger(LEDGER_MORE), entry("m1", { created_at: "1.5", updated_at: "'text'", abandoned_at: "x'00ff'", session_db_generation: 9 })]);
adopt("a conflict without task", [conflicts([]), conflict("m1", { task_id: "NULL" })]);
adopt("a kind of no list", [conflicts(["conflict_kind"]), conflict("m1", { conflict_kind: "'odd'" })]);
adopt("two conflicts of one key", [conflicts([]), conflict("m1"), conflict("m1")]);
adopt("both, whole", [
  ledger(LEDGER_MORE), conflicts(CONFLICTS_MORE), entry("m1", pick(LEDGER_MORE)), entry("m2"), conflict("m1", pick(CONFLICTS_MORE)), conflict("m2", { conflict_kind: "'task-identity'", conflict_key: "'c2'" }),
]);
adopt("both, a conflict that is refused", [ledger([]), conflicts([]), entry("m1"), conflict("m1", { task_id: "NULL" })]);
adopt("version 1 with both", [...versions("1"), ledger([]), conflicts([]), entry("m1"), conflict("m1")]);
adopt("a staged table is there", ["CREATE TABLE workspace_migration_ledger_v2 (id TEXT)"]);
adopt("the index is there", [ledger([]), "CREATE INDEX idx_workspace_migration_ledger_status_path ON workspace_migration_ledger(status, path)", entry("m1")]);
adopt("a ledger in capitals", ["CREATE TABLE WORKSPACE_MIGRATION_LEDGER (id TEXT)"]);
adopt("a phase in capitals", [ledger(["PHASE"]), entry("m1", { PHASE: "'task-db-merged'" })]);
adopt("aliases are kept", [
  "CREATE TABLE workspace_alias (path TEXT PRIMARY KEY, canonical_key TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
  "INSERT INTO workspace_alias VALUES ('/a', 'k', 1, 2)",
]);
adopt("an alias table of another form", ["CREATE TABLE workspace_alias (path TEXT)"]);

const ascii = (value) => JSON.stringify(value).replace(
  /[\u007f-\uffff]/g,
  (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
);
const out = new URL("group_l_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const row of rows.filter((it) => it.kind === "schema-v1")) console.log(row.name, row.sql.length, row.once.length, row.same);
  for (const row of rows.filter((it) => it.kind === "adopt")) {
    console.log(row.name, "|", row.error, "|", row.after.tables.map(([name, held]) => `${name.replace("workspace_", "")}:${held.length}`).join(" "), "|", row.second.error, row.second.same);
  }
  console.log(ascii(rows.find((it) => it.name === "both, whole").after.tables));
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map(ascii).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
