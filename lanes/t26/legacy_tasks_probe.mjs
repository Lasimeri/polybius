// Rows of the original for project-storage/legacy-tasks.ts, run whole over a base in memory.
// node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/legacy_tasks_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/legacy_tasks_probe.mjs record
//
// Every base is ":memory:" and no file is opened. A row of the kind `base` holds how a base was made,
// so that a test can do the same: `tables` made the old tables, then the original's
// addProjectSchema ran when `project` is true, then `seed`, then `before` was read. A row of the
// kind `case` names its base by number and holds each of `calls` with its answer, then `after` (null
// when `same`: every column of every row as before). `statements` lists the calls that reached the
// base in their order (each exec, run, all and get), each as the number of a `text` row and the
// bound values; `fails` lists those, counted from 1, that threw instead of running.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/project-storage/legacy-tasks.ts`);
const { addProjectSchema } = await import(`${SERVICES}/project-storage/schema.ts`);

const TASKS = `CREATE TABLE tasks (workspace_key TEXT NOT NULL, workspace_path TEXT NOT NULL, task_id TEXT NOT NULL,
 title TEXT NOT NULL, title_overridden INTEGER NOT NULL DEFAULT 0, task_status TEXT, deleted INTEGER NOT NULL DEFAULT 0,
 archived INTEGER NOT NULL DEFAULT 0, created_at INTEGER, updated_at INTEGER, PRIMARY KEY(workspace_key, task_id));`;
const definitions = (name) => `CREATE TABLE ${name} (id TEXT PRIMARY KEY, workspace_key TEXT, workspace_path TEXT, prompt TEXT);`;
const WHOLE = [TASKS, definitions("automations"), definitions("off_peak_tasks")];
const DUMPED = ["hosts", "projects", "project_roots", "tasks", "automations", "off_peak_tasks"];
const REMOTE = "remote:ssh:box.test:22:kim";

const task = (id, path, more = {}) => {
  const row = { workspace_key: path, workspace_path: path, task_id: id, title: `title ${id}`, created_at: 100, updated_at: 200, ...more };
  return insert("tasks", row);
};
const definition = (table, id, path, more = {}) =>
  insert(table, { id, workspace_key: path, workspace_path: path, prompt: `prompt ${id}`, ...more });
const quoted = (value) => (value === null ? "NULL" : typeof value === "number" ? `${value}` : `'${value}'`);
const insert = (table, row) => `INSERT INTO ${table}(${Object.keys(row).join(",")}) VALUES(${Object.values(row).map(quoted).join(",")});`;
const project = (id, host, root, deleted = 0) => [
  insert("projects", { project_id: id, host_id: host, name: `name ${id}`, position: 0, deleted, created_at: 1, updated_at: 1 }),
  insert("project_roots", { project_id: id, root_path: root, position: 0, is_primary: 1 }),
];
const PROJECTS = [
  insert("hosts", { host_id: "local", kind: "local", position: 0, target_json: "{}" }),
  insert("hosts", { host_id: REMOTE, kind: "ssh", position: 7 }),
  ...project("p1", "local", "/work/a"),
  ...project("p2", "local", "/work/dup"),
  ...project("p3", "local", "/work/dup"),
  ...project("p4", "local", "/work/gone", 1),
  ...project("p5", REMOTE, "/srv/x"),
];
const RICH = [
  ...PROJECTS,
  task("t1", "/work/a", { task_status: "completed" }),
  task("t2", "/work/a", { task_status: "error" }),
  task("t3", "/work/a", { task_status: "interrupted" }),
  task("t4", "/work/a", { task_status: "running", archived: 1 }),
  task("t5", "/work/a", { title_overridden: 1 }),
  task("t6", "/work/a", { deleted: 1 }),
  task("t7", "/work/none", { title_overridden: 1, deleted: 1, handoff_pending: 4 }),
  task("t8", "/work/dup"),
  task("t9", "/srv/x", { workspace_key: `${REMOTE}:/srv/x` }),
  task("t10", "/work/gone", { workspace_key: "remote:wsl:deb:/work/gone" }),
  task("t11", "/work/a", { project_id: "p9" }),
  task("t12", "/work/a", { project_id: "" }),
  task("t13", "/work/a", { host_id: "local", deleted: 1, cli_deleted: 0 }),
  task("t14", "/work/a", { host_id: "local", deleted: 1, cli_deleted: 1 }),
  task("t15", "/work/a", { host_id: "local", title_overridden: 1, cli_title: "title t15", cli_title_source: "custom" }),
  task("t16", "/work/a", { host_id: "local", title_overridden: 1, cli_title: "older", cli_title_source: "custom" }),
  task("t17", "/work/a", { host_id: "local", title_overridden: 1, cli_title: "title t17", cli_title_source: "default" }),
  task("t18", "/work/a", { cli_title: "stood before", cli_title_source: "custom", cli_deleted: 1, cli_created_at: 5, root_path: "/other", execution_directories: "[]", sort_order: 3 }),
  definition("automations", "a1", "/work/a"),
  definition("automations", "a2", "/work/a", { additional_directories: '["/more"]' }),
  definition("automations", "a3", "/work/none"),
  definition("automations", "a4", "/work/b", { host_id: "local" }),
  definition("off_peak_tasks", "o1", "/srv/x", { workspace_key: `${REMOTE}:/srv/x` }),
  definition("off_peak_tasks", "o2", "/work/dup"),
];

const cases = [];
const add = (name, seed, calls, more = {}) => cases.push({ name, tables: WHOLE, project: true, seed, calls, fails: [], ...more });
const reconcile = (owner = null) => ({ fn: "reconcileLegacy", owner });
const admit = (taskId, workspacePath, workspaceIdentity = null, owner = null) => ({ fn: "admitTaskIdentity", taskId, workspacePath, workspaceIdentity, owner });

const small = () => {
  add("rich", RICH, [reconcile()]);
  add("rich-fails-at-3", RICH, [reconcile()], { fails: [3] });
  add("definitions-of-two-projects", [...PROJECTS, definition("automations", "a1", "/work/a", { project_id: "p1" }), definition("automations", "a2", "/work/a", { project_id: "p2" })], [reconcile()]);
};
const rest = () => {
  add("rich-twice", RICH, [reconcile(), reconcile()]);
  add("rich-owner-local", RICH, [reconcile("local")]);
  add("rich-owner-server", RICH, [reconcile("server-1")]);
  add("rich-owner-server-then-local", RICH, [reconcile("server-1"), reconcile("local")]);
  add("rich-owner-empty", RICH, [reconcile("")]);
  add("no-row", [], [reconcile()]);
  add("no-row-owner-server", [], [reconcile("server-1")]);
  add("tables-of-the-projects-alone", [], [reconcile()], { tables: [] });
  add("no-definitions", [task("t1", "/work/a", { deleted: 1 })], [reconcile()], { tables: [TASKS] });
  add("no-tasks", [definition("automations", "a1", "/work/a")], [reconcile()], { tables: [definitions("automations")] });
  add("no-table-hosts", [], [reconcile()], { tables: WHOLE, project: false });
  add("inside-a-transaction", ["BEGIN;", ...RICH], [reconcile()]);
  const pair = (name, first, second, table = "automations") =>
    add(`definitions-${name}`, [...PROJECTS, definition(table, "a1", "/work/a", first), definition(table, "a2", "/work/a", second)], [reconcile()]);
  pair("project-then-none", { project_id: "p2" }, {});
  pair("none-then-project", {}, { project_id: "p2" });
  pair("of-two-projects-off-peak", { project_id: "p1" }, { project_id: "p2" }, "off_peak_tasks");
  pair("one-with-a-host", { project_id: "p2", host_id: "local" }, { project_id: "p3" });
  pair("empty-project", { project_id: "" }, {});
  add("definition-without-a-path", [insert("automations", { id: "a1", workspace_key: "/work/a", workspace_path: null })], [reconcile(), reconcile()]);
  add("definition-without-a-key", [insert("automations", { id: "a1", workspace_key: null, workspace_path: "/work/a" })], [reconcile()]);
  add("definition-without-a-key-owner-local", [insert("automations", { id: "a1", workspace_key: null, workspace_path: "/work/a" })], [reconcile("local")]);
  const old = [TASKS.replace("updated_at INTEGER,", "updated_at INTEGER, host_id TEXT, project_id TEXT, root_path TEXT, handoff_pending INTEGER NOT NULL DEFAULT 0,"), "CREATE TABLE hosts (host_id TEXT PRIMARY KEY, kind TEXT NOT NULL, position INTEGER);", "CREATE TABLE projects (project_id TEXT PRIMARY KEY, host_id TEXT, deleted INTEGER);", "CREATE TABLE project_roots (project_id TEXT, root_path TEXT);"];
  const init = (assign, owner = null) => ({ fn: "initializeLegacyTaskIdentity", assign, owner });
  add("missing-columns-no-row", [], [init(true)], { tables: old, project: false });
  add("missing-columns-one-row", [task("t1", "/work/a")], [init(true)], { tables: old, project: false });
  add("initialize-assigning", RICH, [init(true)]);
  add("initialize-not-assigning", RICH, [init(false)]);
  add("initialize-not-assigning-then-reconcile", RICH, [init(false), reconcile()]);
  add("initialize-owner-server", RICH, [init(true, "server-1")]);
  add("initialize-no-tasks", [], [init(true)], { tables: [] });
  const host = (name, key, owner = null) => add(`host-${name}`, [], [{ fn: "ensureHost", key, owner }, { fn: "ensureHost", key, owner }]);
  host("local", "/work/a");
  host("ssh", `${REMOTE}:/srv/x`);
  host("wsl", "remote:wsl:deb:kim:/work/a");
  host("docker", "remote:docker:box:/work/a");
  host("server", "remote:server:id-1:/work/a");
  host("not-parsed", "remote:ssh:box.test:/srv/x");
  host("empty-key", "");
  host("owner-local", `${REMOTE}:/srv/x`, "local");
  host("owner-server", "/work/a", "server-1");
  host("owner-empty", `${REMOTE}:/srv/x`, "");
  add("host-stands-with-another-kind", [insert("hosts", { host_id: "local", kind: "other", position: 9 })], [{ fn: "ensureHost", key: "/work/a", owner: null }, { fn: "ensureHost", key: "/work/a", owner: "server-1" }]);
  const unique = (hostId, rootPath) => ({ fn: "uniqueRootProject", hostId, rootPath });
  add("unique", PROJECTS, [unique("local", "/work/a"), unique("local", "/work/dup"), unique("local", "/work/gone"), unique("local", "/work/a/"), unique("local", "/srv/x"), unique(REMOTE, "/srv/x"), unique("none", "/work/a")]);
  add("admit", RICH, [admit("t1", "/work/a"), admit("t5", "/work/a"), admit("t18", "/work/a"), admit("t8", "/work/dup")]);
  add("admit-by-identity", RICH, [admit("t9", "/srv/x", ` ${REMOTE}:/srv/x `)]);
  add("admit-blank-identity", RICH, [admit("t1", "/work/a", "  ")]);
  add("admit-has-a-host", RICH, [admit("t13", "/work/a")]);
  add("admit-no-such-task", RICH, [admit("t99", "/work/new")]);
  add("admit-twice", RICH, [admit("t1", "/work/a"), admit("t1", "/work/a")]);
  add("admit-owner-server", RICH, [admit("t1", "/work/a", null, "server-1")]);
  add("admit-replaces-a-project", RICH, [admit("t11", "/work/a")]);
  add("admit-then-reconcile", RICH, [admit("t6", "/work/a"), reconcile()]);
  // Every single call of the rich run fails once; the rollback behind it runs.
  for (let at = 1; at <= countOf("rich"); at += 1) {
    if (at !== 3) add(`rich-fails-at-${at}`, RICH, [reconcile()], { fails: [at] });
  }
  add("rich-fails-with-its-rollback", RICH, [reconcile()], { fails: [6, 7] });
  add("rich-fails-then-again", RICH, [reconcile(), reconcile()], { fails: [6] });
};

const countOf = (name) => rowOf(cases.find((entry) => entry.name === name)).statements.length;
const dump = (db) => {
  const answer = {};
  for (const table of DUMPED) {
    const stands = db.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?").get(table);
    if (stands) answer[table] = db.prepare(`SELECT * FROM ${table} ORDER BY rowid`).all();
  }
  return answer;
};

/** The number of a value in a list of distinct ones. */
const numberIn = (list, value) => {
  const at = list.indexOf(value);
  return at < 0 ? list.push(value) - 1 : at;
};
const texts = [];

/** The base with every call logged; those of `fails` throw before they reach it. */
const counted = (db, fails) => {
  const state = { calls: [] };
  const step = (sql, values, run) => {
    state.calls.push([numberIn(texts, sql), values]);
    if (fails.includes(state.calls.length)) throw new Error(`planted ${state.calls.length}`);
    return run();
  };
  const door = {
    exec: (sql) => step(sql, [], () => db.exec(sql)),
    prepare: (sql) => {
      const statement = db.prepare(sql);
      return {
        all: (...values) => step(sql, values, () => statement.all(...values)),
        get: (...values) => step(sql, values, () => statement.get(...values)),
        run: (...values) => step(sql, values, () => statement.run(...values)),
      };
    },
    get isTransaction() {
      return db.isTransaction;
    },
  };
  return { door, state };
};

const invoke = (db, call) => {
  const owner = call.owner ?? undefined;
  switch (call.fn) {
    case "reconcileLegacy":
      return original.reconcileLegacy(db, owner);
    case "initializeLegacyTaskIdentity":
      return original.initializeLegacyTaskIdentity(db, call.assign, owner);
    case "ensureHost":
      return original.ensureHost(db, call.key, owner);
    case "uniqueRootProject":
      return original.uniqueRootProject(db, call.hostId, call.rootPath);
    case "admitTaskIdentity": {
      const identity = call.workspaceIdentity === null ? {} : { workspaceIdentity: call.workspaceIdentity };
      return original.admitTaskIdentity(db, { workspacePath: call.workspacePath, taskId: call.taskId, ...identity }, owner);
    }
    default:
      throw new Error("no such call");
  }
};

const rowOf = (entry) => {
  const db = new DatabaseSync(":memory:");
  for (const sql of entry.tables) db.exec(sql);
  if (entry.project) addProjectSchema(db);
  for (const sql of entry.seed) db.exec(sql);
  const before = dump(db);
  const { door, state } = counted(db, entry.fails);
  const answers = entry.calls.map((call) => {
    try {
      return { value: invoke(door, call) ?? null, error: null, open: db.isTransaction };
    } catch (error) {
      return { value: null, error: error.message, open: db.isTransaction };
    }
  });
  const after = dump(db);
  db.close();
  const { name, tables, project, seed, calls, fails } = entry;
  const same = JSON.stringify(before) === JSON.stringify(after);
  const base = numberIn(bases, JSON.stringify({ tables, project, seed, before }));
  return { kind: "case", name, base, calls, fails, statements: state.calls, answers, same, after: same ? null : after };
};
const bases = [];

const constants = () => ({
  kind: "constants", node: process.version,
  HANDOFF_DELETE: original.HANDOFF_DELETE, HANDOFF_TITLE: original.HANDOFF_TITLE,
  HANDOFF_ORPHAN: original.HANDOFF_ORPHAN, OWNERSHIP_DECIDED: original.OWNERSHIP_DECIDED,
});
const KEYS = ["", "/work/a", "remote:", "remote:ssh:box.test:22:kim:/srv/x", "remote:ssh:box.test:22:kim:srv", "remote:wsl:deb:/a", "remote:wsl:deb:kim:/a:b", "remote:docker:box:/a", "remote:server:id-1:/a", "remote:server::/a", "remote:other:x:/a", " remote:docker:box:/a"];

const mode = process.argv[2];
small();
if (mode === "small") {
  for (const row of cases.map(rowOf)) {
    const definitionsAfter = (row.after?.automations ?? []).map((entry) => `${entry.id}:${entry.host_id}:${entry.project_id}`).join(" ");
    console.log(row.name, "calls", row.statements.length, "error", row.answers[0].error, "open", row.answers[0].open, "same", row.same, definitionsAfter);
  }
  console.log("texts", texts.length, "bases", bases.length);
} else if (mode === "record") {
  rest();
  const keys = KEYS.map((key) => ({ kind: "host-key", key, answer: original.hostForWorkspace(key) }));
  const ran = cases.map(rowOf);
  const shared = [
    ...bases.map((base, number) => ({ kind: "base", number, ...JSON.parse(base) })),
    ...texts.map((sql, number) => ({ kind: "text", number, sql })),
  ];
  const rows = [constants(), ...keys, ...shared, ...ran];
  const out = fileURLToPath(new URL("./legacy_tasks_probe.out", import.meta.url));
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  const names = new Set(cases.map((entry) => entry.name));
  if (existsSync(out) || /[^\n -~]/.test(text) || names.size !== cases.length) {
    console.log("REFUSED: the record stands, a character outside ASCII, or a name twice");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length, "cases", cases.length, "bytes", text.length);
}
