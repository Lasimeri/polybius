// Lane t4, part 1: the ORIGINAL configuration adapters (createConfig of
// packages/adapters/src/config) over scratch files: defaults, every key, precedence of user /
// project / environment / CLI layers, the merge of each object key, several project files,
// diagnostics of wrong values, legacy spellings, environment parsing. Every file lives under
// lanes/t4/scratch/config/<stamp>; HOME is a scratch directory (guard.ts refuses otherwise).
// Each case prints the keys of the effective config that differ from the defaults (dotted path
// = JSON value), the diagnostics and the project paths. Printout (masked):
// lanes/t4/scratch/config-out/<stamp>.txt; stdout: the case count and the printout path.
// Run: env -i HOME=$PWD/lanes/t4/scratch/config-home PATH=$PATH ./x js lanes/t4/config_probe.ts
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { PK, scratch } from "./guard.ts";

const A = `${PK}/bootstrap/node_modules/@zcode/adapters/src/config`;
const { createConfig, resolveWorkspaceStorageDir } = await import(`${A}/config-factory.ts`);
const { parseEnvConfig, getToolConcurrencyConfig } = await import(`${A}/env-config.adapter.ts`);
const { DefaultRuntimeConfig } = await import(`${PK}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { createConfigCliOverrides } = await import(`${PK}/bootstrap/src/app/app-config-options.ts`);
const { prepareCliRuntimeEnv } = await import(`${PK}/cli/src/env.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/config/${stamp}`;
const outDir = `${scratch}/config-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
const mask = (s: string) => s.split(root).join("<ROOT>").split(process.env.HOME!).join("<HOME>");
let lines = 0;
const out = (label: string, value: unknown, max = 1500) => {
  const s = mask(typeof value === "string" ? value : (JSON.stringify(value) ?? "undefined"));
  lines += 1;
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};
const writeText = (path: string, text: string) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
};
const diff = (a: unknown, b: unknown, path: string, rows: string[]) => {
  const isObj = (v: unknown) => typeof v === "object" && v !== null && !Array.isArray(v);
  if (isObj(a) && isObj(b)) {
    const keys = [...new Set([...Object.keys(a as object), ...Object.keys(b as object)])];
    for (const k of keys) diff((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k], path ? `${path}.${k}` : k, rows);
    return;
  }
  if (JSON.stringify(a) !== JSON.stringify(b)) rows.push(`${path}=${JSON.stringify(b)}`);
};
const defaults = createConfig({ workingDirectory: `${root}/empty`, env: {}, skipUserConfig: true }).config;

type Files = Record<string, unknown>; // relative path under the case dir -> JSON value or raw text (string starting with "RAW:")
let cases = 0;
const run = (
  name: string,
  spec: { user?: unknown; files?: Files; env?: Record<string, string>; cli?: unknown; cwd?: string; projectConfigPath?: string },
) => {
  cases += 1;
  const dir = `${root}/${name}`;
  mkdirSync(`${dir}/repo/.git`, { recursive: true });
  const userPath = `${dir}/user/config.json`;
  if (spec.user !== undefined) writeText(userPath, typeof spec.user === "string" && spec.user.startsWith("RAW:") ? spec.user.slice(4) : `${JSON.stringify(spec.user, null, 2)}\n`);
  for (const [rel, value] of Object.entries(spec.files ?? {})) {
    writeText(`${dir}/${rel}`, typeof value === "string" && value.startsWith("RAW:") ? value.slice(4) : `${JSON.stringify(value, null, 2)}\n`);
  }
  const cwd = `${dir}/${spec.cwd ?? "repo"}`;
  mkdirSync(cwd, { recursive: true });
  try {
    const r = createConfig({
      workingDirectory: cwd,
      env: spec.env ?? {},
      userConfigPath: userPath,
      ...(spec.cli ? { cliOverrides: spec.cli } : {}),
      ...(spec.projectConfigPath ? { projectConfigPath: `${dir}/${spec.projectConfigPath}` } : {}),
    });
    const rows: string[] = [];
    diff(defaults, r.config, "", rows);
    out(`${name}.config`, rows);
    const diags = [...r.sources.user.diagnostics, ...r.sources.project.diagnostics].map((d: Record<string, unknown>) => ({ ...d }));
    if (diags.length) out(`${name}.diagnostics`, diags);
    out(`${name}.sources`, { userLoaded: r.sources.user.loaded, projectPaths: r.sources.project.paths, env: r.sources.env, cli: r.sources.cli, mcpSources: r.sources.mcp.serverSources });
  } catch (error) {
    out(`${name}.THROWS`, error instanceof Error ? `${error.name}: ${error.message}` : String(error));
  }
};

out("defaults", defaults, 5000);

// 1. every key, valid, in the user file
const everyKey = {
  $schema: "https://example.invalid/schema.json",
  modelStream: { idleTimeoutMs: 1234 },
  permission: { mode: "plan", allowedTools: ["Read"], disallowedTools: ["Bash"], autoApproveHighRisk: true, allowMediumRiskInAuto: true },
  storage: { dir: "/s/dir", sessionDbPath: "/s/db.sqlite" },
  network: { httpProxy: "http://127.0.0.1:3128", noProxy: "localhost", caCertFile: "/s/ca.pem", timeout: 5000 },
  features: { compact: false, rewind: false, subagent: false, memory: false, skill: false, mcp: false },
  memory: { use: false },
  mcp: { servers: { one: { type: "stdio", command: "echo", args: ["x"] } } },
  plugins: { enabled: false, dirs: ["/p1"], enabledPlugins: { "a@m": true }, extraKnownMarketplaces: { m: { source: { source: "directory", path: "/m" } } }, options: { "a@m": { k: 1 } }, suppressedBuiltins: ["b@m"] },
  skills: { enabled: false, includeInstructions: false, metadataBudget: 999, roots: ["/r"] },
  skill: { "/abs/SKILL.md": { enable: false } },
  command: { "/abs/cmd.md": { enable: false } },
  logging: { level: "debug", format: "json" },
  ui: { locale: "zh-CN", theme: "dark" },
  toolConcurrency: { maxConcurrency: 3 },
  modelAnomalyGuard: { toolCallWarningThreshold: 7, repeatedToolCallWarningThreshold: 2, maxBudgetWarningsPerTurn: 0 },
  hooks: { enabled: true, timeoutMs: 1000, maxOutputBytes: 100, events: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } },
};
run("everykey-user", { user: everyKey });
run("everykey-project", { files: { "repo/zcode.json": everyKey } });

// 2. per object key: user sets two fields, project sets one other field of the same object
const pairs: Array<[string, unknown, unknown]> = [
  ["modelStream", { idleTimeoutMs: 1 }, { idleTimeoutMs: 2 }],
  ["permission", { mode: "plan", allowedTools: ["Read"] }, { disallowedTools: ["Bash"] }],
  ["storage", { dir: "/u/dir", sessionDbPath: "/u/db" }, { sessionDbPath: "/p/db" }],
  ["network", { httpProxy: "http://u:1", timeout: 111 }, { noProxy: "p" }],
  ["features", { compact: false, mcp: false }, { rewind: false }],
  ["skills", { enabled: false, metadataBudget: 5 }, { roots: ["/p"] }],
  ["logging", { level: "debug", format: "json" }, { level: "warn" }],
  ["ui", { locale: "zh-CN", theme: "dark" }, { theme: "light" }],
  ["toolConcurrency", { maxConcurrency: 2 }, { maxConcurrency: 4 }],
  ["modelAnomalyGuard", { toolCallWarningThreshold: 9, maxBudgetWarningsPerTurn: 1 }, { repeatedToolCallWarningThreshold: 8 }],
  ["skill", { "/u/SKILL.md": { enable: false } }, { "/p/SKILL.md": { enable: false } }],
  ["command", { "/u/c.md": { enable: false } }, { "/p/c.md": { enable: false } }],
  ["plugins", { dirs: ["/u"], enabledPlugins: { "u@m": true }, options: { "x@m": { a: 1, b: 2 } } }, { dirs: ["/p"], enabledPlugins: { "p@m": false }, options: { "x@m": { b: 3 } }, extraKnownMarketplaces: { pm: { source: { source: "directory", path: "/pm" } } } }],
  ["hooks", { enabled: true, events: { Stop: [{ hooks: [{ type: "command", command: "u" }] }] } }, { enabled: false, events: { Stop: [{ hooks: [{ type: "command", command: "p" }] }] } }],
  ["mcp", { servers: { u: { command: "u" }, both: { command: "u-both" } } }, { servers: { p: { command: "p" }, both: { command: "p-both" } } }],
  ["memory", { use: false }, {}],
];
for (const [key, u, p] of pairs) run(`merge-${key}`, { user: { [key]: u }, files: { "repo/zcode.json": { [key]: p } } });

// 3. four project files: repo/zcode.json, repo/.zcode/config.json, repo/sub/zcode.json, repo/sub/.zcode/config.json
run("project-four-files", {
  cwd: "repo/sub",
  files: {
    "repo/zcode.json": { permission: { mode: "plan" }, logging: { level: "debug" }, mcp: { servers: { a: { command: "a" } } }, ui: { theme: "dark" } },
    "repo/.zcode/config.json": { permission: { allowedTools: ["Read"] }, network: { timeout: 7 } },
    "repo/sub/zcode.json": { logging: { format: "json" }, mcp: { servers: { b: { command: "b" } } }, toolConcurrency: { maxConcurrency: 2 } },
    "repo/sub/.zcode/config.json": { features: { compact: false }, ui: { locale: "zh-CN" } },
  },
});
run("project-no-git", { cwd: "nogit/inner", files: { "nogit/zcode.json": { logging: { level: "warn" } }, "nogit/inner/zcode.json": { ui: { theme: "light" } } } });
run("project-explicit-path", { projectConfigPath: "elsewhere/x.json", files: { "elsewhere/x.json": { logging: { level: "error" } }, "repo/zcode.json": { logging: { level: "warn" }, ui: { theme: "dark" } } } });
run("project-git-file", { cwd: "wt/sub", files: { "wt/.git": "RAW:gitdir: /nowhere\n", "wt/zcode.json": { logging: { level: "warn" } } } });

// 4. layers for one key: default < user < project < env < cli
run("layers-mode", { user: { permission: { mode: "plan" } }, files: { "repo/zcode.json": { permission: { mode: "edit" } } }, cli: createConfigCliOverrides({ runtimeConfig: { mode: "guarded" } }) });
run("layers-cli-permission-replaces", { user: { permission: { mode: "plan", allowedTools: ["Read"] } }, cli: createConfigCliOverrides({ runtimeConfig: { toolDisallowlist: ["Bash"] } }) });
run("layers-cli-locale", { user: { ui: { locale: "zh-CN", theme: "dark" } }, cli: createConfigCliOverrides({ uiLocale: "en-US" }) });
run("layers-env-storage", { user: { storage: { dir: "/u/dir" } }, files: { "repo/zcode.json": { storage: { sessionDbPath: "/p/db" } } }, env: { ZCODE_SESSION_DB_PATH: "/e/db" } });
run("layers-env-network", { user: { network: { httpProxy: "http://u:1", caCertFile: "/u/ca", timeout: 9 } }, env: { ZCODE_NO_PROXY: "e" } });

// 5. environment parsing
const envCases: Record<string, Record<string, string>> = {
  all: { ZCODE_STORAGE_DIR: "/e/s", ZCODE_SESSION_DB_PATH: "/e/db", ZCODE_HTTP_PROXY: "http://e:1", ZCODE_NO_PROXY: "e", ZCODE_AGENT_CA_CERT: "/e/ca", ZCODE_HTTP_TIMEOUT: "42", ZCODE_LOG_FORMAT: "JSON", ZCODE_MAX_TOOL_CONCURRENCY: "6" },
  aliases: { ZCODE_SESSION_DB: "/e/alias-db", ZCODE_TIMEOUT: "43" },
  both_db_names_order1: { ZCODE_SESSION_DB_PATH: "/e/first", ZCODE_SESSION_DB: "/e/second" },
  bad_numbers: { ZCODE_HTTP_TIMEOUT: "abc", ZCODE_MAX_TOOL_CONCURRENCY: "-3" },
  empty_values: { ZCODE_STORAGE_DIR: "", ZCODE_HTTP_TIMEOUT: "", ZCODE_LOG_FORMAT: "" },
  log_format_other: { ZCODE_LOG_FORMAT: "xml" },
  zcodium_names: { ZCODIUM_STORAGE_DIR: "/e/zcodium-s", ZCODIUM_DATA_BASE_DIR: "/e/base" },
  unrelated: { ZCODE_LOG_LEVEL: "debug", ZCODE_PERMISSION_MODE: "plan", ZCODE_UI_LOCALE: "zh-CN" },
};
for (const [name, env] of Object.entries(envCases)) {
  out(`env-${name}.parseEnvConfig`, parseEnvConfig(env));
  run(`env-${name}`, { env });
}
out("env.getToolConcurrencyConfig(process.env)", getToolConcurrencyConfig());
const prepared = (env: Record<string, string>, argv: string[]) => {
  const p = prepareCliRuntimeEnv(env, argv);
  return Object.fromEntries(Object.entries(p).filter(([k]) => /ZCODE|ZCODIUM/.test(k)));
};
out("prepareCliRuntimeEnv.zcodium-storage", prepared({ ZCODIUM_STORAGE_DIR: "/e/zs" }, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.zcode-storage", prepared({ ZCODE_STORAGE_DIR: "/e/s" }, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.beta-flag", prepared({ ZCODE_BETA: "1" }, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.beta-env", prepared({ ZCODE_ENV: "beta" }, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.beta-argv", prepared({}, ["bun", "/x/zcode-beta"]));
out("prepareCliRuntimeEnv.plain", prepared({}, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.runtime-env", prepared({ ZCODE_RUNTIME_ENV: "development" }, ["bun", "/x/zcode"]));
out("prepareCliRuntimeEnv.passthrough", prepared({ ZCODE_TOOL_ENV_PASSTHROUGH_JSON: JSON.stringify({ FOO: "bar" }), ZCODE_SESSION_ID: "x", ZCODE_PROJECT_DIR: "/y" }, ["bun", "/x/zcode"]));

// 6. wrong values: each key with a wrong type, and broken files
const wrong: Array<[string, unknown]> = [
  ["permission.mode", { permission: { mode: "bogus" } }],
  ["permission.mode.auto", { permission: { mode: "auto" } }],
  ["network.timeout", { network: { timeout: -1 } }],
  ["network.httpProxy.empty", { network: { httpProxy: "" } }],
  ["features.mcp", { features: { mcp: "yes" } }],
  ["features.unknown", { features: { telemetry: true } }],
  ["logging.level", { logging: { level: "trace" } }],
  ["ui.locale", { ui: { locale: "de-DE" } }],
  ["ui.locale.fa", { ui: { locale: "fa-IR" } }],
  ["skills.metadataBudget", { skills: { metadataBudget: 0 } }],
  ["skills.abs-path-toggle", { skills: { "/abs/one/SKILL.md": { enable: false }, relative: { enable: true } } }],
  ["toolConcurrency", { toolConcurrency: { maxConcurrency: 0 } }],
  ["modelAnomalyGuard", { modelAnomalyGuard: { toolCallWarningThreshold: 1.5 } }],
  ["modelStream", { modelStream: { idleTimeoutMs: "1" } }],
  ["storage.dir.empty", { storage: { dir: "" } }],
  ["hooks.bad-event", { hooks: { events: { Bogus: [] } } }],
  ["hooks.unknown-key", { hooks: { foo: 1 } }],
  ["top.unknown-keys", { model: "x/y", provider: { x: {} }, foo: 1, theme: "dark" }],
  ["top.array", [1, 2]],
  ["top.null", null],
  ["mcp.servers.array", { mcp: { servers: [] } }, ],
  ["mcp.server.bad", { mcp: { servers: { good: { command: "ok" }, bad: { type: "stdio" }, nourl: { type: "http" } } } }],
  ["mcp.server.legacy", { mcp: { servers: { l: { command: "c", environment: { A: "1" }, enable: false, enabled: true, timeout: 5, startup_timeout_sec: 9 }, r: { type: "remote", url: "http://127.0.0.1:1", http_headers: { H: "v" } }, u: { url: "http://127.0.0.1:2" } } } }],
  ["mcp.server.extra-key", { mcp: { servers: { x: { command: "c", bogus: 1 } } } }],
  ["plugins.legacy-cua", { plugins: { enabledPlugins: { "zcode-cua@zcode-plugins-official": true }, suppressedBuiltins: ["zcode-cua@zcode-plugins-official"], options: { "zcode-cua@zcode-plugins-official": { a: 1 } } } }],
];
for (const [name, value] of wrong) run(`wrong-${name}`, { user: value });
run("wrong-json-syntax", { user: "RAW:{ \"permission\": { \"mode\": \"plan\" }, }\n" });
run("wrong-json-comment", { user: "RAW:// comment\n{ \"permission\": { \"mode\": \"plan\" } }\n" });
run("wrong-empty-file", { user: "RAW:" });
run("wrong-bom", { user: `RAW:${String.fromCodePoint(0xfeff)}{ "permission": { "mode": "plan" } }\n` });
run("project-hooks-pending", { files: { "repo/zcode.json": { hooks: { events: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } }, logging: { level: "warn" } } } });
run("project-bad-file-others-kept", { cwd: "repo/sub", files: { "repo/zcode.json": { logging: { level: "warn" } }, "repo/sub/zcode.json": "RAW:{ bad" } });
run("project-mcp-cwd", { files: { "repo/zcode.json": { mcp: { servers: { rel: { command: "c", cwd: "tools" }, none: { command: "c" }, abs: { command: "c", cwd: "/abs" } } } }, "repo/.zcode/config.json": {} } });
run("user-mcp-cwd", { user: { mcp: { servers: { rel: { command: "c", cwd: "tools" } } } } });

// 7. resolveWorkspaceStorageDir (HOME-relative default; env and project win)
{
  const dir = `${root}/storage-dir/repo`;
  mkdirSync(`${dir}/.git`, { recursive: true });
  writeText(`${dir}/zcode.json`, JSON.stringify({ storage: { dir: "/p/storage" } }));
  out("resolveWorkspaceStorageDir.project", resolveWorkspaceStorageDir({ env: {}, workingDirectory: dir }));
  out("resolveWorkspaceStorageDir.env", resolveWorkspaceStorageDir({ env: { ZCODE_STORAGE_DIR: "/e/storage" }, workingDirectory: dir }));
  out("resolveWorkspaceStorageDir.none", resolveWorkspaceStorageDir({ env: {}, workingDirectory: `${root}/empty` }));
}
console.log(`cases ${cases}\tlines ${lines}\tprintout\tlanes/t4/scratch/config-out/${stamp}.txt`);
