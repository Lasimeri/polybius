// Rows of the original for task-groups/repository.ts, run whole over a base in memory.
// node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/task_groups_repository_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/task_groups_repository_probe.mjs record
//
// Every base is ":memory:"; no file is opened but the record. Every value is invented.
// A row `key` holds a task and the original's groupTaskKey of it. A row `case` holds `seed` (the
// statements that ran behind the two schemas), `begin` (the caller holds a transaction), `fails`
// (a statement that begins with one of these texts throws instead of running), `before` (the four
// tables) and `calls`. A call holds its clock (`now`, and `step`, by which the clock moves each time
// it is asked), `asked` (how often it was asked), its input, its `answer` or its `error`, `open`
// (a transaction is open behind it) and `after`, the four tables, null where nothing changed.
// In a table a whole number stands as itself, beyond 2^53 as {integer}, a REAL as {real}, a blob as
// {blob}. A random id is @ID1@, @ID2@ in the order in which a row shows them.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { TaskGroupRepository, groupTaskKey } = await import(`${SERVICES}/task-groups/repository.ts`);
const { TASK_INDEX_SCHEMA } = await import(`${SERVICES}/session/tasksDatabase/schema-v1.ts`);
const { TASK_GROUP_ADMISSIONS_SQL } = await import(`${SERVICES}/task-groups/migration-v6.ts`);
for (const sql of [TASK_INDEX_SCHEMA, TASK_GROUP_ADMISSIONS_SQL])
  if (typeof sql !== "string") throw new Error("a schema is not a text: its name is another");

const ORDER = {
  task_groups: "created_at,title,group_id",
  task_group_members: "group_id,sort_order,task_id,workspace_key",
  task_group_view_node_orders: "sort_order,node_type,node_key",
  task_group_admissions: "workspace_key,task_id",
};

// The seeds.
const quoted = (value) =>
  value === null ? "NULL" : typeof value === "number" ? `${value}` : value.startsWith("x'") ? value : `'${value.replaceAll("'", "''")}'`;
const insert = (table, row) => `INSERT INTO ${table}(${Object.keys(row).join(",")}) VALUES(${Object.values(row).map(quoted).join(",")});`;
const HERE = "/work/a";
const keyOf = (id, path = HERE) => JSON.stringify([path, id]);
const group = (id, title, color, at) => insert("task_groups", { group_id: id, title, color, created_at: at, updated_at: at + 1 });
const member = (groupId, id, sort, added = 5) =>
  insert("task_group_members", { group_id: groupId, workspace_key: HERE, workspace_path: HERE, workspace_identity: null, task_id: id, sort_order: sort, added_at: added, created_at: added, updated_at: added });
const order = (type, key, sort) => insert("task_group_view_node_orders", { node_type: type, node_key: key, sort_order: sort, created_at: 6, updated_at: 6 });
const admission = (id, organized, kind = null, creation = null) =>
  insert("task_group_admissions", { workspace_key: HERE, task_id: id, system_kind: kind, user_organized: organized, creation_id: creation });
const STD = [
  group("g1", "One", "blue", 10),
  group("g2", "Two", "gray", 20),
  group("g3", "Three", "red", 30),
  member("g1", "a1", 0),
  member("g1", "a2", 1),
  member("g2", "b1", null, 50),
  member("g2", "b2", null, 60),
  order("group", "g1", 0),
  order("task", keyOf("r1"), 1),
  order("group", "g2", 2),
  order("task", keyOf("r2"), 3),
  order("task", keyOf("a1"), 4),
  order("group", "gone", 5),
  admission("a1", 0, "cron"),
  admission("r1", 0),
  admission("r2", 1),
];

// The calls.
const ref = (id, more = {}) => ({ hostId: "local", workspacePath: HERE, taskId: id, ...more });
const node = (id, more) => ({ type: "task", task: ref(id, more) });
const box = (groupId) => ({ type: "group", groupId });
const read = () => ({ fn: "read" });
const save = (input) => ({ fn: "save", input });
const ungroup = (id) => ({ fn: "ungroup", id });
const move = (what, sourceGroupId, groupId, anchor, side) => ({
  fn: "move",
  input: { node: what, sourceGroupId, groupId, ...(anchor ? { anchor: { node: anchor, side } } : {}) },
});
const admit = (tasks, placement) => ({ fn: "admit", tasks, ...(placement ? { placement } : {}) });
const fact = (id, more = {}) => ref(id, more);
const into = (id, groupId, creationId = "c1") => ({ task: ref(id), groupId, creationId });
const cron = { cronAutomationId: "auto-1" };
const later = { offPeakTaskId: "later-1" };

const cases = [];
const add = (name, seed, calls, more = {}) => cases.push({ name, seed, calls, begin: false, fails: [], ...more });

const small = () => {
  add("read-std", STD, [read()]);
  add("save-new", STD, [save({})]);
  add("ungroup", STD, [ungroup("g1")]);
  add("move-task-into-group", STD, [move(node("r1"), null, "g1")]);
  add("admit-cron", STD, [admit([fact("n1", { ...cron, createdAt: 7 })])]);
  add("ungroup-empty-id-stands", [...STD, group("", "Nameless", "gray", 40)], [ungroup("")]);
  add("read-beyond-2-53", [group("g1", "One", "blue", "9007199254740993")], [read()]);
  add("rollback-fails-too", STD, [save({ title: "x" })], { fails: ["INSERT INTO task_group_view_node_orders", "ROLLBACK"] });
};

const rest = () => {
  add("read-empty", [], [read()]);
  add("read-inside", STD, [read()], { begin: true });
  add("read-colour-unknown", [group("g1", "One", "teal", 10)], [read(), save({ id: "g1", title: "Other" }), save({ id: "g1", color: "green" })]);
  add("read-node-type-unknown", [...STD, order("folder", "f1", 1)], [read(), save({ title: "New" })]);
  add("read-fraction", [group("g1", "One", "blue", 10), member("g1", "a1", 1.5)], [read(), move(node("r1"), null, "g1")]);
  add("read-fraction-of-order", [order("task", keyOf("r1"), 0.5)], [read(), admit([fact("n1")])]);
  add("read-blob-title", [group("g1", "x'4142'", "blue", 10)], [read()]);
  add("read-null-id", [group(null, "One", "blue", 10)], [read()]);
  add("read-fails", STD, [read()], { fails: ["SELECT node_type"] });

  add("save-titles", STD, [save({ title: " \t Trimmed \ufeff\u00a0" }), save({ title: "\u0085next\u0085" }), save({ title: "  " }), save({ title: "" }), save({ title: "it's \"q\"", color: "purple" })]);
  add("save-empty-base", [], [save({ title: "A" }), save({ title: "B" }), read()]);
  add("save-ids", STD, [save({ id: "", title: "By empty id" }), save({ id: "none", title: "x" }), save({ id: "g1", title: "Renamed" }), save({ id: "g1", color: "red" }), save({ id: "g1" }), save({ id: "g1", title: " " })]);
  add("save-stored-title-empty", [group("g1", "", "blue", 10)], [save({ id: "g1" }), save({ id: "g1", title: "Now" })]);
  add("save-inside", STD, [save({ title: "x" }), save({ title: "" })], { begin: true });
  add("save-fails", STD, [save({ title: "x" })], { fails: ["INSERT INTO task_group_view_node_orders"] });
  add("save-fails-inside", STD, [save({ title: "x" })], { begin: true, fails: ["INSERT INTO task_group_view_node_orders"] });
  add("save-begin-fails", STD, [save({ title: "x" })], { fails: ["BEGIN"] });
  add("save-commit-fails", STD, [save({ title: "x" })], { fails: ["COMMIT"] });
  add("save-clock-moves", STD, [{ ...save({ title: "x" }), step: 1 }]);

  add("ungroup-old-order", STD, [ungroup("g2"), read()]);
  add("ungroup-not-in-order", STD, [ungroup("g3")]);
  add("ungroup-none", STD, [ungroup("none"), ungroup("")]);
  add("ungroup-all", STD, [ungroup("g1"), ungroup("g2"), ungroup("g3"), ungroup("g3")]);

  add("move-in-root", STD, [move(node("r2"), null, null), move(node("r2"), null, null, box("g2"), "after"), move(node("r2"), null, null, node("r1"), "before"), move(box("g3"), null, null, node("r1"), "after"), move(box("g2"), null, null)]);
  add("move-new-task-in-root", STD, [move(node("n1"), null, null, node("r2"), "after")]);
  add("move-to-group", STD, [move(node("r1"), null, "g1", node("a1"), "after"), move(node("r2"), null, "g3"), move(node("a2"), "g1", "g2", node("b1"), "before")]);
  add("move-in-group", STD, [move(node("a2"), "g1", "g1"), move(node("a2"), "g1", "g1", node("a1"), "after"), move(node("b1"), "g2", "g2", node("b2"), "before")]);
  add("move-to-root", STD, [move(node("a1"), "g1", null), move(node("a2"), "g1", null, box("g2"), "before")]);
  add("move-stale-source", STD, [move(node("a1"), null, "g2"), move(node("a1"), "g2", null), move(node("r1"), "g1", null), move(box("g1"), "g2", null), move(node("r1"), "", null)]);
  add("move-invalid-group", STD, [move(box("g1"), null, "g2"), move(box("none"), null, null), move(box("gone"), null, null), move(box(""), null, null)]);
  add("move-not-found", STD, [move(node("r1"), null, "none"), move(node("r1"), null, "none", node("none"), "after")]);
  add("move-stale-anchor", STD, [move(node("r1"), null, null, node("none"), "after"), move(node("r1"), null, null, node("r1"), "before"), move(node("r1"), null, "g1", node("r2"), "after"), move(node("r1"), null, "g1", box("g1"), "after"), move(node("r1"), null, null, node("a1"), "before")]);
  add("move-empty-group", STD, [move(node("r1"), null, ""), move(box("g2"), null, "", node("r1"), "before")]);
  add("move-identity", STD, [move(node("w1", { workspaceIdentity: "host-7:/work/a" }), null, "g1"), move(node("w1", { workspaceIdentity: "  " }), null, "g1"), move(node("w1", { workspaceIdentity: "host-7:/work/a" }), "g1", null)]);
  add("move-inside", STD, [move(node("r1"), null, "g1")], { begin: true });
  add("move-fails-inside", STD, [move(node("r1"), null, "g1")], { begin: true, fails: ["UPDATE task_group_members"] });

  add("admit-none", STD, [admit([])]);
  add("admit-by-age", STD, [admit([fact("n3", { createdAt: 30 }), fact("n1", { createdAt: 10 }), fact("n0"), fact("m1", { createdAt: 10 }), fact("n2", { createdAt: -5 })])]);
  add("admit-empty-base", [], [admit([fact("n1"), fact("n2")]), admit([fact("n1"), fact("n2")]), read()]);
  add("admit-twice-in-a-list", STD, [admit([fact("n1", { createdAt: 1 }), fact("n1", { createdAt: 2, ...cron })])]);
  add("admit-legacy", STD, [admit([fact("a2"), fact("a1")]), admit([fact("a2", cron)])]);
  add("admit-legacy-order", [order("task", keyOf("old"), 3)], [admit([fact("old", cron)])]);
  add("admit-deleted", STD, [admit([fact("a1", { deleted: true }), fact("r1", { deleted: true }), fact("n1", { deleted: true })]), admit([fact("a1", cron), fact("r1", cron), fact("n1", cron)])]);
  add("admit-flags-false", STD, [admit([fact("n1", { deleted: false, archived: false, ...cron })])]);
  add("admit-off-peak", STD, [admit([fact("n1", later)]), admit([fact("n2", { ...later, ...cron })]), admit([fact("n3", { cronAutomationId: "", ...later })]), admit([fact("n4", { cronAutomationId: "", offPeakTaskId: "" })]), read()]);
  add("admit-cron-group-stands", [...STD, group("zcode-default-group-cron", "Mine", "red", 1), order("group", "zcode-default-group-cron", 9)], [admit([fact("n1", cron), fact("n2", cron)])]);
  add("admit-cron-archived", STD, [admit([fact("n1", { ...cron, archived: true })]), admit([fact("n1", cron)])]);
  add("admit-cron-organized", STD, [admit([fact("r2", cron)]), admit([fact("r1", cron)])]);
  add("admit-cron-in-a-group", [group("g1", "One", "blue", 10), member("g1", "a1", 0), admission("a1", 0)], [admit([fact("a1", cron)])]);
  add("admit-kind-stands", STD, [admit([fact("n1", cron)]), move(node("n1"), "zcode-default-group-cron", null), admit([fact("n1", cron)]), admit([fact("n1", later)])]);
  add("admit-cron-group-ungrouped", STD, [admit([fact("n1", cron)]), ungroup("zcode-default-group-cron"), admit([fact("n1", cron), fact("n2", cron)])]);
  add("admit-placed", STD, [admit([fact("n1")], into("n1", "g1")), admit([fact("n1")], into("n1", "g2", "c2"))]);
  add("admit-placed-nowhere", STD, [admit([fact("n1"), fact("n2")], into("n1", null)), admit([fact("n3")], into("n3", "none")), admit([fact("n4")], into("n4", "")), admit([fact("n5")], into("n6", "g1"))]);
  add("admit-placed-cron", STD, [admit([fact("n1", cron)], into("n1", "g1")), admit([fact("n2", cron)], into("n2", null))]);
  add("admit-placed-organized", STD, [admit([fact("r2")], into("r2", "g1")), admit([fact("a1")], into("a1", null))]);
  add("admit-placed-deleted", STD, [admit([fact("n1", { deleted: true })], into("n1", "g1"))]);
  add("admit-other-host", STD, [admit([fact("n1")]), admit([fact("n1", { hostId: "box-2" })])]);
  add("admit-identity", STD, [admit([fact("n1", { workspaceIdentity: "host-7:/work/a", ...cron })])]);
  add("admit-clock-moves", STD, [{ ...admit([fact("n1", cron), fact("n2", later)]), step: 1 }]);
  add("admit-fails", STD, [admit([fact("n1", cron)], into("n1", "g1"))], { fails: ["UPDATE task_group_admissions SET creation_id"] });
  add("admit-fails-inside", STD, [admit([fact("n1", cron)], into("n1", "g1"))], { begin: true, fails: ["UPDATE task_group_admissions SET creation_id"] });
};

const tasks = [ref("t1"), ref("t1", { workspaceIdentity: "host-7:/work/a" }), ref("t1", { workspaceIdentity: " " }), ref('q"\\\n\u0001', { workspacePath: "/work/\u00e4 b/" }), ref("", { workspacePath: "" }), ref("t\u2028\u007f", { workspacePath: "C:\\work" })];

// The run of a case.
const plain = (value) => {
  if (typeof value === "bigint") return Number.isSafeInteger(Number(value)) ? Number(value) : { integer: `${value}` };
  if (typeof value === "number") return { real: value };
  return value instanceof Uint8Array ? { blob: [...value] } : value;
};
const dump = (base) =>
  Object.fromEntries(
    Object.entries(ORDER).map(([table, by]) => {
      const statement = base.prepare(`SELECT * FROM ${table} ORDER BY ${by}`);
      statement.setReadBigInts(true);
      return [table, statement.all().map((row) => Object.fromEntries(Object.entries(row).map(([name, value]) => [name, plain(value)])))];
    }),
  );
const door = (base, fails) => {
  const judge = (sql) => {
    const planted = fails.find((text) => sql.startsWith(text));
    if (planted) throw new Error(`planted: ${planted}`);
  };
  return {
    get isTransaction() {
      return base.isTransaction;
    },
    exec(sql) {
      judge(sql);
      base.exec(sql);
    },
    prepare(sql) {
      const statement = base.prepare(sql);
      const call = (name) => (...values) => {
        judge(sql);
        return statement[name](...values);
      };
      return { all: call("all"), get: call("get"), run: call("run") };
    },
  };
};
const run = (one) => {
  const base = new DatabaseSync(":memory:");
  base.exec(TASK_INDEX_SCHEMA);
  base.exec(TASK_GROUP_ADMISSIONS_SQL);
  for (const sql of one.seed) base.exec(sql);
  if (one.begin) base.exec("BEGIN");
  const before = dump(base);
  let last = JSON.stringify(before);
  const calls = one.calls.map((call, index) => {
    const now = 1000 * (index + 1);
    const step = call.step ?? 0;
    let asked = 0;
    const repository = new TaskGroupRepository(door(base, one.fails), () => now + step * asked++);
    const row = { now, step, ...call };
    try {
      const answer = { read: () => repository.read(), save: () => repository.save(call.input), ungroup: () => repository.ungroup(call.id), move: () => repository.move(call.input), admit: () => repository.admit(call.tasks, call.placement) }[call.fn]();
      row.answer = answer ?? null;
    } catch (error) {
      row.error = { name: error.name, message: error.message, ...(error.code ? { code: error.code } : {}) };
    }
    row.asked = asked;
    row.open = base.isTransaction;
    const after = dump(base);
    const text = JSON.stringify(after);
    row.after = text === last ? null : after;
    last = text;
    return row;
  });
  base.close();
  return { kind: "case", name: one.name, begin: one.begin, fails: one.fails, seed: one.seed, before, calls };
};
const line = (row) => {
  const seen = [];
  return JSON.stringify(row)
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/g, (id) => {
      if (!seen.includes(id)) seen.push(id);
      return `@ID${seen.indexOf(id) + 1}@`;
    })
    .replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
};

const mode = process.argv[2];
small();
if (mode === "small") {
  for (const row of cases.map(run)) {
    const call = row.calls[0];
    const counts = call.after && Object.values(call.after).map((rows) => rows.length).join("/");
    process.stdout.write(`${row.name}: asked ${call.asked}, open ${call.open}, tables ${counts}, ${line(call.error ?? call.answer).slice(0, 260)}\n`);
  }
} else if (mode === "record") {
  rest();
  const out = fileURLToPath(new URL("./task_groups_repository_probe.out", import.meta.url));
  if (existsSync(out)) throw new Error("the record stands already");
  if (new Set(cases.map((one) => one.name)).size !== cases.length) throw new Error("two cases have one name");
  const rows = [
    { kind: "meta", node: process.version, base: ":memory:", schemas: ["schema-v1", "migration-v6"] },
    ...tasks.map((task) => ({ kind: "key", task, key: groupTaskKey(task) })),
    ...cases.map(run),
  ];
  const text = `${rows.map(line).join("\n")}\n`;
  if (/[^\x20-\x7e\n]|\/media\/|\/home\//.test(text)) throw new Error("the record holds a sign or a path that it must not hold");
  writeFileSync(out, text);
  const calls = rows.flatMap((row) => row.calls ?? []);
  process.stdout.write(`rows ${rows.length}, cases ${cases.length}, calls ${calls.length}, errors ${calls.filter((call) => call.error).length}, changed ${calls.filter((call) => call.after).length}\n`);
} else {
  throw new Error("small or record");
}
