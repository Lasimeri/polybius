// Rows of the original for process/processTreeSnapshotAsync.ts, off win32.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_snapshot_async_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_snapshot_async_probe.mjs record
//
// NO PROGRAM IS STARTED AND NO /proc IS READ: node:child_process and node:fs are resolved to doubles
// for every file of the original before it is loaded. Every table and every command line is
// invented. The probe refuses itself unless the plain case reached both doubles, and unless every
// case holds exactly the number of calls that it names. A call of any program function but
// spawnSync (the win32 reader's) is counted apart and refuses the probe.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");

let world = { run: {}, stats: {} };
let programs = [];
let reads = [];
let others = 0;
globalThis.spawnDouble = (program, args) => {
  programs.push({ program, args });
  return { pid: 0, status: 0, signal: null, stdout: "", stderr: "", ...world.run };
};
globalThis.otherDouble = () => {
  others += 1;
  throw new Error("a program function that no case may reach");
};
globalThis.readDouble = (path) => {
  reads.push(path);
  const pid = /^\/proc\/(\d+)\/stat$/.exec(path)?.[1];
  const text = world.stats[pid];
  if (typeof text !== "string") throw Object.assign(new Error("ENOENT: invented"), { code: "ENOENT" });
  return text;
};
const doubles = {
  "node:child_process": "export const spawnSync = globalThis.spawnDouble;"
    + ["spawn", "exec", "execFile", "execSync", "execFileSync", "fork"]
      .map((name) => `export const ${name} = globalThis.otherDouble;`).join(""),
  "node:fs": "export const readFileSync = globalThis.readDouble;",
};
registerHooks({
  resolve: (specifier, context, next) => doubles[specifier] && context.parentURL?.includes("/packages/services/src/")
    ? { url: `data:text/javascript,${doubles[specifier]}`, format: "module", shortCircuit: true }
    : next(specifier, context),
});
const original = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/process/processTreeSnapshotAsync.ts");

const rows = [{ kind: "meta", node: process.version }];
const wrong = [];
// `calls` is the number of programs that the case must ask for.
const take = async (kind, name, platform, calls, input, given, work) => {
  world = { run: given.run ?? {}, stats: given.stats ?? {} };
  programs = [];
  reads = [];
  others = 0;
  const warnings = [];
  const options = { traceId: "trace-1", log: { warn: (traceId, ...args) => warnings.push({ traceId, args }) } };
  const own = Object.getOwnPropertyDescriptor(process, "platform");
  Object.defineProperty(process, "platform", { ...own, value: platform });
  let answer;
  let programsBeforeTheWait;
  try {
    const promise = work(options);
    // The caller of the original is held while the program runs: it has run when the promise is here.
    programsBeforeTheWait = programs.length;
    answer = await promise;
  } finally {
    Object.defineProperty(process, "platform", own);
  }
  if (programs.length !== calls || others !== 0) wrong.push(`${kind}/${name}/${platform}`);
  rows.push({
    kind, name, platform, input, run: world.run, stats: world.stats,
    answer: answer ?? null, warnings, programs, reads, programsBeforeTheWait,
  });
};

const WHEN = "Mon Jan  5 09:00:00 2026";
const PLAIN = [[1, 0, 1], [50, 1, 50], [51, 50, 50], [52, 51, 50], [60, 1, 60]];
const table = (command) => PLAIN.map(([pid, ppid, pgid]) => `${pid} ${ppid} ${pgid} ${WHEN}${command ? ` /invented/bin/tool --number ${pid}` : ""}\n`).join("");
const stats = Object.fromEntries(PLAIN.map(([pid, ppid, pgid]) => [
  pid, `${pid} (worker) S ${ppid} ${pgid} ${pgid} 0 -1 4194560 100 0 0 0 5 6 0 0 20 0 1 0 ${1000 + pid} 1000000 200 1\n`,
]));
const machines = { linux: { run: { stdout: table(false) }, stats }, darwin: { run: { stdout: table(true) } } };
const known = {
  linux: (pid) => ({ parentPid: 50, pid, processGroupId: 50, startTime: `linux-ticks:${1000 + pid}` }),
  darwin: (pid) => ({ parentPid: 50, pid, processGroupId: 50, startTime: `Mon Jan 5 09:00:00 2026|command:/invented/bin/tool --number ${pid}` }),
};
const FAILED = { run: { status: 1, stdout: "" } };

const filter = (name, platform, calls, identities, given) =>
  take("filter", name, platform, calls, { identities }, given, (options) => original.filterCurrentProcessIdentitiesAsync(identities, options));
const capture = (name, platform, calls, child, given) =>
  take("capture", name, platform, calls, { child }, given, (options) =>
    original.captureProcessTreeSnapshotAsync({ pid: child ?? undefined, exitCode: null, signalCode: null }, options));
const exited = (platform) =>
  take("exited", "with-both-times", platform, 0, { root: 50 }, machines[platform], (options) =>
    original.captureExitedRootDescendantsSnapshotAsync(50, { ...options, ownedProcessStartedAtMs: 1, ownedProcessExitedAtMs: 2 }));

const mode = process.argv[2];
await capture("a-tree", "linux", 1, 50, machines.linux);
if (rows[1].programs[0]?.program !== "ps" || rows[1].reads.length === 0) {
  console.log("REFUSED: the plain case did not reach the doubles");
  process.exit(1);
}
await filter("start-changed", "linux", 1, [known.linux(51), { ...known.linux(52), startTime: "linux-ticks:9" }], machines.linux);
await exited("linux");
await capture("failed-run", "linux", 1, 50, FAILED);
if (mode === "record") {
  await filter("failed-run", "linux", 1, [known.linux(51)], FAILED);
  await filter("start-changed", "darwin", 1, [known.darwin(51), { ...known.darwin(52), startTime: known.darwin(9).startTime }], machines.darwin);
  await capture("a-tree", "darwin", 1, 50, machines.darwin);
  await exited("darwin");
  for (const platform of ["linux", "darwin"]) {
    await filter("kept", platform, 1, [known[platform](52), known[platform](51)], machines[platform]);
    await filter("nothing-asked", platform, 0, [], machines[platform]);
    await capture("no-child-id", platform, 0, null, machines[platform]);
    await capture("root-not-in-the-table", platform, 1, 99, machines[platform]);
  }
}
const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("")
  .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (wrong.length > 0 || /[^\n -~]/.test(text)) {
  console.log("REFUSED: the number of calls, or a character outside ASCII", wrong.join(" "));
  process.exit(1);
}
if (mode === "small") {
  for (const row of rows.slice(1)) {
    console.log(row.kind, row.name, "answer", JSON.stringify(row.answer).slice(0, 200), "programs", row.programs.length, "before the wait", row.programsBeforeTheWait, "reads", row.reads.length, "warnings", row.warnings.length);
  }
} else if (mode === "record") {
  const out = fileURLToPath(new URL("./process_tree_snapshot_async_probe.out", import.meta.url));
  if (existsSync(out)) {
    console.log("REFUSED: the record stands");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length);
}
