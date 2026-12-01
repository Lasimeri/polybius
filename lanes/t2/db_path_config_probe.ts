// Lane t2, seventh brief: where the original puts the session database when the user config file
// (`~/.zcodium/cli/config.json`, key `storage.sessionDbPath`), a project config file
// (`.zcode/config.json` above the working directory) and the `ZCODE_` variables disagree.
// `getSessionDbPath(createConfig({ env, workingDirectory }))` as bootstrap/src/app/create-app.ts.
// Run: HOME=$PWD/lanes/t2/scratch/dbpath-home ./x js lanes/t2/db_path_config_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createConfig } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/config/index.ts`);
const { getSessionDbPath } = await import(`${R}/bootstrap/src/app/session-store.ts`);

const home = process.env.HOME ?? "";
if (!home.includes("/lanes/t2/scratch/") || !homedir().includes("/lanes/t2/scratch/")) {
  throw new Error("HOME must be a scratch directory under lanes/t2/scratch");
}
const userDir = `${home}/.zcodium/cli`;
const work = `${home}/work/sub`;
mkdirSync(userDir, { recursive: true });
mkdirSync(`${home}/work/.zcode`, { recursive: true });
mkdirSync(work, { recursive: true });
const cwd = process.cwd();
const show = (s: string) => s.split(home).join("<HOME>").split(cwd).join("<CWD>");

const cases: Array<[string, string | null, string | null, Record<string, string>]> = [
  ["none", null, null, {}],
  ["user.abs", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), null, {}],
  ["user.abs+env", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), null, { ZCODE_SESSION_DB_PATH: "/abs/e.sqlite" }],
  ["user.abs+envB", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), null, { ZCODE_SESSION_DB: "/abs/eb.sqlite" }],
  ["user.abs+envEmpty", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), null, { ZCODE_SESSION_DB_PATH: "" }],
  ["user.tilde", JSON.stringify({ storage: { sessionDbPath: "~/t/u.sqlite" } }), null, {}],
  ["user.rel", JSON.stringify({ storage: { sessionDbPath: "rel/u.sqlite" } }), null, {}],
  ["user.dotdot", JSON.stringify({ storage: { sessionDbPath: "/abs/x/../u.sqlite" } }), null, {}],
  ["user.empty", JSON.stringify({ storage: { sessionDbPath: "" } }), null, {}],
  ["user.number", JSON.stringify({ storage: { sessionDbPath: 7 } }), null, {}],
  ["user.badjson", "{ storage: ", null, {}],
  ["user.otherkey", JSON.stringify({ storage: { other: 1 }, model: "x" }), null, {}],
  ["project.abs", null, JSON.stringify({ storage: { sessionDbPath: "/abs/p.sqlite" } }), {}],
  ["user+project", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), JSON.stringify({ storage: { sessionDbPath: "/abs/p.sqlite" } }), {}],
  ["project.rel", null, JSON.stringify({ storage: { sessionDbPath: "prel/p.sqlite" } }), {}],
  ["project.abs+env", null, JSON.stringify({ storage: { sessionDbPath: "/abs/p.sqlite" } }), { ZCODE_SESSION_DB_PATH: "/abs/e.sqlite" }],
  ["project.empty+user", JSON.stringify({ storage: { sessionDbPath: "/abs/u.sqlite" } }), JSON.stringify({ storage: { sessionDbPath: "" } }), {}],
  ["project.jsonc", null, '{ // c\n "storage": { "sessionDbPath": "/abs/c.sqlite" } }', {}],
  ["user.tilde-only",JSON.stringify({ storage: { sessionDbPath: "~" } }), null, {}],
  ["user.tilde-user", JSON.stringify({ storage: { sessionDbPath: "~other/u.sqlite" } }), null, {}],
];
for (const [name, user, project, env] of cases) {
  writeFileSync(`${userDir}/config.json`, user ?? "{}");
  writeFileSync(`${home}/work/.zcode/config.json`, project ?? "{}");
  try {
    const result = createConfig({ env, workingDirectory: work });
    const diags = (result.diagnostics ?? []).length;
    console.log(`${name}\t${show(getSessionDbPath(result))}\tdiagnostics=${diags}`);
  } catch (error) {
    console.log(`${name}\tTHREW ${show(String(error)).slice(0, 200)}`);
  }
}
writeFileSync(`${userDir}/config.json`, "{}");
writeFileSync(`${home}/work/.zcode/config.json`, "{}");
