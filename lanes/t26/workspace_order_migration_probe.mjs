// Rows of the original for project-storage/migration-order/migration.ts, run whole over a base in
// memory. node:sqlite of node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/workspace_order_migration_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/workspace_order_migration_probe.mjs record
//
// Every base is ":memory:" and no file is opened. The row `meta` holds the text of the statement.
// A row of the kind `entry` holds one entry of a session, its members in the order of the port's
// type, and the text that JSON.stringify gives for it.
// A row of the kind `case` holds how its base was made: `tables` ran, then the original's
// addProjectSchema, then `alter` (the original's statement, or null), then `seed`. `settings` is what
// the context held (null: no settings). `before` and `after` hold every column of every row (`after`
// is null when nothing changed; a BLOB is {"blob": its bytes in hex}). `statements` lists the calls
// that reached the base in their order (each get and run), each as its text and its bound values;
// `fails` lists those, counted from 1, that threw instead of running.
// A row of the kind `difference` is a case whose settings the port's type cannot hold as they are.
import { existsSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/project-storage/migration-order/migration.ts`);
const { addProjectSchema } = await import(`${SERVICES}/project-storage/schema.ts`);

const TASKS = `CREATE TABLE tasks (workspace_key TEXT NOT NULL, workspace_path TEXT NOT NULL, task_id TEXT NOT NULL,
 title TEXT NOT NULL, title_overridden INTEGER NOT NULL DEFAULT 0, task_status TEXT, deleted INTEGER NOT NULL DEFAULT 0,
 archived INTEGER NOT NULL DEFAULT 0, created_at INTEGER, updated_at INTEGER, PRIMARY KEY(workspace_key, task_id));`;
const DUMPED = ["hosts", "projects", "project_roots", "remote_project_entries", "tasks"];
const REMOTE = "remote:docker:box";

const isBlob = (value) => typeof value === "string" && value.startsWith("X'");
const quoted = (value) => (value === null ? "NULL" : typeof value === "number" ? `${value}` : isBlob(value) ? value : `'${value.replaceAll("'", "''")}'`);
const insert = (table, row) => `INSERT INTO ${table}(${Object.keys(row).join(",")}) VALUES(${Object.values(row).map(quoted).join(",")});`;
const root = (id, path, position = 0) => insert("project_roots", { project_id: id, root_path: path, position, is_primary: position === 0 ? 1 : 0 });
let names = 0;
const project = (id, path, more = {}) => [
  insert("projects", { project_id: id, host_id: "local", name: `name ${++names}`, position: 50 + names, created_at: 100, updated_at: 100, ...more }),
  root(id, path),
];
const held = (id, entry, more = {}) =>
  insert("remote_project_entries", { entry_id: id, host_id: REMOTE, remote_project_id: `far ${id}`, cached_name: id, legacy_workspace_json: typeof entry === "object" && entry !== null ? JSON.stringify(entry) : entry, ...more });
const local = (workspacePath, more = {}) => ({ kind: "local", workspacePath, ...more });
const remote = (workspacePath, container = "box") => ({
  workspacePath,
  target: { kind: "docker", container },
  lastOpenedAt: 1700000000000,
  lastConnectionStatus: "connected",
  kind: "remote",
});
const HOSTS = [insert("hosts", { host_id: "local", kind: "local" }), insert("hosts", { host_id: REMOTE, kind: "docker", position: 7 })];
const A = local("/work/a");
const B = local("/work/b");
const R = remote("/far/r");
const S = remote("/far/s");
const FULL = [
  ...HOSTS,
  ...project("p1", "/work/a"),
  ...project("p2", "/work/b", { pinned: 1, pinned_at: 9 }),
  ...project("p3", "/work/c"),
  ...project("p4", "/work/dead", { deleted: 1, deleted_at: 7 }),
  ...project("p5", "/work/far", { host_id: REMOTE }),
  held("e1", R),
  held("e2", S, { last_synced_at: 4 }),
  held("e3", remote("/far/other")),
  held("e4", null),
  insert("tasks", { workspace_key: "/work/a", workspace_path: "/work/a", task_id: "t1", title: "one", host_id: "local", project_id: "p1", sort_order: 3 }),
];
const MIXED = [B, R, local("/work/none"), S, A];

const cases = [];
const add = (name, session, seed = FULL, more = {}) =>
  cases.push({ kind: "case", name, host: null, tables: [TASKS], alter: original.INITIAL_WORKSPACE_ORDER_SQL, seed, settings: { lastWorkspaceSession: session }, fails: [], ...more });
const differ = (name, session, seed) => add(name, session, seed, { kind: "difference" });

const small = () => {
  add("mixed", MIXED);
  add("mixed-fails-at-3", MIXED, FULL, { fails: [3] });
  add("id-is-a-blob", [A, B], [...HOSTS, ...project("X'7031'", "/work/a"), ...project("112,49", "/work/b")]);
};
const rest = () => {
  for (const at of [1, 2, 4, 5, 6, 7]) add(`mixed-fails-at-${at}`, MIXED, FULL, { fails: [at] });
  add("no-settings", null, FULL, { settings: null });
  add("settings-without-a-session", null, FULL, { settings: {} });
  add("session-empty", []);
  add("host-local-given", MIXED, FULL, { host: "local" });
  add("host-empty", MIXED, FULL, { host: "" });
  add("host-remote-given", MIXED, FULL, { host: REMOTE });
  add("host-in-capitals", MIXED, FULL, { host: "LOCAL" });
  add("only-local", [A, B]);
  add("only-remote", [S, R]);
  add("remote-first", [R, A, S, B]);
  add("local-twice", [A, A, B]);
  add("local-twice-with-another-purpose", [A, local("/work/a", { workspacePurpose: "conversation" }), B]);
  add("remote-twice", [R, R, A]);
  add("remote-twice-without-a-row", [remote("/far/none"), remote("/far/none"), A]);
  add("remote-without-a-row", [remote("/far/none"), R]);
  add("remote-of-another-container", [remote("/far/r", "crate"), R]);
  add("remote-with-two-rows", [R, A], [...FULL, held("e5", R)]);
  add("remote-row-with-blanks", [R, A], [...HOSTS, ...project("p1", "/work/a"), held("e1", JSON.stringify(R, null, 1))]);
  add("remote-with-odd-characters", [remote("/far/it's \"q\" \\ \u0001 \u007f \u00fc \u2028 \ud834\udd1e"), A], [...HOSTS, ...project("p1", "/work/a"), held("e1", remote("/far/it's \"q\" \\ \u0001 \u007f \u00fc \u2028 \ud834\udd1e"))]);
  add("local-with-odd-characters", [local("/work/it's \u00fc?"), B], [...HOSTS, ...project("p1", "/work/it's \u00fc?"), ...project("p2", "/work/b")]);
  add("path-of-a-deleted-project", [local("/work/dead"), A]);
  add("path-of-another-host", [local("/work/far"), A]);
  add("path-of-a-deleted-and-a-live-project", [local("/work/dead"), A], [...FULL, ...project("p6", "/work/dead")]);
  add("path-empty", [local(""), A]);
  add("path-in-capitals", [local("/WORK/A"), B]);
  add("path-with-a-slash-behind", [local("/work/a/"), B]);
  const shared = [...HOSTS, ...project("p1", "/work/a"), ...project("p2", "/work/a"), ...project("p3", "/work/b")];
  add("path-in-two-projects", [A, B], shared);
  add("path-in-two-projects-twice", [A, A, B], shared);
  add("two-roots-of-one-project", [A, local("/work/a2"), B], [...FULL, root("p1", "/work/a2", 1)]);
  add("second-root-alone", [local("/work/a2"), B], [...FULL, root("p1", "/work/a2", 1)]);
  add("positions-stand-already", [A, R], [...HOSTS, ...project("p1", "/work/a", { position: 0 }), held("e1", R, { initial_position: 1 })]);
  add("blob-id-behind-its-text", [B, A], [...HOSTS, ...project("X'7031'", "/work/a"), ...project("112,49", "/work/b")]);
  add("blob-id-empty", [A, B], [...HOSTS, ...project("X''", "/work/a"), ...project("", "/work/b")]);
  add("id-is-the-text-of-an-entry", [R, A, B], [...HOSTS, ...project(JSON.stringify(R), "/work/a"), ...project("p2", "/work/b"), held("e1", R)]);
  add("no-column-and-a-remote-entry", MIXED, FULL, { alter: null });
  add("no-column-and-local-entries", [A, B], FULL, { alter: null });
  add("projects-without-position", [R, A], [...FULL, "ALTER TABLE projects DROP COLUMN position;"]);
  add("no-roots", [R, A], [...FULL, "DROP TABLE project_roots;"]);
  add("no-remote-entries", [A, R], [...HOSTS, ...project("p1", "/work/a"), "DROP TABLE remote_project_entries;"]);
  const { kind, ...members } = R;
  const front = { kind, ...members };
  differ("members-in-another-order", [front, A], [...HOSTS, ...project("p1", "/work/a"), held("e1", front)]);
  const none = { ...R, workspaceIdentity: null };
  differ("member-null", [none, A], [...HOSTS, ...project("p1", "/work/a"), held("e1", none)]);
  const one = { ...R, note: "one" };
  const two = { ...R, note: "two" };
  differ("two-entries-apart-by-an-unknown-member", [one, two, A], [...HOSTS, ...project("p1", "/work/a"), held("e1", one), held("e2", two)]);
  differ("entry-without-a-kind", [{ workspacePath: "/work/b" }, A]);
  differ("entry-of-an-unknown-kind", [{ kind: "other", workspacePath: "/work/b" }, A]);
};

const snapshot = (target, more = {}) => ({
  workspacePath: "/far/w",
  ...(more.all ? { workspacePurpose: "project", localWorkspacePath: "/work/w", workspaceIdentity: "box:/far/w" } : {}),
  target,
  lastOpenedAt: 1700000000123,
  lastConnectionStatus: more.all ? "failed" : "connected",
  ...(more.all ? { lastConnectionError: "refused \"once\"\n" } : {}),
  kind: "remote",
});
const entries = () => [
  ["local-bare", local("/work/a")],
  ["local-project", local("/work/a", { workspacePurpose: "project" })],
  ["local-conversation", local("/work/a", { workspacePurpose: "conversation" })],
  ["ssh-bare", snapshot({ kind: "ssh", host: "box.test", username: "kim" })],
  ["ssh-full", snapshot({
    kind: "ssh", host: "box.test", port: 2222, username: "kim", sshConfigAlias: "box", privateKeyPath: "/keys/box",
    assetInstallMode: "remote-download", resourcePackages: { selectedPackageIds: ["one", "two"] },
    passwordCredentialKey: "invented-name-1", privateKeyPassphraseCredentialKey: "invented-name-2",
  }, { all: true })],
  ["wsl-bare", snapshot({ kind: "wsl" })],
  ["wsl-full", snapshot({ kind: "wsl", distro: "one", user: "kim" }, { all: true })],
  ["docker-bare", snapshot({ kind: "docker", container: "box" })],
  ["docker-full", snapshot({ kind: "docker", container: "box" }, { all: true })],
  ["server-bare", snapshot({ kind: "server", url: "https://box.test/" })],
  ["server-full", snapshot({ kind: "server", url: "https://box.test/", name: "box", workspacePath: "/far/w", serverId: "s1", tokenCredentialKey: "invented-name-3" }, { all: true })],
].map(([name, entry]) => ({ kind: "entry", name, entry, text: JSON.stringify(entry) }));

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
      get: (...values) => step(sql, values, () => statement.get(...values)),
      run: (...values) => step(sql, values, () => statement.run(...values)),
    };
  };
  return { door: { prepare }, calls };
};

const rowOf = (entry) => {
  const db = new DatabaseSync(":memory:");
  for (const sql of entry.tables) db.exec(sql);
  addProjectSchema(db);
  if (entry.alter !== null) db.exec(entry.alter);
  for (const sql of entry.seed) db.exec(sql);
  const before = dump(db);
  const { door, calls } = counted(db, entry.fails);
  let error = null;
  try {
    original.migrateInitialWorkspaceOrder(door, {
      ...(entry.settings === null ? {} : { settings: entry.settings }),
      ...(entry.host === null ? {} : { hostId: entry.host }),
    });
  } catch (thrown) {
    error = thrown.message;
  }
  const after = dump(db);
  db.close();
  const same = JSON.stringify(before) === JSON.stringify(after);
  return { ...entry, statements: calls, error, before, after: same ? null : after };
};

const mode = process.argv[2];
small();
if (mode === "small") {
  for (const row of cases.map(rowOf)) {
    const projects = (row.after?.projects ?? []).map((entry) => `${JSON.stringify(entry.project_id)}:${entry.position}`).join(" ");
    const remotes = (row.after?.remote_project_entries ?? []).map((entry) => `${entry.entry_id}:${entry.initial_position}`).join(" ");
    console.log(row.name, "calls", row.statements.length, "error", row.error, "projects", projects, "remotes", remotes);
  }
} else if (mode === "record") {
  rest();
  const meta = { kind: "meta", node: process.version, sql: original.INITIAL_WORKSPACE_ORDER_SQL, entries: entries().length, cases: cases.filter((entry) => entry.kind === "case").length, differences: cases.filter((entry) => entry.kind === "difference").length };
  const rows = [meta, ...entries(), ...cases.map(rowOf)];
  const out = fileURLToPath(new URL("./workspace_order_migration_probe.out", import.meta.url));
  const escaped = (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`;
  const text = rows.map((row) => `${JSON.stringify(row).replace(/[^ -~]/g, escaped)}\n`).join("");
  const seen = new Set(cases.map((entry) => entry.name));
  if (existsSync(out) || /[^\n -~]/.test(text) || seen.size !== cases.length) {
    console.log("REFUSED: the record stands, a character outside ASCII, or a name twice");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length, "entries", meta.entries, "cases", meta.cases, "differences", meta.differences, "bytes", text.length);
}
