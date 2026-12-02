// Lane t4, fifth brief: what the ORIGINAL's configuration says about the source of a key, the file
// /locale writes, the project file of the project MCP servers, and a start without any home.
// Sections (each line: <section>.<case>[.<path>] TAB <JSON>):
// - K: the source of a key path, measured by the flip test on createConfig: every layer that
//   states the path (user file, each project file, the environment, the command line patch) is
//   rewritten with a different valid value, one at a time; the layers whose rewrite changes the
//   effective value are the sources ("default" when the path has a value and no layer changes it).
// - L: getLocaleConfigPath (the file the session's setLocale writes) and the file after
//   updateUiLocaleInFileConfig(path, "zh-CN").
// - M: which project file's `mcp` object supplies the project servers: every project file with an
//   own `mcp` object gets a server `zprobe` added, one at a time; the file whose `zprobe` reaches
//   the effective servers (source "project") is that file.
// - H (only with T4_NO_HOME=1 inside `unshare -U --map-user=<uid without passwd entry>`): what the
//   original does when os.homedir() throws (bun and node texts, createConfig variants, the CLI's
//   provider path step, the locale save, and the original command line program's start).
// Files live under lanes/t4/scratch/sources/<stamp> (H: nohome/<stamp>); printout masked
// (<ROOT>): lanes/t4/scratch/sources-out/<stamp>.txt (H: nohome-out/<stamp>.txt).
// Run from the repository root (guard.ts moves the working directory to lanes/t4/scratch/cwd):
//   env -i HOME=$PWD/lanes/t4/scratch/sources-home PATH=$PATH ./x js lanes/t4/config_sources_probe.ts
//   env -i PATH=$PATH T4_NO_HOME=1 unshare -U --map-user=54321 --map-group=54321 \
//     ./x js --preload ./lanes/t3/sea_stub.ts lanes/t4/config_sources_probe.ts
// (uid 54321 has no passwd entry, so os.homedir() really fails; no shim, no mock.)
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, relative } from "node:path";
import { PK, noHome, scratch } from "./guard.ts";

const A = `${PK}/bootstrap/node_modules/@zcode/adapters/src/config`;
const { createConfig } = await import(`${A}/config-factory.ts`);
const { updateUiLocaleInFileConfig, getDefaultConfigPath, resolvePath } = await import(
  `${A}/file-config.adapter.ts`
);
const { getLocaleConfigPath } = await import(`${PK}/bootstrap/src/app/locale-selection.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}/${noHome ? "nohome" : "sources"}/${stamp}`;
const outDir = `${scratch}/${noHome ? "nohome-out" : "sources-out"}`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
const mask = (s: string) => s.split(root).join("<ROOT>");
let lines = 0;
const out = (label: string, value: unknown) => {
  lines += 1;
  appendFileSync(outFile, `${label}\t${mask(JSON.stringify(value) ?? "undefined")}\n`);
};
const writeJson = (path: string, value: unknown) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
};
type Json = any;
const split = (path: string) => path.split(".");
const get = (o: Json, path: string[]) => path.reduce((v, k) => (v == null ? undefined : v[k]), o);
const has = (o: Json, path: string[]) => {
  let v = o;
  for (const k of path) {
    if (v === null || typeof v !== "object" || !Object.hasOwn(v, k)) return false;
    v = v[k];
  }
  return true;
};
const withValue = (o: Json, path: string[], value: Json): Json => {
  const copy = structuredClone(o);
  let v = copy;
  for (const k of path.slice(0, -1)) v = v[k];
  v[path[path.length - 1]!] = value;
  return copy;
};
const alt = (path: string, v: Json): Json => {
  if (path === "ui.locale") return v === "zh-CN" ? "en-US" : "zh-CN";
  if (path === "ui.theme") return v === "dark" ? "light" : "dark";
  if (path === "permission.mode") return v === "plan" ? "build" : "plan";
  if (typeof v === "boolean") return !v;
  if (typeof v === "number") return v >= 0 ? v + 1 : v - 1;
  if (typeof v === "string") return `${v}-alt`;
  if (Array.isArray(v)) return [...v, "/alt"];
  if (v && typeof v === "object") return { ...v, command: `${v.command ?? "x"}-alt` };
  return "alt";
};
const altVar = (value: string) =>
  /^[0-9]+$/u.test(value) ? String(Number(value) + 1) : `${value}-alt`;

type Spec = {
  user?: Json;
  files?: Record<string, Json>;
  env?: Record<string, string>;
  envPaths?: Record<string, string>; // key path -> variable that states it
  cli?: Json;
  cwd?: string;
};
const caseDir = (section: string, name: string) => `${root}/${section}/${name}`;
const userPathOf = (dir: string) => `${dir}/home/.zcodium/cli/config.json`;
const prepare = (dir: string, spec: Spec) => {
  mkdirSync(`${dir}/repo/.git`, { recursive: true });
  if (spec.user !== undefined) writeJson(userPathOf(dir), spec.user);
  for (const [rel, value] of Object.entries(spec.files ?? {})) writeJson(`${dir}/${rel}`, value);
  const cwd = `${dir}/${spec.cwd ?? "repo"}`;
  mkdirSync(cwd, { recursive: true });
  return cwd;
};
const load = (dir: string, spec: Spec, env = spec.env ?? {}, cli = spec.cli) =>
  createConfig({
    workingDirectory: `${dir}/${spec.cwd ?? "repo"}`,
    env,
    userConfigPath: userPathOf(dir),
    ...(cli ? { cliOverrides: cli } : {}),
  });

// ---------------------------------------------------------------- K: the source of a key path
const keyCase = (name: string, spec: Spec, paths: string[]) => {
  const dir = caseDir("K", name);
  prepare(dir, spec);
  const base = load(dir, spec);
  for (const dotted of paths) {
    const path = split(dotted);
    const value = get(base.config, path);
    const sources: string[] = [];
    const changed = (r: Json) => JSON.stringify(get(r.config, path)) !== JSON.stringify(value);
    if (spec.user !== undefined && has(spec.user, path)) {
      writeJson(userPathOf(dir), withValue(spec.user, path, alt(dotted, get(spec.user, path))));
      if (changed(load(dir, spec))) sources.push("user");
      writeJson(userPathOf(dir), spec.user);
    }
    for (const [rel, file] of Object.entries(spec.files ?? {})) {
      if (!has(file, path)) continue;
      writeJson(`${dir}/${rel}`, withValue(file, path, alt(dotted, get(file, path))));
      if (changed(load(dir, spec))) sources.push(`project:${rel}`);
      writeJson(`${dir}/${rel}`, file);
    }
    const variable = spec.envPaths?.[dotted];
    if (variable && spec.env?.[variable] !== undefined) {
      const env = { ...spec.env, [variable]: altVar(spec.env[variable]!) };
      if (changed(load(dir, spec, env))) sources.push("env");
    }
    if (spec.cli !== undefined && has(spec.cli, path)) {
      const cli = withValue(spec.cli, path, alt(dotted, get(spec.cli, path)));
      if (changed(load(dir, spec, spec.env ?? {}, cli))) sources.push("cli");
    }
    if (value !== undefined && sources.length === 0) sources.push("default");
    out(`K.${name}.${dotted}`, { value, sources });
  }
};

// ---------------------------------------------------------------- L: the file /locale writes
const localeCase = async (name: string, spec: Spec) => {
  const dir = caseDir("L", name);
  prepare(dir, spec);
  const r = load(dir, spec);
  const path = getLocaleConfigPath(r);
  const row: Json = {
    hasUiLocale: r.sources.project.hasUiLocale,
    uiLocalePath: r.sources.project.uiLocalePath ? relative(dir, r.sources.project.uiLocalePath) : null,
    path: relative(dir, path),
  };
  try {
    const persisted = await updateUiLocaleInFileConfig(path, "zh-CN");
    row.persisted = relative(dir, persisted.path);
    row.locale = persisted.locale;
    row.text = readFileSync(path, "utf8");
  } catch (error) {
    row.error = String(error);
  }
  row.userExists = existsSync(userPathOf(dir));
  out(`L.${name}`, row);
};

// ---------------------------------------------------------------- M: the project MCP file
const mcpCase = (name: string, spec: Spec) => {
  const dir = caseDir("M", name);
  prepare(dir, spec);
  const r = load(dir, spec);
  const supplying: string[] = [];
  for (const [rel, file] of Object.entries(spec.files ?? {})) {
    if (!has(file, ["mcp"])) continue;
    const next = structuredClone(file);
    next.mcp.servers = { ...(next.mcp.servers ?? {}), zprobe: { command: "zprobe" } };
    writeJson(`${dir}/${rel}`, next);
    const probe = load(dir, spec);
    if (probe.config.mcp.servers.zprobe && probe.sources.mcp.serverSources.zprobe === "project") {
      supplying.push(rel);
    }
    writeJson(`${dir}/${rel}`, file);
  }
  out(`M.${name}`, {
    servers: Object.keys(r.config.mcp.servers),
    serverSources: r.sources.mcp.serverSources,
    projectPath: r.sources.project.path ? relative(dir, r.sources.project.path) : null,
    supplying,
  });
};

const server = (command: string) => ({ command });
if (!noHome) {
  const idle = "modelStream.idleTimeoutMs";
  keyCase("none", {}, [idle, "ui.locale"]);
  keyCase("user-600000", { user: { modelStream: { idleTimeoutMs: 600000 } } }, [idle]);
  keyCase(
    "user-600000-project-empty",
    { user: { modelStream: { idleTimeoutMs: 600000 } }, files: { "repo/zcode.json": { modelStream: {} } } },
    [idle],
  );
  keyCase(
    "user-project",
    { user: { modelStream: { idleTimeoutMs: 5000 } }, files: { "repo/zcode.json": { modelStream: { idleTimeoutMs: 7000 } } } },
    [idle],
  );
  keyCase(
    "deeper-file-without-key",
    {
      user: { modelStream: { idleTimeoutMs: 5000 } },
      files: {
        "repo/zcode.json": { modelStream: { idleTimeoutMs: 7000 } },
        "repo/sub/.zcode/config.json": { ui: { theme: "dark" } },
      },
      cwd: "repo/sub",
    },
    [idle, "ui.theme", "ui.locale"],
  );
  keyCase("user-invalid", { user: { modelStream: { idleTimeoutMs: -1 } } }, [idle]);
  keyCase(
    "ui-object-replaced",
    { user: { ui: { locale: "zh-CN" } }, files: { "repo/zcode.json": { ui: { theme: "light" } } } },
    ["ui.locale", "ui.theme"],
  );
  keyCase(
    "env-storage",
    {
      user: { storage: { dir: "~/a", sessionDbPath: "~/s.db" } },
      env: { ZCODE_STORAGE_DIR: "/x" },
      envPaths: { "storage.dir": "ZCODE_STORAGE_DIR" },
    },
    ["storage.dir", "storage.sessionDbPath"],
  );
  keyCase(
    "cli-permission",
    { user: { permission: { mode: "build", allowedTools: ["Read"] } }, cli: { permission: { mode: "plan" } } },
    ["permission.mode", "permission.allowedTools"],
  );
  keyCase(
    "features",
    { user: { features: { mcp: false } }, files: { "repo/zcode.json": { features: { mcp: true } } } },
    ["features.mcp", "features.compact"],
  );
  keyCase(
    "plugin-dirs",
    { user: { plugins: { dirs: ["/u"] } }, files: { "repo/zcode.json": { plugins: { dirs: ["/p"] } } } },
    ["plugins.dirs", "plugins.enabled"],
  );
  keyCase(
    "mcp-deeper-servers",
    {
      files: {
        "repo/zcode.json": { mcp: { servers: { p: server("a") } } },
        "repo/sub/zcode.json": { mcp: { servers: { q: server("b") } } },
      },
      cwd: "repo/sub",
    },
    ["mcp.servers.p", "mcp.servers.q"],
  );
  keyCase(
    "mcp-deeper-ui",
    {
      files: {
        "repo/zcode.json": { mcp: { servers: { p: server("a") } } },
        "repo/sub/zcode.json": { ui: { theme: "dark" } },
      },
      cwd: "repo/sub",
    },
    ["mcp.servers.p"],
  );
  keyCase(
    "mcp-user-shadows",
    { user: { mcp: { servers: { u: server("user") } } }, files: { "repo/zcode.json": { mcp: { servers: { u: server("project") } } } } },
    ["mcp.servers.u"],
  );
  keyCase(
    "env-concurrency",
    {
      user: { toolConcurrency: { maxConcurrency: 3 } },
      env: { ZCODE_MAX_TOOL_CONCURRENCY: "4" },
      envPaths: { "toolConcurrency.maxConcurrency": "ZCODE_MAX_TOOL_CONCURRENCY" },
    },
    ["toolConcurrency.maxConcurrency"],
  );

  await localeCase("no-project", { user: { ui: { locale: "en-US" }, logging: { level: "debug" } } });
  await localeCase("project-declares", {
    user: { ui: { locale: "en-US" } },
    files: { "repo/zcode.json": { ui: { locale: "en-US", theme: "dark" }, features: { mcp: false } } },
  });
  await localeCase("project-declares-no-user-file", {
    files: { "repo/.zcode/config.json": { ui: { locale: "en-US" } } },
  });
  await localeCase("deeper-ui-without-locale", {
    user: { ui: { locale: "en-US" } },
    files: { "repo/zcode.json": { ui: { locale: "en-US" } }, "repo/sub/zcode.json": { ui: { theme: "dark" } } },
    cwd: "repo/sub",
  });
  await localeCase("deeper-file-without-ui", {
    files: { "repo/zcode.json": { ui: { locale: "en-US" } }, "repo/sub/zcode.json": { features: { mcp: false } } },
    cwd: "repo/sub",
  });
  await localeCase("two-files-one-directory", {
    files: { "repo/zcode.json": { ui: { locale: "en-US" } }, "repo/.zcode/config.json": { ui: { locale: "en-US" } } },
  });
  await localeCase("project-invalid-locale", {
    user: { ui: { locale: "en-US" } },
    files: { "repo/zcode.json": { ui: { locale: "fr-FR" } } },
  });
  await localeCase("project-theme-only", {
    files: { "repo/zcode.json": { ui: { theme: "dark" } } },
  });

  mcpCase("deeper-ui", {
    files: { "repo/zcode.json": { mcp: { servers: { p: server("a") } } }, "repo/sub/zcode.json": { ui: { theme: "dark" } } },
    cwd: "repo/sub",
  });
  mcpCase("deeper-servers", {
    files: { "repo/zcode.json": { mcp: { servers: { p: server("a") } } }, "repo/sub/zcode.json": { mcp: { servers: { q: server("b") } } } },
    cwd: "repo/sub",
  });
  mcpCase("deeper-empty-mcp", {
    files: { "repo/zcode.json": { mcp: { servers: { p: server("a") } } }, "repo/sub/zcode.json": { mcp: {} } },
    cwd: "repo/sub",
  });
  mcpCase("one-directory", {
    files: { "repo/zcode.json": { mcp: { servers: { p: server("a") } } }, "repo/.zcode/config.json": { mcp: { servers: { q: server("b") } } } },
  });
  mcpCase("user-only", { user: { mcp: { servers: { u: server("u") } } } });
} else {
  // ---------------------------------------------------------------- H: no home at all
  const attempt = (label: string, run: () => Json) => {
    try {
      out(label, { ok: run() });
    } catch (error) {
      const e = error as { name?: string; message?: string; code?: string };
      out(label, { name: e.name, message: e.message, code: e.code });
    }
  };
  attempt("H.homedir.bun", () => homedir());
  const nodeChild = spawnSync(
    "node",
    [
      "-e",
      "try{console.log(JSON.stringify({ok:require('os').homedir()}))}catch(e){console.log(JSON.stringify({name:e.name,message:e.message,code:e.code}))}",
    ],
    { encoding: "utf8", timeout: 20000 },
  );
  out("H.homedir.node", { stdout: nodeChild.stdout.trim(), status: nodeChild.status });
  attempt("H.getDefaultConfigPath", () => getDefaultConfigPath());
  attempt("H.resolvePath", () => resolvePath("~/x"));
  attempt("H.resolvePath.absolute", () => resolvePath("/abs/x"));
  const dir = caseDir("H", "project");
  const spec: Spec = { files: { "repo/zcode.json": { ui: { locale: "en-US" }, mcp: { servers: { p: server("a") } } } } };
  const cwd = prepare(dir, spec);
  const summary = (r: Json) => ({
    userPath: r.sources.user.path,
    userLoaded: r.sources.user.loaded,
    projectPath: r.sources.project.path ? relative(dir, r.sources.project.path) : null,
    locale: r.config.ui.locale,
    servers: Object.keys(r.config.mcp.servers),
    storageDir: r.config.storage.dir,
    diagnostics: [...r.sources.user.diagnostics, ...r.sources.project.diagnostics].length,
  });
  attempt("H.createConfig.default", () => summary(createConfig({ workingDirectory: cwd, env: {} })));
  attempt("H.createConfig.skipUser", () =>
    summary(createConfig({ workingDirectory: cwd, env: {}, skipUserConfig: true })),
  );
  attempt("H.createConfig.userPath", () =>
    summary(createConfig({ workingDirectory: cwd, env: {}, userConfigPath: `${dir}/u/config.json` })),
  );
  const { prepareCliProviderRuntimeEnv } = await import(`${PK}/cli/src/provider-runtime-env.ts`);
  for (const [label, env] of [
    ["none", {}],
    ["zcodium-data-base", { ZCODIUM_DATA_BASE_DIR: `${root}/data` }],
    ["zcode-data-base", { ZCODE_DATA_BASE_DIR: `${root}/data-old` }],
  ] as const) {
    try {
      const r = await prepareCliProviderRuntimeEnv({ argv: [], env: { ...env } });
      out(`H.providerEnv.${label}`, { ok: r.ZCODE_PERSONAL_PROVIDER_CONFIG_FILE ?? null });
    } catch (error) {
      out(`H.providerEnv.${label}`, { message: (error as Error).message });
    }
  }
  try {
    const persisted = await updateUiLocaleInFileConfig(getDefaultConfigPath(), "zh-CN");
    out("H.localeSave.user", { ok: persisted.path });
  } catch (error) {
    out("H.localeSave.user", { message: (error as Error).message });
  }
  const cli = spawnSync(
    process.execPath,
    ["--preload", `${import.meta.dir}/../t3/sea_stub.ts`, `${import.meta.dir}/cli_main_probe.ts`],
    { encoding: "utf8", timeout: 30000, cwd, input: "" },
  );
  out("H.cli.start", {
    status: cli.status,
    signal: cli.signal,
    stderr: cli.stderr.split("\n").filter(Boolean).slice(0, 6),
    stdoutBytes: cli.stdout.length,
  });
}
out("summary", { lines: lines + 1, file: outFile });
console.log(`${lines} lines: ${outFile}`);
