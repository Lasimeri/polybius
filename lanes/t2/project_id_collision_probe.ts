// Lane t2, fourteenth brief: what the ORIGINAL does with two directories whose slugs agree in
// their first 80 UTF-16 units. Two original functions build a project id:
// core/src/runtime/helpers/project.ts `projectIdFromDirectory` (session row projectID, hence the
// rules through `session.projectID`) and bootstrap/src/app/paths.ts `projectIdFromDirectory`
// (create-app.ts:257, the mode row). Part 1 prints both for synthetic directory strings (the same
// strings the Rust tests use) and, as an independent control for the port's new settings id, the
// SHA-256 of each full string from bun's node:crypto (not ring). Part 2 runs the real bootstrap
// app over a REAL FILE DATABASE under lanes/t2/scratch with two long sibling directories.
// Refuses to run unless HOME is lanes/t2/scratch/projid-home.
// Run: HOME=$PWD/lanes/t2/scratch/projid-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t2/project_id_collision_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { createHash } from "node:crypto";
import { Database } from "bun:sqlite";

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const home = process.env.HOME ?? "";
if (home !== `${scratch}projid-home` || homedir() !== home) {
  console.log(`REFUSED: HOME must be ${scratch}projid-home`);
  process.exit(2);
}
mkdirSync(home, { recursive: true });

const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const core = await import(`${R}/core/src/runtime/helpers/project.ts`);
const boot = await import(`${R}/bootstrap/src/app/paths.ts`);
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const out = (key: string, value: unknown) => console.log(`${key} ${JSON.stringify(value)}`);
const sha16 = (text: string) => createHash("sha256").update(text, "utf8").digest("hex").slice(0, 16);
// The port's settings id (brief 14 as decided by the coordinator 2026-12-01 14:35: every
// directory, `~` separator), computed here independently of the Rust code.
const portSettingsId = (directory: string) =>
  `proj_${(core.slugify(directory) as string).slice(0, 63)}~${sha16(directory)}`;

// ---- Part 0: the output alphabet of the original's slugify over every Unicode scalar value -----
{
  const seen = new Set<string>();
  let values = 0;
  for (let cp = 0; cp <= 0x10ffff; cp += 1) {
    if (cp >= 0xd800 && cp <= 0xdfff) continue;
    values += 1;
    const ch = String.fromCodePoint(cp);
    for (const input of [ch, `a${ch}b`]) {
      for (const out of core.slugify(input) as string) seen.add(out);
    }
  }
  const alphabet = [...seen].sort().join("");
  out("slugify.alphabet", { values, size: seen.size, alphabet, hasTilde: seen.has("~") });
}

// ---- Part 1: pure ids --------------------------------------------------------------------------
const cases: [string, string][] = [
  ["long.project", `/w/${"d".repeat(90)}/project`],
  ["long.other", `/w/${"d".repeat(90)}/other`],
  ["short", "/w/proj"],
  ["slug80", `/${"a".repeat(80)}`],
  ["slug81", `/${"a".repeat(81)}`],
  ["root", "/"],
  ["cjk", `/${String.fromCodePoint(0x65e5, 0x672c)}`],
  ["upper.long", `/W/${"D".repeat(90)}/Project`],
  // Short directories the original's slug folds together (kept by the brief: slug <= 80).
  ["short.nested", "/w/a/b"],
  ["short.dash", "/w/a-b"],
  ["short.space", "/w/a b"],
  ["short.upper", "/W/A/B"],
  ["short.trailing", "/w/a/b/"],
  // An 80-unit slug shaped like a long id (63 units, "_", 16 hex digits of long.project).
  ["slug80.shaped", `/w-${"d".repeat(61)}_3b8deb8516b4afff`],
  // Directory names shaped like a settings id of the new form (that of /w/a/b).
  ["shaped.bare", "proj_w-a-b~0fce286df23b7a56"],
  ["shaped.rooted", "/proj_w-a-b~0fce286df23b7a56"],
  ["shaped.slug", "/w/a-b~0fce286df23b7a56"],
];
let checks = 0;
let failed = 0;
for (const [name, directory] of cases) {
  const slug = core.slugify(directory) as string;
  const c = core.projectIdFromDirectory(directory) as string;
  const b = boot.projectIdFromDirectory(directory) as string;
  out(`id.${name}`, { slugLen: slug.length, core: c, bootstrap: b, same: c === b, sha16: sha16(directory), port: portSettingsId(directory), portLen: portSettingsId(directory).length });
}
const shared = core.projectIdFromDirectory(cases[0][1]) === core.projectIdFromDirectory(cases[1][1]);
out("id.long.shared_by_original", shared);
checks += 1;
if (!shared) failed += 1;

// ---- Part 2: the real app, two long sibling directories on one file database ---------------------
// The scratch base alone slugs to 60 units: keep the root short so that C stays under 80.
const root = `${scratch}p${Date.now() % 100000}`;
const deep = `${root}/${"d".repeat(40)}`;
const dirA = `${deep}/project`;
const dirB = `${deep}/other`;
const dirC = `${root}/c`;
for (const dir of [dirA, dirB, dirC, `${root}/db`]) mkdirSync(dir, { recursive: true });
const mask = (text: string) => text.split(core.slugify(root)).join("<ROOT>").split(root).join("<ROOT>");
out("app.slugLen", { A: core.slugify(dirA).length, B: core.slugify(dirB).length, C: core.slugify(dirC).length, commonPrefixOfAandB: core.slugify(deep).length + 1 });
const dbPath = `${root}/db/db.sqlite`;
const store = await storage.SqliteSessionStore.openStartup({ dbPath });
const db = new Database(dbPath, { readonly: true });
const generate = async () => ({ finishReason: "stop", text: "ok", usage: { inputTokens: 1, outputTokens: 1 } });
type App = Record<string, (...args: never[]) => Promise<unknown>> & {
  runtime: { getMode(): string; executeTurn(text: string): Promise<unknown> };
};
const make = async (dir: string, name: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir },
    sessionId: createSessionId(name),
  })) as App;

const a = await make(dirA, "projid-a");
out("app.A.start", a.runtime.getMode());
// ("plan" only turns planning on and keeps the mode: edit is a mode of its own.)
await a.setMode("edit" as never);
out("app.A.after.setMode.edit", a.runtime.getMode());
const b = await make(dirB, "projid-b");
out("app.B.start", b.runtime.getMode());
const c = await make(dirC, "projid-c");
out("app.C.start", c.runtime.getMode());
checks += 2;
if (b.runtime.getMode() !== "edit") failed += 1;
if (c.runtime.getMode() === "edit") failed += 1;

// Rules: saved for A's id (the session's projectID), read for B's.
await store.saveProjectPermission({
  projectID: core.projectIdFromDirectory(dirA),
  permission: { version: 1, allow: [{ toolName: "Bash" }] } as never,
});
out("rules.read.for.B", await store.getProjectPermission(core.projectIdFromDirectory(dirB)));
out("rules.read.for.C", await store.getProjectPermission(core.projectIdFromDirectory(dirC)));

// The session row's projectID after one turn in A.
let turn = "ok";
try {
  await a.runtime.executeTurn("probe prompt");
} catch (error) {
  turn = `failed: ${(error as Error).message}`;
}
out("app.A.turn", turn);
const rows = db.query("select scope, scope_id, namespace, key, value from local_setting order by namespace, key").all() as Record<string, string>[];
for (const row of rows) {
  out("row", { ...row, scope_id: mask(row.scope_id), idIsA: row.scope_id === core.projectIdFromDirectory(dirA), idIsB: row.scope_id === core.projectIdFromDirectory(dirB) });
}
const sessions = db.query("select project_id from session").all() as { project_id: string }[];
for (const s of sessions) {
  out("session.project_id", { masked: mask(s.project_id), len: s.project_id.length, isCoreIdOfA: s.project_id === core.projectIdFromDirectory(dirA) });
}
out("checks", { checks, failed });
