// Lane t2, fifteenth brief, part 2 (R-CFG-14): the original's createConfig on the cases where
// chat_mcp's own reader and ScreenConfig disagree (and a few where they agree), so that the port
// follows the original. Scratch only: HOME, every file and every working directory live under
// lanes/t2/scratch (refuses otherwise). No server is started, nothing is contacted.
// Run: HOME=$PWD/lanes/t2/scratch/cfg-home ./x js lanes/t2/config_reader_probe.ts
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const home = process.env.HOME ?? "";
if (home !== `${scratch}cfg-home` || homedir() !== home) {
  console.log(`REFUSED: HOME must be ${scratch}cfg-home`);
  process.exit(2);
}
mkdirSync(home, { recursive: true });
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createConfig } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/config/config-factory.ts`);
const { getSessionDbPath } = await import(`${R}/bootstrap/src/app/session-store.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}cfg/${stamp}`;
const outDir = `${scratch}cfg-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
const mask = (s: string) => s.split(root).join("<R>").split(home).join("<HOME>");
let lines = 0;
const out = (label: string, value: unknown) => {
  lines += 1;
  appendFileSync(outFile, `${label}\t${mask(JSON.stringify(value) ?? "undefined")}\n`);
};

type Case = [label: string, user: string | null, project: [string, string][], cwd: string];
const cases: Case[] = [
  ["a-user-invalid-elsewhere", `{"ui":{"theme":5},"mcp":{"servers":{"u":{"command":"x"}}}}`, [], "repo"],
  ["b-user-not-json", `{"mcp": {`, [], "repo"],
  ["c-features-mcp-string", `{"features":{"mcp":"no"},"mcp":{"servers":{"u":{"command":"x"}}}}`, [], "repo"],
  ["d-servers-array", `{"mcp":{"servers":[1]}}`, [], "repo"],
  ["e-last-project-without-mcp", null, [["repo/zcode.json", `{"mcp":{"servers":{"p":{"command":"p"}}}}`], ["repo/sub/zcode.json", `{"ui":{"locale":"en-US"}}`]], "repo/sub"],
  ["f-empty-mcp-later", null, [["repo/zcode.json", `{"mcp":{"servers":{"p":{"command":"p"}}}}`], ["repo/sub/zcode.json", `{"mcp":{}}`]], "repo/sub"],
  ["g-project-features-off", `{"features":{"mcp":true},"mcp":{"servers":{"u":{"command":"x"}}}}`, [["repo/zcode.json", `{"features":{"mcp":false}}`]], "repo"],
  ["h-same-dir-both-files", null, [["repo/zcode.json", `{"mcp":{"servers":{"a":{"command":"a"}}}}`], ["repo/.zcode/config.json", `{"mcp":{"servers":{"b":{"command":"b"}}}}`]], "repo"],
  ["i-project-invalid-elsewhere", null, [["repo/zcode.json", `{"permission":{"mode":"bogus"},"mcp":{"servers":{"p":{"command":"p"}}}}`]], "repo"],
  ["j-project-not-json", null, [["repo/zcode.json", "nope"]], "repo"],
  ["k-mcp-not-object", `{"mcp":5}`, [], "repo"],
  ["l-root-array", "[1,2]", [], "repo"],
  ["n-no-git", null, [["loose/zcode.json", `{"mcp":{"servers":{"up":{"command":"up"}}}}`], ["loose/in/zcode.json", `{"mcp":{"servers":{"in":{"command":"in"}}}}`]], "loose/in"],
  ["o-user-unknown-key", `{"bogusKey":1,"mcp":{"servers":{"u":{"command":"x"}}}}`, [], "repo"],
  ["p-invalid-user-shadow", `{"mcp":{"servers":{"s":{"type":"stdio"}}}}`, [["repo/zcode.json", `{"mcp":{"servers":{"s":{"command":"p"}}}}`]], "repo"],
  ["q-project-cwd-and-http", null, [["repo/.zcode/config.json", `{"mcp":{"servers":{"c":{"command":"c","cwd":"../x"},"h":{"url":"http://127.0.0.1:9/m"}}}}`]], "repo"],
];

const diagnostics = (list: unknown) =>
  ((list as Array<Record<string, unknown>>) ?? []).map((d) => ({ code: d.code, path: d.path, message: d.message, filePath: d.filePath }));
let checks = 0;
for (const [label, user, project, cwd] of cases) {
  const dir = `${root}/${label}`;
  mkdirSync(`${dir}/repo/.git`, { recursive: true });
  mkdirSync(`${dir}/home/.zcodium/cli`, { recursive: true });
  const userPath = `${dir}/home/.zcodium/cli/config.json`;
  if (user !== null) writeFileSync(userPath, user);
  for (const [path, body] of project) {
    mkdirSync(`${dir}/${path}`.slice(0, `${dir}/${path}`.lastIndexOf("/")), { recursive: true });
    writeFileSync(`${dir}/${path}`, body);
  }
  mkdirSync(`${dir}/${cwd}`, { recursive: true });
  const result = createConfig({ workingDirectory: `${dir}/${cwd}`, env: {}, userConfigPath: userPath });
  const m = (s: string) => s.split(dir).join("<C>");
  const put = (key: string, value: unknown) => out(`${label}.${key}`, JSON.parse(m(JSON.stringify(value) ?? "null")));
  put("servers", result.config.mcp.servers);
  put("sources", result.sources.mcp?.serverSources);
  put("features.mcp", result.config.features?.mcp);
  put("userDiagnostics", diagnostics(result.sources.user?.diagnostics));
  put("projectDiagnostics", diagnostics(result.sources.project?.diagnostics));
  put("projectPaths", result.sources.project?.paths);
  put("projectPath", result.sources.project?.path);
  checks += 1;
}
// ---------- S (R-CFG-15): storage.sessionDbPath where the former own reader may differ ----------
type DbCase = [label: string, user: string | null, project: [string, string][], env: Record<string, string>];
const dbCases: DbCase[] = [
  ["s1-user-invalid-elsewhere", `{"ui":{"theme":5},"storage":{"sessionDbPath":"/abs/u.sqlite"}}`, [], {}],
  ["s2-project-invalid-elsewhere", `{"storage":{"sessionDbPath":"/abs/u.sqlite"}}`, [["repo/zcode.json", `{"permission":{"mode":"bogus"},"storage":{"sessionDbPath":"/abs/p.sqlite"}}`]], {}],
  ["s3-env-blank", null, [], { ZCODE_SESSION_DB_PATH: "  " }],
  ["s4-env-padded", null, [], { ZCODE_SESSION_DB_PATH: "  /abs/e.sqlite  " }],
  ["s5-later-storage-without-key", null, [["repo/zcode.json", `{"storage":{"sessionDbPath":"/abs/r.sqlite"}}`], ["repo/sub/zcode.json", `{"storage":{"dir":"/abs/dir"}}`]], {}],
  ["s6-user-number-project-abs", `{"storage":{"sessionDbPath":5}}`, [["repo/zcode.json", `{"storage":{"sessionDbPath":"/abs/p.sqlite"}}`]], {}],
];
for (const [label, user, project, env] of dbCases) {
  const dir = `${root}/${label}`;
  mkdirSync(`${dir}/repo/sub/.git`.replace("/sub/.git", "/.git"), { recursive: true });
  mkdirSync(`${dir}/repo/sub`, { recursive: true });
  mkdirSync(`${dir}/home/.zcodium/cli`, { recursive: true });
  const userPath = `${dir}/home/.zcodium/cli/config.json`;
  if (user !== null) writeFileSync(userPath, user);
  for (const [path, body] of project) writeFileSync(`${dir}/${path}`, body);
  const result = createConfig({ workingDirectory: `${dir}/repo/sub`, env, userConfigPath: userPath });
  const m = (s: string) => s.split(dir).join("<C>");
  out(`${label}.sessionDbPath`, JSON.parse(m(JSON.stringify(result.config.storage.sessionDbPath) ?? "null")));
  // The path the original opens (getSessionDbPath with the working directory; `~/` = HOME).
  out(`${label}.resolved`, m(getSessionDbPath(result, `${dir}/repo/sub`)).split(home).join("<HOME>"));
  out(`${label}.diagnostics`, JSON.parse(m(JSON.stringify([...diagnostics(result.sources.user?.diagnostics), ...diagnostics(result.sources.project?.diagnostics)]))));
  checks += 1;
}
out("checks", { cases: cases.length + dbCases.length, printed: checks, lines: lines + 1 });
console.log(`printout\t${outFile}\tcases ${checks} of ${cases.length + dbCases.length}`);
