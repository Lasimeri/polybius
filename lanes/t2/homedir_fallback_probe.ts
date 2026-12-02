// Lane t2, sixteenth brief part 3: what the original takes as the user configuration file when no
// home directory is known. The original's user file is
// `join(resolvePath("~/.zcodium/cli"), "config.json")` with `resolvePath("~/x") =
// join(os.homedir(), "x")` (adapters/src/config/file-config.adapter.ts, loadFileConfig without a
// path). This probe runs child processes with HOME unset, empty, "/", relative and a scratch
// directory, under bun (the original's module `resolvePath` itself) and under node (os.homedir()
// only: the production original is a node single executable). The children compute strings only:
// NOTHING is stat'ed or read, so the real home directory is never touched; it is masked as
// <passwd-home> in the printout (read from /etc/passwd for this uid).
// Refuses to run unless HOME and os.homedir() are under lanes/t2/scratch and no environment value
// (PATH excepted) names the real home directory. The children run in lanes/t2/scratch/homedir-cwd,
// so what bun writes under a relative or empty HOME (its install cache) lands there.
// Run: env -u XDG_CONFIG_DIRS HOME=$PWD/lanes/t2/scratch/homedir-home ./x js lanes/t2/homedir_fallback_probe.ts
import { spawnSync } from "node:child_process";
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const uid = String(process.getuid?.() ?? -1);
const realHome =
  readFileSync("/etc/passwd", "utf8")
    .split("\n")
    .map((line) => line.split(":"))
    .find((fields) => fields[2] === uid)?.[5] ?? "";
const mask = (s: string) => (realHome.length > 1 ? s.split(realHome).join("<passwd-home>") : s);

// ---------- child mode: print os.homedir() and the original's user file path ----------
if (process.argv[2] === "child") {
  let home: string;
  try {
    home = homedir();
  } catch (error) {
    console.log(JSON.stringify({ homedirThrows: String((error as Error).message) }));
    process.exit(0);
  }
  const result: Record<string, unknown> = { homedir: mask(home), homedirIsEmpty: home === "" };
  if (process.argv[3] === "original") {
    const F = await import(`${R}/adapters/src/config/file-config.adapter.ts`);
    const { join } = await import("node:path");
    result.userFile = mask(join(F.resolvePath("~/.zcodium/cli"), "config.json"));
    result.sessionDb = mask(F.resolvePath("~/.zcodium/cli/db/db.sqlite"));
  }
  console.log(JSON.stringify(result));
  process.exit(0);
}

// ---------- parent mode ----------
const home = process.env.HOME ?? "";
const leaks = Object.entries(process.env)
  .filter(([key, value]) => key !== "PATH" && key !== "_" && value !== undefined)
  .filter(([, value]) => realHome.length > 1 && (value as string).includes(realHome))
  .map(([key]) => key);
if (realHome.length < 2 || !home.startsWith(scratch) || homedir() !== home || leaks.length > 0) {
  console.log(`REFUSED: HOME under ${scratch}: ${home.startsWith(scratch)}, homedir: ${homedir() === home}, leaks: ${leaks.join(",") || "none"}`);
  process.exit(2);
}
mkdirSync(home, { recursive: true });
const stamp = `${Date.now()}`;
const outDir = `${scratch}homedir-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
writeFileSync(outFile, "");
let lines = 0;
const out = (tag: string, value: unknown) => {
  const text = mask(`${tag}\t${typeof value === "string" ? value : JSON.stringify(value)}`);
  lines += 1;
  console.log(text);
  appendFileSync(outFile, `${text}\n`);
};

const nodeChild = `const os = require("node:os");
const real = ${JSON.stringify(realHome)};
const mask = (s) => (real.length > 1 ? s.split(real).join("<passwd-home>") : s);
try { const h = os.homedir(); console.log(JSON.stringify({ homedir: mask(h), homedirIsEmpty: h === "" })); }
catch (e) { console.log(JSON.stringify({ homedirThrows: String(e.message) })); }`;
// The children run in a scratch working directory: a relative or empty HOME makes bun write its
// install cache relative to it (a first run from the repository root left .bun/ and rel/ there).
const childCwd = `${scratch}homedir-cwd`;
mkdirSync(childCwd, { recursive: true });
const baseEnv = Object.fromEntries(
  Object.entries(process.env).filter(([key]) => key !== "HOME" && key !== "XDG_CONFIG_DIRS"),
) as Record<string, string>;
const cases: Array<[string, string | undefined]> = [
  ["scratch", `${home}`],
  ["unset", undefined],
  ["empty", ""],
  ["root", "/"],
  ["relative", "rel/h"],
];
for (const [name, value] of cases) {
  const env = value === undefined ? { ...baseEnv } : { ...baseEnv, HOME: value };
  const bun = spawnSync(process.execPath, [import.meta.path, "child", "original"], { cwd: childCwd, env, encoding: "utf8", timeout: 60000 });
  out(`bun.${name}`, (bun.stdout || bun.stderr || `status ${bun.status}`).trim().slice(0, 600));
  const node = spawnSync("node", ["-e", nodeChild], { cwd: childCwd, env, encoding: "utf8", timeout: 60000 });
  out(`node.${name}`, (node.stdout || node.stderr || `status ${node.status}`).trim().slice(0, 600));
}
out("summary", { cases: cases.length, lines: lines + 1, file: outFile });
