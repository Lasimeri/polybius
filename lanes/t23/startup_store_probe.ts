// Lane t23 run 21: how the ORIGINAL opens its session store at startup, and what the startup timer
// logs on the way. Date.now and setTimeout are virtual: only a sleep moves the time, by its own
// length. performance.now answers 1, 2, 3, ... One JSON object per line, keys in the order the
// original wrote them:
//   kind "open": { case, opens: [[store options, migration options]], waited, value | error }
//     The arguments of SqliteSessionStore.open. A function is written "FUNCTION", no argument null.
//     The database is up to date and another connection holds the write lock until the virtual
//     time 10000. waited = the virtual time at the end. createZCodeApp and storage-migrate have
//     no `waited`: the opening ends there with the error "seen".
//   kind "timer": { case, call, setup, events, waited, value | error, kind_? }
//     setup, in this order: opened (the store was opened and closed once), sql (statements run on
//     the database), text (the database file holds this text), directory (the path is one), locked
//     (as above). The timer started at 0. events: [level, message, context].
// SCRATCH = the directory of the case. ASCII. The probe deletes nothing: raise RUN to record again.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/startup_store_probe.ts
import fs from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { dirname, join } from "node:path";
type Json = any;
Bun.plugin({
  name: "no single executable",
  setup(build) {
    build.onLoad({ filter: /core\/dist\/environment\.js$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace('import { isSea } from "node:sea";', "const isSea = () => false;"), loader: "js",
    }));
  },
});
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { StartupTimer } = await import(`${PACKAGES}/bootstrap/src/startup-logging.ts`);
const startup = await import(`${PACKAGES}/bootstrap/src/app/session-store.ts`);
const sessions = await import(`${PACKAGES}/bootstrap/src/sessions.ts`);
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/src/app/create-app.ts`);
const { run } = await import(`${PACKAGES}/cli/src/run.ts`);
const { SqliteSessionStore } = await import(`${PACKAGES}/adapters/dist/storage/index.js`);
globalThis.fetch = (() => { throw new Error("no network"); }) as Json;

const RUN = 1;
const SCRATCH = `/path/to/polybius-dev/target/t23/probe-scratch/startup-store-${RUN}`;
if (fs.existsSync(SCRATCH)) throw new Error(`${SCRATCH} exists: raise RUN`);
const LOG: string[] = [];
let place = SCRATCH;
const say = (row: Json) =>
  LOG.push(JSON.stringify(row).replaceAll(place, "SCRATCH").replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));

// The time.
const realTimeout = globalThis.setTimeout;
let virtual = 0;
let ticks = 0;
let lock: Json;
const release = () => { if (lock) { lock.exec("rollback"); lock.close(); lock = undefined; } };
const freeze = () => {
  virtual = 0; ticks = 0;
  Date.now = () => 1_700_000_000_000 + virtual;
  performance.now = () => ++ticks;
  globalThis.setTimeout = ((task: Json, ms = 0) => {
    virtual += ms;
    if (virtual >= 10_000) release();
    return realTimeout(task, 0);
  }) as Json;
};
const RealNow = Date.now;
const realPerformance = performance.now.bind(performance);
const thaw = () => { Date.now = RealNow; performance.now = realPerformance; globalThis.setTimeout = realTimeout; };

// The openings.
let opens: Json[] = [];
let sentinel = false;
const open = SqliteSessionStore.open;
const shown = (value: Json) => (value === undefined ? null : Object.fromEntries(Object.entries(value).map(([key, it]) => [key, typeof it === "function" ? "FUNCTION" : it])));
SqliteSessionStore.open = (options: Json, migration: Json) => {
  opens.push([shown(options), shown(migration)]);
  if (sentinel) throw new Error("seen");
  return open.call(SqliteSessionStore, options, migration);
};
const recorder = () => {
  const events: Json[] = [];
  const note = (level: string) => (message: string, context: Json) => { events.push([level, message, context ?? null]); };
  return { events, logger: { debug: note("debug"), info: note("info"), warn: note("warn"), error: note("error"), child: () => { throw new Error("no child"); } } as Json };
};
const base = { traceId: "t", sessionId: "s", module: "bootstrap", startupKind: "zcode_app" };
const enter = (name: string) => {
  place = join(SCRATCH, name);
  fs.mkdirSync(join(place, "work"), { recursive: true });
  return join(place, "cli/db/db.sqlite");
};
const prepare = async (dbPath: string, setup: Json) => {
  if (setup.opened) (await open.call(SqliteSessionStore, { dbPath })).close();
  fs.mkdirSync(dirname(dbPath), { recursive: true });
  if (setup.sql) {
    const db = new DatabaseSync(dbPath);
    for (const statement of setup.sql) db.exec(statement);
    db.close();
  }
  if (setup.text) fs.writeFileSync(dbPath, setup.text);
  if (setup.directory) fs.mkdirSync(dbPath);
  if (setup.locked) { lock = new DatabaseSync(dbPath); lock.exec("begin immediate"); }
};
const configOf = (dbPath: string) => ({ config: { storage: { sessionDbPath: dbPath } } });

const openings: Record<string, (dbPath: string) => Promise<Json>> = {
  openStartupSessionStore: (dbPath) => startup.openStartupSessionStore(configOf(dbPath), new StartupTimer(recorder().logger, base, 0)),
  openStartupZCodeProtocolSessionStore: (dbPath) => startup.openStartupZCodeProtocolSessionStore(configOf(dbPath), new StartupTimer(recorder().logger, base, 0)),
  resolveLatestSession: (dbPath) => sessions.resolveLatestSession({ env: { ZCODE_SESSION_DB_PATH: dbPath }, directory: join(place, "work") }),
  listZCodeSessions: (dbPath) => sessions.listZCodeSessions({ env: { ZCODE_SESSION_DB_PATH: dbPath }, directory: join(place, "work") }),
};
const answer = (value: Json) => {
  if (value instanceof SqliteSessionStore) { value.close(); return "a store"; }
  return value;
};
for (const [name, call] of Object.entries(openings)) {
  const dbPath = enter(`open-${name}`);
  await prepare(dbPath, { opened: true, locked: true });
  opens = [];
  freeze();
  const row: Json = { kind: "open", case: name };
  try { row.value = answer(await call(dbPath)); } catch (error: Json) { row.error = String(error?.message); }
  row.waited = virtual;
  thaw();
  release();
  say({ kind: row.kind, case: row.case, opens, waited: row.waited, ...("error" in row ? { error: row.error } : { value: row.value }) });
}
sentinel = true;
const quiet: Json = { debug() {}, info() {}, warn() {}, error() {}, child: () => quiet };
const whole: Record<string, (dbPath: string) => Promise<Json>> = {
  createZCodeApp: (dbPath) => createZCodeApp({
    env: { ZCODE_SESSION_DB_PATH: dbPath, ZCODE_STORAGE_DIR: place }, providerRegistry: {} as Json, skipUserConfig: true,
    runtimeConfig: { workingDirectory: join(place, "work") }, loggerFactory: { createLogger: () => quiet } as Json,
  } as Json),
  "storage-migrate": async (dbPath) => {
    let text = "";
    const code = await run({ argv: ["storage-migrate"], stdout: { write: () => true }, stderr: { write: (it: string) => { text += it; return true; } } } as Json, { env: { ZCODE_SESSION_DB_PATH: dbPath } });
    throw new Error(`${text.trim()}`, { cause: code });
  },
};
for (const [name, call] of Object.entries(whole)) {
  const dbPath = enter(`open-${name}`);
  opens = [];
  let error: Json;
  try { await call(dbPath); } catch (thrown: Json) { error = String(thrown?.message); }
  if (error !== "seen") throw new Error(`${name}: ${error}`);
  say({ kind: "open", case: name, opens, error });
}
sentinel = false;

// The timer.
const last = "(SELECT max(id) FROM schema_migration)";
const setups: Record<string, Json> = {
  fresh: {},
  "up-to-date": { opened: true },
  "last-missing": { opened: true, sql: [`DELETE FROM schema_migration WHERE id = ${last}`] },
  "ledger-empty": { opened: true, sql: ["DELETE FROM schema_migration"] },
  "ledger-gone": { opened: true, sql: ["DROP TABLE schema_migration"] },
  "newer-entry": { opened: true, sql: ["INSERT INTO schema_migration (id, checksum, time_applied) VALUES ('9999_later', 'x', 1)"] },
  "other-checksum": { opened: true, sql: [`UPDATE schema_migration SET checksum = 'x' WHERE id = ${last}`] },
  "no-database": { text: "this is a text and no database at all, long enough to be read as a header of one hundred bytes and more\n" },
  directory: { directory: true },
  locked: { opened: true, locked: true },
};
for (const call of ["openStartupSessionStore", "openStartupZCodeProtocolSessionStore"])
  for (const [name, setup] of Object.entries(setups)) {
    if (call !== "openStartupSessionStore" && !["fresh", "locked", "directory"].includes(name)) continue;
    const dbPath = enter(`timer-${call}-${name}`);
    await prepare(dbPath, setup);
    const { events, logger } = recorder();
    freeze();
    const row: Json = {};
    try { row.value = answer(await startup[call](configOf(dbPath), new StartupTimer(logger, base, 0))); } catch (error: Json) { row.error = String(error?.message); }
    const waited = virtual;
    thaw();
    release();
    say({ kind: "timer", case: name, call, setup, events, waited, ...row });
  }
fs.writeFileSync(`${process.cwd()}/lanes/t23/startup_store_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows, ${LOG.join("\n").length} characters`);
process.exit(0);
