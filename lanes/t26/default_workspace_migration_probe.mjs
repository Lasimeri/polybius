// Rows of the original for project-storage/default-workspace/migration.ts, run whole over a base in
// memory. node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/default_workspace_migration_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/default_workspace_migration_probe.mjs record
//
// Every base is ":memory:" and no file is opened. The row `meta` holds the text of the statement.
// A row of the kind `case` holds how its base was made: `tables` ran, then the original's
// addProjectSchema, then `seed`. `before` and `after` hold every column of every row (`after` is null
// when nothing changed; a BLOB is {"blob": its bytes in hex}). `statements` lists the calls that
// reached the base in their order (each all and run), each as its text and its bound values; `fails`
// lists those, counted from 1, that threw instead of running. `clock` counts the questions to the
// clock, and `clockAt` holds how many calls had reached the base at each.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/project-storage/default-workspace/migration.ts`);
const { addProjectSchema } = await import(`${SERVICES}/project-storage/schema.ts`);

const TASKS = `CREATE TABLE tasks (workspace_key TEXT NOT NULL, workspace_path TEXT NOT NULL, task_id TEXT NOT NULL,
 title TEXT NOT NULL, title_overridden INTEGER NOT NULL DEFAULT 0, task_status TEXT, deleted INTEGER NOT NULL DEFAULT 0,
 archived INTEGER NOT NULL DEFAULT 0, created_at INTEGER, updated_at INTEGER, PRIMARY KEY(workspace_key, task_id));`;
const JOURNAL = "CREATE TABLE schema_migration (id TEXT PRIMARY KEY, applied_at INTEGER);";
const TABLES = [TASKS, JOURNAL];
const DUMPED = ["hosts", "projects", "project_roots", "tasks", "schema_migration"];
const ROOT = "/work/.zcode/workspace/default";
const REMOTE = "remote:ssh:box.test:22:kim";
const NOW = 5000;

const quoted = (value) => (value === null ? "NULL" : typeof value === "number" ? `${value}` : value.startsWith("X'") ? value : `'${value}'`);
const insert = (table, row) => `INSERT INTO ${table}(${Object.keys(row).join(",")}) VALUES(${Object.values(row).map(quoted).join(",")});`;
const root = (id, path, position = 0) => insert("project_roots", { project_id: id, root_path: path, position, is_primary: position === 0 ? 1 : 0 });
const project = (id, more = {}, path = ROOT) => [
  insert("projects", { project_id: id, host_id: "local", name: `name ${id.replaceAll("'", "")}`, position: 0, created_at: 100, updated_at: 100, ...more }),
  root(id, path),
];
const task = (id, projectId, more = {}) =>
  insert("tasks", { workspace_key: ROOT, workspace_path: ROOT, task_id: id, title: `title ${id}`, created_at: 1, updated_at: 2, host_id: "local", project_id: projectId, ...more });
const HOSTS = [insert("hosts", { host_id: "local", kind: "local" }), insert("hosts", { host_id: REMOTE, kind: "ssh", position: 7 })];
const APPLIED = insert("schema_migration", { id: "0005_projects", applied_at: 1000 });
const BASE = [...HOSTS, APPLIED];
const FULL = [
  ...BASE,
  ...project("p1", { pinned: 1, pinned_at: 9 }),
  ...project("p2", {}, "/work/a"),
  task("t1", "p1", { archived: 1, sort_order: 3, cli_title: "title t1", cli_updated_at: 8, root_path: ROOT, execution_directories: "[]" }),
  task("t2", "p1", { deleted: 1, handoff_pending: 9 }),
  task("t3", "p1", { host_id: REMOTE }),
  task("t4", "p1", { host_id: null }),
  task("t5", "p2"),
  task("t6", null),
];
const TWO = [...BASE, ...project("p1"), ...project("p2", { created_at: 200, updated_at: 200 }, "/other/.zcode/workspace/default"), task("t1", "p1"), task("t2", "p2")];

const cases = [];
const add = (name, seed, more = {}) => cases.push({ name, tables: TABLES, seed, host: null, fails: [], ...more });
const one = (name, more, path) => add(name, [...BASE, ...project("p1", more, path), task("t1", "p1")]);

const small = () => {
  add("full", FULL);
  add("full-fails-at-3", FULL, { fails: [3] });
  add("id-is-a-blob", [...BASE, ...project("X'7031'"), ...project("112,49", {}, "/work/a"), task("t1", "112,49"), task("t2", "X'7031'")]);
};
const rest = () => {
  add("no-project", BASE);
  add("two", TWO);
  for (const at of [1, 2, 4, 5]) add(`two-fails-at-${at}`, TWO, { fails: [at] });
  add("host-local-given", FULL, { host: "local" });
  add("host-empty", FULL, { host: "" });
  add("host-remote-given", [...BASE, ...project("p1", { host_id: REMOTE }), ...project("p2"), task("t1", "p1", { host_id: REMOTE }), task("t2", "p1"), task("t3", "p2")], { host: REMOTE });
  one("project-of-another-host", { host_id: REMOTE });
  one("deleted", { deleted: 1, deleted_at: 7 });
  one("name-overridden", { name_overridden: 1 });
  one("edited", { updated_at: 101 });
  one("created-at-the-migration", { created_at: 1000, updated_at: 1000 });
  one("created-behind-the-migration", { created_at: 1001, updated_at: 1001 });
  add("two-roots", [...BASE, ...project("p1"), root("p1", "/work/a", 1), task("t1", "p1")]);
  add("two-roots-both-default", [...BASE, ...project("p1"), root("p1", "/other/.zcode/workspace/default", 1), task("t1", "p1")]);
  add("no-root", [...BASE, project("p1")[0], task("t1", "p1")]);
  one("path-with-backslashes", {}, "C:\\work\\.zcode\\workspace\\default");
  one("path-at-the-root", {}, "/.zcode/workspace/default");
  one("path-without-a-front", {}, ".zcode/workspace/default");
  one("path-with-a-slash-behind", {}, `${ROOT}/`);
  one("path-below-it", {}, `${ROOT}/a`);
  one("path-in-capitals", {}, "/work/.ZCODE/workspace/default");
  one("path-of-the-present-root", {}, "/work/.zcodium/workspace/default");
  one("path-of-a-longer-name", {}, "/work/x.zcode/workspace/default");
  add("journal-without-the-migration", [...HOSTS, insert("schema_migration", { id: "0001_projects", applied_at: 1000 }), ...project("p1"), task("t1", "p1")]);
  add("no-journal", [...HOSTS, ...project("p1"), task("t1", "p1")], { tables: [TASKS] });
  const bare = [...BASE, ...project("p1")];
  add("no-tasks", bare, { tables: [JOURNAL] });
  add("no-tasks-and-no-candidate", BASE, { tables: [JOURNAL] });
  add("tasks-without-the-column", [...bare, TASKS], { tables: [JOURNAL] });
  add("projects-without-deleted-at", [...FULL, "ALTER TABLE projects DROP COLUMN deleted_at;"]);
};

const plain = (value) => (value instanceof Uint8Array ? { blob: Buffer.from(value).toString("hex") } : value);
const dump = (db) => {
  const answer = {};
  for (const table of DUMPED) {
    if (db.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?").get(table) === undefined) continue;
    answer[table] = db.prepare(`SELECT * FROM ${table} ORDER BY rowid`).all()
      .map((row) => Object.fromEntries(Object.entries(row).map(([key, value]) => [key, plain(value)])));
  }
  return answer;
};

/** The base with every call logged; those of `fails` throw before they reach it. */
const counted = (db, fails) => {
  const calls = [];
  const step = (sql, values, run) => {
    calls.push([sql, values.map(plain)]);
    if (fails.includes(calls.length)) throw new Error(`planted ${calls.length}`);
    return run();
  };
  const prepare = (sql) => {
    const statement = db.prepare(sql);
    return {
      all: (...values) => step(sql, values, () => statement.all(...values)),
      run: (...values) => step(sql, values, () => statement.run(...values)),
    };
  };
  return { door: { prepare }, calls };
};

const rowOf = (entry) => {
  const db = new DatabaseSync(":memory:");
  for (const sql of entry.tables) db.exec(sql);
  addProjectSchema(db);
  for (const sql of entry.seed) db.exec(sql);
  const before = dump(db);
  const { door, calls } = counted(db, entry.fails);
  const clockAt = [];
  const now = () => {
    clockAt.push(calls.length);
    return NOW;
  };
  let error = null;
  try {
    original.migrateDefaultWorkspaceTasks(door, { now, ...(entry.host === null ? {} : { hostId: entry.host }) });
  } catch (thrown) {
    error = thrown.message;
  }
  const after = dump(db);
  db.close();
  const same = JSON.stringify(before) === JSON.stringify(after);
  return { kind: "case", ...entry, now: NOW, statements: calls, clock: clockAt.length, clockAt, error, before, after: same ? null : after };
};

const mode = process.argv[2];
small();
if (mode === "small") {
  for (const row of cases.map(rowOf)) {
    const projects = (row.after?.projects ?? []).map((entry) => `${JSON.stringify(entry.project_id)}:${entry.deleted}:${entry.updated_at}`).join(" ");
    const tasks = (row.after?.tasks ?? []).map((entry) => `${entry.task_id}:${JSON.stringify(entry.project_id)}`).join(" ");
    console.log(row.name, "calls", row.statements.length, "clock", row.clockAt.join(), "error", row.error, "projects", projects, "tasks", tasks);
  }
} else if (mode === "record") {
  rest();
  const meta = { kind: "meta", node: process.version, sql: original.DEFAULT_WORKSPACE_CANDIDATES_SQL, cases: cases.length };
  const rows = [meta, ...cases.map(rowOf)];
  const out = fileURLToPath(new URL("./default_workspace_migration_probe.out", import.meta.url));
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  const names = new Set(cases.map((entry) => entry.name));
  if (existsSync(out) || /[^\n -~]/.test(text) || names.size !== cases.length) {
    console.log("REFUSED: the record stands, a character outside ASCII, or a name twice");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length, "cases", cases.length, "bytes", text.length);
}
