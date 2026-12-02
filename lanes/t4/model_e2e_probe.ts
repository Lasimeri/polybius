// Lane t4: the model side end to end on the ORIGINAL command line program. Starts the stand-in
// OpenAI-compatible server (lanes/t4/standin_openai.ts, 127.0.0.1 only), writes the user's
// configuration into a fresh scratch HOME per case, runs `zcode --prompt hi` (cli/src/main.ts of
// the reference build, through lanes/t4/cli_main_probe.ts, netjail kept), then records what
// the server received, what the CLI printed, which files appeared under HOME and the personal
// provider file the original wrote (every credential value replaced by its length).
// Printout: lanes/t4/scratch/e2e-out/<stamp>.txt (masked). Stdout: one summary line per case.
// Run: env -i HOME=$PWD/lanes/t4/scratch/e2e-home PATH=$PATH TERM=dumb \
//   ./x js lanes/t4/model_e2e_probe.ts [case ...]
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { scratch } from "./guard.ts";

const stamp = `${Date.now()}`;
const root = `${scratch}/e2e/${stamp}`;
const outDir = `${scratch}/e2e-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
const mask = (s: string) =>
  s
    .split(root).join("<ROOT>")
    .split(scratch).join("<SCRATCH>")
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
    .replace(/\b(sess|msg|part|turn|trace|span|call|toolu|tool|req)_(?=[0-9A-Za-z_-]*\d)[0-9A-Za-z_-]{6,}/g, (m) => `<${m.split("_")[0]}-id>`)
    .replace(/\b1[6-9]\d{11}\b/g, "<ts>");
const out = (label: string, value: unknown, max = 4000) => {
  const s = mask(typeof value === "string" ? value : JSON.stringify(value));
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};
const redactSecrets = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(redactSecrets);
  if (typeof value !== "object" || value === null) return value;
  const o: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
    o[k] = /key|token|secret|password|authorization/i.test(k) && typeof v === "string" ? `<secret len ${v.length}>` : redactSecrets(v);
  }
  return o;
};
const listTree = (dir: string, base = dir): string[] => {
  if (!existsSync(dir)) return [];
  const rows: string[] = [];
  for (const name of readdirSync(dir).sort()) {
    const p = `${dir}/${name}`;
    const rel = p.slice(base.length + 1);
    if (rel.startsWith(".bun") || rel.includes("plugins/cache/") || rel.includes(".lock/")) continue;
    const st = statSync(p);
    rows.push(st.isDirectory() ? `${rel}/` : `${rel} (${st.size})`);
    if (st.isDirectory()) rows.push(...listTree(p, base));
  }
  return rows;
};

const PLACEHOLDER_KEY = "placeholder-not-a-real-key";
const server = Bun.spawn([process.execPath, `${process.cwd()}/lanes/t4/standin_openai.ts`, `${root}/server.log`], {
  stdout: "pipe",
  stderr: "inherit",
});
mkdirSync(root, { recursive: true });
const reader = server.stdout.getReader();
const first = new TextDecoder().decode((await reader.read()).value);
const port = Number(/port (\d+)/.exec(first)?.[1]);
if (!Number.isInteger(port)) {
  console.log(`stand-in did not start: ${first}`);
  process.exit(1);
}
const baseURL = `http://127.0.0.1:${port}/v1`;

type Case = {
  name: string;
  userConfig?: unknown;
  args?: string[];
  reuse?: string;
  extraEnv?: Record<string, string>;
  noMarker?: boolean;
};
const legacyProvider = (extra: Record<string, unknown> = {}) => ({
  local: {
    kind: "openai-compatible",
    name: "Local llama",
    options: { baseURL, apiKey: PLACEHOLDER_KEY },
    models: { m1: { name: "M1", limit: { context: 32768, output: 4096 } } },
    ...extra,
  },
});
const cases: Case[] = [
  { name: "legacy-provider", userConfig: { provider: legacyProvider(), model: "local/m1" } },
  { name: "legacy-again-other-model", reuse: "legacy-provider", userConfig: { provider: legacyProvider({ models: { m2: {} } }), model: "local/m2" } },
  { name: "no-marker-dir-moved", noMarker: true, userConfig: { provider: legacyProvider(), model: "local/m1" } },
  { name: "legacy-no-auth", userConfig: { provider: legacyProvider({ options: { baseURL, apiKeyRequired: false } }), model: "local/m1" } },
  { name: "legacy-no-key", userConfig: { provider: legacyProvider({ options: { baseURL } }), model: "local/m1" } },
  { name: "legacy-model-object", userConfig: { provider: legacyProvider(), model: { main: "local/m1", lite: "local/m1" } } },
  { name: "legacy-openai-kind", userConfig: { provider: legacyProvider({ kind: "openai" }), model: "local/m1" } },
];
const wanted = process.argv.slice(2);
const homes = new Map<string, string>();
const passEnv = Object.fromEntries(
  ["LD_PRELOAD", "ZCODE_NETJAIL_HOSTS", "ZCODE_NETJAIL_LOG", "TMPDIR", "NODE_PATH", "PATH"].flatMap((k) =>
    process.env[k] ? [[k, process.env[k]!]] : [],
  ),
);
for (const c of cases) {
  if (wanted.length > 0 && !wanted.includes(c.name)) continue;
  const caseRoot = `${root}/${c.name}`;
  const home = c.reuse ? homes.get(c.reuse)! : `${caseRoot}/home`;
  homes.set(c.name, home);
  const ws = `${caseRoot}/ws`;
  mkdirSync(`${ws}/.git`, { recursive: true });
  const env = { ...passEnv, HOME: home, TERM: "dumb", ...(c.extraEnv ?? {}) };
  if (!c.reuse && !c.noMarker) {
    // `zcode --version` first: the data root initialization writes ~/.zcodium/.zcodium-root.json;
    // a ~/.zcodium without it is moved aside as unowned (case no-marker-dir-moved).
    const v = Bun.spawn([process.execPath, "--preload", "./lanes/t3/sea_stub.ts", "lanes/t4/cli_main_probe.ts", "--version"], {
      cwd: process.cwd(), env, stdout: "pipe", stderr: "pipe",
    });
    out(`${c.name}.version`, (await new Response(v.stdout).text()).trim());
    await v.exited;
  }
  mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
  if (c.userConfig !== undefined) writeFileSync(`${home}/.zcodium/cli/config.json`, `${JSON.stringify(c.userConfig, null, 2)}\n`);
  const logBefore = existsSync(`${root}/server.log`) ? readFileSync(`${root}/server.log`, "utf8").split("\n").filter(Boolean).length : 0;
  const child = Bun.spawn(
    [process.execPath, "--preload", "./lanes/t3/sea_stub.ts", "lanes/t4/cli_main_probe.ts", "--cwd", ws, ...(c.args ?? ["--prompt", "hi"])],
    { cwd: process.cwd(), env, stdout: "pipe", stderr: "pipe" },
  );
  const timer = setTimeout(() => child.kill(), 90_000);
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const code = await child.exited;
  clearTimeout(timer);
  const requests = existsSync(`${root}/server.log`) ? readFileSync(`${root}/server.log`, "utf8").split("\n").filter(Boolean).slice(logBefore) : [];
  out(`${c.name}.exit`, code);
  out(`${c.name}.stdout`, stdout);
  out(`${c.name}.stderr`, stderr);
  requests.forEach((r, i) => out(`${c.name}.req${i + 1}`, r, 6000));
  const personal = `${home}/.zcodium/v2/provider_config.json`;
  if (existsSync(personal)) out(`${c.name}.provider_config.json`, redactSecrets(JSON.parse(readFileSync(personal, "utf8"))), 8000);
  const cred = `${home}/.zcodium/v2/credentials.json`;
  if (existsSync(cred)) out(`${c.name}.credentials.json.keys`, Object.keys(JSON.parse(readFileSync(cred, "utf8"))));
  out(`${c.name}.tree`, listTree(home));
  console.log(`${c.name}\texit ${code}\trequests ${requests.length}\tstdout ${stdout.length}\tstderr ${stderr.length}`);
}
server.kill();
console.log(`printout\t${outFile.slice(scratch.length - "lanes/t4/scratch".length)}`);
