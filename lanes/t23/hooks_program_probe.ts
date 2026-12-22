// Lane t23 run 6: the ORIGINAL's `hooks` command as a whole program (its source entry under bun, a
// child process per command line), with HOME in a scratch directory. No server: the command talks
// to nobody. One JSON object per line:
//   { place, argv, exit, stdout, stderr }
// place `bare`: a project without hooks; the 31 command lines of hooks_command_probe.ts.
// place `hooks`: a project with three hooks and hooks enabled in the user's file; a chain of grants
// and revocations in one home. It starts with `revoke --all`, so a reused home begins as a new one.
// In argv, BUNDLE and DIGEST0 stand for the bundle digest and the first item's digest as the
// program itself reported them. The case's directory is written SCRATCH in every text; no machine
// path is in the record.
// Each place has ONE home under target/t23/probe-scratch/hooks-program/, reused by every run.
// Printed: one line. Run: ./x js lanes/t23/hooks_program_probe.ts
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const CLI = `${ROOT}/apps/zcode-cli/packages/cli/src/main.ts`;
const REPO = "/path/to/polybius-dev/Rust-Port";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const scratch = "/path/to/polybius-dev/target/t23/probe-scratch/hooks-program";
const DATA_ROOT = "." + "zcod" + "ium";
const LOG: string[] = [];
let exits = "";

const setup = (place: string) => {
  const dir = `${scratch}/${place}`;
  mkdirSync(`${dir}/project/.git`, { recursive: true });
  mkdirSync(`${dir}/home/${DATA_ROOT}/cli`, { recursive: true });
  writeFileSync(
    `${dir}/home/${DATA_ROOT}/${DATA_ROOT}-root.json`,
    JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-12-22T00:00:00.000Z", firstSeenVersion: "0.0.0-dev" }, null, 2) + "\n",
  );
  if (place === "hooks") {
    writeFileSync(`${dir}/home/${DATA_ROOT}/cli/config.json`, JSON.stringify({ hooks: { enabled: true } }));
    mkdirSync(`${dir}/project/.zcode`, { recursive: true });
    writeFileSync(`${dir}/project/.zcode/config.json`, JSON.stringify({ hooks: { enabled: true, events: {
      UserPromptSubmit: [{ hooks: [{ type: "command", command: "echo hooked" }, { type: "command", command: "echo off", enabled: false }] }],
      PreToolUse: [{ matcher: "Read", hooks: [{ type: "command", command: "echo tool" }] }],
    } } }));
  }
  return dir;
};

const run = async (place: string, argv: string[], tokens: Record<string, string> = {}) => {
  const dir = `${scratch}/${place}`;
  const child = Bun.spawn(["bun", "--preload", `${REPO}/lanes/t3/sea_stub.ts`, CLI, ...argv.map((arg) => tokens[arg] ?? arg)], {
    cwd: `${dir}/project`,
    env: {
      PATH: process.env.PATH ?? "", HOME: `${dir}/home`, TMPDIR: process.env.TMPDIR ?? "",
      LD_PRELOAD: process.env.LD_PRELOAD ?? "", ZCODE_NETJAIL_HOSTS: "localhost",
      NODE_PATH: process.env.NODE_PATH ?? "", ZCODE_CREDENTIAL_SECRET: "probe-placeholder", NO_COLOR: "1",
    },
    stdin: "ignore", stdout: "pipe", stderr: "pipe",
  });
  const [stdout, stderr] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  const exit = await child.exited;
  LOG.push(JSON.stringify({ place, argv, exit, stdout, stderr }).replaceAll(dir, "SCRATCH").replaceAll(ROOT, "ORIGINAL").replaceAll(REPO, "REPO"));
  exits += exit;
  return stdout;
};

setup("bare");
const lines = readFileSync(`${REPO}/lanes/t23/hooks_command_probe.out`, "utf8").trim().split("\n").slice(1);
for (const line of lines) await run("bare", (JSON.parse(line) as { argv: string[] }).argv);

setup("hooks");
const trust = (...rest: string[]) => ["hooks", "trust", ...rest];
await run("hooks", trust("revoke", "--all"));
await run("hooks", trust("status"));
const review = JSON.parse(await run("hooks", trust("review", "--json"))) as { bundleDigest: string; items: { hookDeclarationDigest: string }[] };
const tokens = { BUNDLE: review.bundleDigest, DIGEST0: review.items[0].hookDeclarationDigest };
for (const argv of [
  trust("grant"),
  trust("grant", "--hook-digest", "DIGEST0"),
  trust("grant", "--hook-digest", "DIGEST0", "--bundle-digest", "BUNDLE"),
  trust("status"),
  trust("revoke", "--hook-digest", "DIGEST0"),
  trust("review"),
  trust("grant", "--all-current", "--bundle-digest", "other"),
  trust("grant", "--all-current", "--bundle-digest", "other", "--json"),
  trust("grant", "--all-current", "--bundle-digest", "BUNDLE"),
  trust("status", "--json"),
  trust("grant", "--hook-digest", "unknown", "--bundle-digest", "BUNDLE"),
  trust("status", "--workspace", "../project"),
  trust("revoke", "--all", "--json"),
  trust("status"),
]) await run("hooks", argv, tokens);
writeFileSync(`${REPO}/lanes/t23/hooks_program_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} runs, exit statuses ${exits}`);
process.exit(0);
