// Lane t23 run 24: app/built-in-node-repl.ts of the ORIGINAL, resolveBuiltInNodeReplMcpServers.
// Pure but for the process: no directory is looked at.
// Rows { kind: "repl", name, plugins: [[id, enabled, rootPath]], cwd, entry, execArgv, answer, order }.
// `entry` is process.argv[1] during the call (null: absent), `order` the names of the server's env in
// their order (null without a server), EXEC = process.execPath. Printed: one line.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/node_repl_probe.ts
import { writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { resolveBuiltInNodeReplMcpServers } = await import(`${PACKAGES}/bootstrap/src/app/built-in-node-repl.ts`);

const MARKET = "zcode-plugins-official";
const browser = (root = "/p/browser", enabled = true) => [`browser-use@${MARKET}`, enabled, root];
const cua = (root = "/p/cua", enabled = true) => [`computer-use@${MARKET}`, enabled, root];
const host = (root = "/p/host", enabled = true) => [`node-repl-host@${MARKET}`, enabled, root];

type Case = { plugins: unknown[][]; cwd?: string; entry?: string | null; execArgv?: string[] };
const cases: [string, Case][] = [
  ["nothing", { plugins: [] }],
  ["host-alone", { plugins: [host()] }],
  ["browser", { plugins: [browser(), host()] }],
  ["computer", { plugins: [cua(), host()] }],
  ["both", { plugins: [browser(), cua(), host()] }],
  ["both-the-other-way", { plugins: [host(), cua(), browser()] }],
  ["browser-off", { plugins: [browser("/p/browser", false), host()] }],
  ["browser-off-computer-on", { plugins: [browser("/p/browser", false), cua(), host()] }],
  ["host-off", { plugins: [browser(), host("/p/host", false)] }],
  ["no-host", { plugins: [browser(), cua()] }],
  ["browser-twice-first-off", { plugins: [browser("/one", false), browser("/two"), host()] }],
  ["browser-twice", { plugins: [browser("/one"), browser("/two"), host()] }],
  ["host-twice", { plugins: [browser(), host("/one", false), host("/two")] }],
  ["another-market", { plugins: [["browser-use@elsewhere", true, "/p/browser"], host()] }],
  ["host-of-another-market", { plugins: [browser(), ["node-repl-host@elsewhere", true, "/p/host"]] }],
  ["no-entry", { plugins: [browser(), host()], entry: null }],
  ["empty-entry", { plugins: [browser(), host()], entry: "" }],
  ["options-of-the-interpreter", { plugins: [browser(), host()], execArgv: ["--one", "--two=2"] }],
  ["empty-working-directory", { plugins: [browser(), host()], cwd: "" }],
  ["empty-roots", { plugins: [browser(""), cua(""), host("")] }],
  ["roots-as-written", { plugins: [browser("/p/./b/"), cua("rel/../cua"), host("/p//h/../host/")] }],
];

const LOG: string[] = [];
const ascii = (text: string) =>
  text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const ARGV1 = process.argv[1]!;
const EXEC_ARGV = process.execArgv;
for (const [name, { plugins, cwd = "/work", entry = "/app/main.js", execArgv = [] }] of cases) {
  process.argv[1] = (entry ?? undefined) as string;
  process.execArgv = execArgv;
  const answer = resolveBuiltInNodeReplMcpServers({
    pluginOutcome: { plugins: plugins.map(([id, enabled, rootPath]) => ({ id, enabled, rootPath })) as never },
    workingDirectory: cwd,
  });
  process.argv[1] = ARGV1;
  process.execArgv = EXEC_ARGV;
  const env = (answer.node_repl as { env?: Record<string, string> } | undefined)?.env;
  const row = { kind: "repl", name, plugins, cwd, entry, execArgv, answer, order: env ? Object.keys(env) : null };
  LOG.push(ascii(JSON.stringify(row).replaceAll(process.execPath, "EXEC")));
}
writeFileSync(`${REPO}/lanes/t23/node_repl_probe.out`, `${LOG.join("\n")}\n`);
console.log(`${LOG.length} rows`);
