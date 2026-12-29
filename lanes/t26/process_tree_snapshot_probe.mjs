// Rows of the original for process/processTreeSnapshot.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_snapshot_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_snapshot_probe.mjs record
//
// NO PROGRAM IS STARTED AND NO /proc IS READ: the original's imports of node:child_process and
// node:fs are resolved to doubles before it is loaded. Every table is invented. The record refuses
// itself unless the plain case reached both doubles.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_snapshot_probe.mjs two
//
// THE FIRST RECORD WAS TAKEN BEFORE A REPAIR OF THIS PROBE: its row filter/run-blank-output is
// VOID, because the lists of calls were not emptied before the case no-options, whose call it holds
// as a second one. They are emptied before every case now. The mode two takes those two cases again
// into process_tree_snapshot_two_probe.out, which refuses itself unless each holds one call.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");

let world = { run: {}, stats: {} };
let programs = [];
let reads = [];
globalThis.spawnDouble = (program, args, options) => {
  programs.push({ program, args, options });
  const { error, ...rest } = world.run;
  const result = { pid: 0, status: 0, signal: null, stdout: "", stderr: "", ...rest };
  if (error) {
    result.error = Object.assign(new Error(error.message), {
      code: error.code, syscall: "spawnSync ps", path: "ps", spawnargs: args,
    });
  }
  return result;
};
globalThis.readDouble = (path, encoding) => {
  reads.push([path, encoding]);
  const pid = /^\/proc\/(\d+)\/stat$/.exec(path)?.[1];
  const text = world.stats[pid];
  if (typeof text !== "string") throw Object.assign(new Error("ENOENT: invented"), { code: "ENOENT" });
  return text;
};
const doubles = {
  "node:child_process": "export const spawnSync = globalThis.spawnDouble;",
  "node:fs": "export const readFileSync = globalThis.readDouble;",
};
registerHooks({
  resolve: (specifier, context, next) => doubles[specifier] && context.parentURL?.endsWith("/processTreeSnapshot.ts")
    ? { url: `data:text/javascript,${doubles[specifier]}`, format: "module", shortCircuit: true }
    : next(specifier, context),
});
const original = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/process/processTreeSnapshot.ts");

const rows = [{ kind: "meta", node: process.version }];
const onPlatform = (platform, work) => {
  const own = Object.getOwnPropertyDescriptor(process, "platform");
  Object.defineProperty(process, "platform", { ...own, value: platform });
  try {
    return work();
  } finally {
    Object.defineProperty(process, "platform", own);
  }
};
const begin = (given) => {
  world = { run: given.run ?? {}, stats: given.stats ?? {} };
  programs = [];
  reads = [];
};
const take = (kind, name, platform, input, given, work) => {
  begin(given);
  const warnings = [];
  const options = {
    traceId: "trace-1",
    log: {
      warn: (traceId, ...args) => warnings.push({
        traceId,
        args: args.map((arg) => arg instanceof Error ? { error: arg.message, code: arg.code } : arg),
      }),
    },
  };
  const answer = onPlatform(platform, () => work(options));
  rows.push({ kind, name, platform, input, run: world.run, stats: world.stats, answer: answer ?? null, warnings, programs, reads });
};

const WHEN = "Mon Jan  5 09:00:00 2026";
const line = (pid, ppid, pgid, when = WHEN) => `${String(pid).padStart(7)} ${String(ppid).padStart(7)} ${String(pgid).padStart(7)} ${when}`;
const stat = (pid, ppid, pgid, ticks, name = "worker") =>
  `${pid} (${name}) S ${ppid} ${pgid} ${pgid} 0 -1 4194560 100 0 0 0 5 6 0 0 20 0 1 0 ${ticks} 1000000 200 18446744073709551615\n`;
// A table and the stat texts that agree with it; the ticks are 1000 and the process id.
const machine = (entries, changed = {}) => ({
  run: { stdout: entries.map(([pid, ppid, pgid]) => `${line(pid, ppid, pgid)}\n`).join("") },
  stats: { ...Object.fromEntries(entries.map(([pid, ppid, pgid]) => [pid, stat(pid, ppid, pgid, 1000 + pid)])), ...changed },
});
const tree = (name, child, given, platform = "linux") =>
  take("tree", name, platform, { child }, given, (options) => original.captureProcessTreeSnapshot({ pid: child ?? undefined }, options));
const group = (name, id, given, platform = "linux") =>
  take("group", name, platform, { group: id }, given, (options) => original.captureProcessGroupSnapshot(id, options));
const filter = (name, identities, given, platform = "linux") =>
  take("filter", name, platform, { identities }, given, (options) => original.filterCurrentProcessIdentities(identities, options));

const PLAIN = [[1, 0, 1], [50, 1, 50], [51, 50, 50], [52, 51, 50], [53, 50, 53], [60, 1, 60], [61, 1, 50]];
const small = () => {
  tree("plain", 50, machine(PLAIN));
  group("plain", 50, machine(PLAIN));
  filter("plain", [
    { parentPid: 50, pid: 51, processGroupId: 50, startTime: "linux-ticks:1051" },
    { parentPid: 50, pid: 53, processGroupId: 53, startTime: "linux-ticks:9" },
  ], machine(PLAIN));
  take("exited", "linux", "linux", { root: 50 }, machine(PLAIN), (options) =>
    original.captureExitedRootDescendantsSnapshot(50, { ...options, ownedProcessStartedAtMs: 1, ownedProcessExitedAtMs: 2 }));
};
const rest = () => {
  take("exited", "darwin", "darwin", { root: 50 }, machine(PLAIN), (options) =>
    original.captureExitedRootDescendantsSnapshot(50, { ...options, ownedProcessStartedAtMs: 1, ownedProcessExitedAtMs: 2 }));
  // The tree.
  tree("no-child-pid", null, machine(PLAIN));
  tree("root-not-in-the-table", 99, machine(PLAIN));
  tree("root-alone", 60, machine(PLAIN));
  tree("root-in-the-group-of-another", 51, machine(PLAIN));
  tree("order-goes-down-first", 10, machine([[10, 1, 9], [11, 10, 9], [12, 10, 9], [13, 11, 9], [14, 12, 9], [15, 13, 9], [16, 10, 9]]));
  tree("own-parent", 10, machine([[10, 10, 9], [11, 10, 9], [12, 12, 9]]));
  tree("two-that-name-each-other", 10, machine([[10, 11, 9], [11, 10, 9], [12, 11, 9]]));
  tree("circle-below-the-root", 10, machine([[10, 1, 9], [11, 10, 9], [12, 11, 9], [11, 12, 9]]));
  tree("pid-twice-in-the-table", 10, machine([[10, 1, 10], [11, 10, 10], [11, 1, 10]]));
  tree("root-twice-in-the-table", 10, machine([[10, 1, 10], [11, 10, 10], [10, 2, 10]]));
  tree("members-of-the-group-behind-the-tree", 10, machine([[8, 1, 10], [10, 1, 10], [11, 10, 12], [9, 1, 10]]));
  tree("chain-of-200", 1000, machine(Array.from({ length: 200 }, (_, at) => [1000 + at, 999 + at, 9])));
  // The second read.
  const second = (name, text) => tree(`stat-${name}`, 50, machine(PLAIN, { 51: text }));
  second("gone", undefined);
  second("empty", "");
  second("no-bracket", "51 worker S 50 50 50");
  second("other-parent", stat(51, 1, 50, 1051));
  second("other-group", stat(51, 50, 51, 1051));
  second("short", "51 (worker) S 50 50 50 0 -1");
  second("name-with-blanks", stat(51, 50, 50, 1051, "a worker of two"));
  second("name-with-brackets", stat(51, 50, 50, 1051, "a) S 1 1 (b"));
  second("name-that-looks-like-fields", stat(51, 50, 50, 1051, ") S 7 7 7 0 -1 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15"));
  second("name-with-a-line-break", stat(51, 50, 50, 1051, "a\nb"));
  second("bracket-at-the-end", "51 (worker)");
  second("no-blank-behind-the-bracket", stat(51, 50, 50, 1051).replace(") S", ")S"));
  second("two-blanks-behind-the-bracket", stat(51, 50, 50, 1051).replace(") S", ")  S"));
  second("wide-character-behind-the-bracket", stat(51, 50, 50, 1051).replace(") S", ")\u{1D11E} S"));
  second("wide-character-joined", stat(51, 50, 50, 1051).replace(") S", ")\u{1D11E}S"));
  second("ticks-are-no-number", stat(51, 50, 50, "soon"));
  second("parent-as-hex", stat(51, "0x32", 50, 1051));
  tree("stat-of-the-root-gone", 50, machine(PLAIN, { 50: undefined }));
  tree("stat-of-the-root-changed", 50, machine(PLAIN, { 50: stat(50, 2, 50, 1050) }));
  tree("stat-of-all-gone", 50, { run: machine(PLAIN).run });
  // The run.
  const partly = machine(PLAIN).run.stdout.slice(0, 120);
  const runs = {
    "not-found": { error: { message: "spawnSync ps ENOENT", code: "ENOENT" }, status: null, stdout: null },
    "refused": { error: { message: "spawnSync ps EACCES", code: "EACCES" }, status: null, stdout: null },
    "limit-of-time": { error: { message: "spawnSync ps ETIMEDOUT", code: "ETIMEDOUT" }, status: null, signal: "SIGTERM", stdout: partly },
    "above-the-bound": { error: { message: "spawnSync ps ENOBUFS", code: "ENOBUFS" }, status: null, signal: "SIGTERM", stdout: partly },
    "ended-by-term": { status: null, signal: "SIGTERM", stdout: partly },
    "ended-by-kill": { status: null, signal: "SIGKILL", stdout: partly },
    "ended-by-interrupt": { status: null, signal: "SIGINT", stdout: partly },
    "status-1": { status: 1, stdout: partly },
    "empty-output": { status: 0, stdout: "" },
    "blank-output": { status: 0, stdout: " \n\n" },
  };
  for (const [name, run] of Object.entries(runs)) {
    tree(`run-${name}`, 50, { ...machine(PLAIN), run });
    group(`run-${name}`, 50, { ...machine(PLAIN), run });
    filter(`run-${name}`, [{ parentPid: 1, pid: 50, processGroupId: 50, startTime: "linux-ticks:1050" }], { ...machine(PLAIN), run });
  }
  silent(runs["status-1"]);
  // The lines of the table: a group of 7 whose stat texts agree with what the parser reads.
  const read = (name, text, pids) => group(`line-${name}`, 7, {
    run: { stdout: text },
    stats: Object.fromEntries(pids.map(([pid, ppid]) => [pid, stat(pid, ppid, 7, 1000 + pid)])),
  });
  read("carriage-returns", `${line(20, 1, 7)}\r\n${line(21, 1, 7)}\r\n`, [[20, 1], [21, 1]]);
  read("tabs", `20\t1\t7\t${WHEN}\n`, [[20, 1]]);
  read("no-time", "20 1 7\n21 1 7 Mon\n", [[20, 1], [21, 1]]);
  read("no-group", "20 1\n21\n", [[20, 1], [21, 1]]);
  read("words", `PID PPID PGID STARTED\n${line(20, 1, 7)}\n`, [[20, 1]]);
  read("zero-pid", `${line(0, 0, 7)}\n${line(20, 0, 7)}\n`, [[0, 0], [20, 0]]);
  read("negative", `${line(-20, 1, 7)}\n${line(21, -1, 7)}\n${line(22, 1, -7)}\n`, [[20, 1], [21, 1], [22, 1]]);
  read("other-forms", `${line("0x14", 1, 7)}\n${line("2.1e1", 1, 7)}\n${line("+22", 1, "07")}\n${line("23.0", 1, 7)}\n${line("24.5", 1, 7)}\n${line("2_5", 1, 7)}\n`, [[20, 1], [21, 1], [22, 1], [23, 1], [24, 1], [25, 1]]);
  read("largest-u32", `${line(4294967295, 1, 7)}\n`, [[4294967295, 1]]);
  read("wide-blank", `20\u00a01\u00a07\u00a0${WHEN}\n`, [[20, 1]]);
  rows.at(-1).kind = "group";
  read("above-u32", `${line(4294967296, 1, 7)}\n${line(20, 1, 7)}\n`, [[4294967296, 1], [20, 1]]);
  rows.at(-1).kind = "difference";
  // The group.
  group("none-of-it", 99, machine(PLAIN));
  group("zero", 0, machine(PLAIN));
  group("leader-gone", 70, machine([[71, 1, 70], [72, 71, 70], [73, 1, 73]]));
  group("all-dropped-by-the-second-read", 50, { run: machine(PLAIN).run });
  // The filter.
  const known = (pid, extra = {}) => ({ parentPid: 50, pid, processGroupId: 50, startTime: `linux-ticks:${1000 + pid}`, ...extra });
  filter("nothing-asked", [], machine(PLAIN));
  filter("gone", [known(80), known(51)], machine(PLAIN));
  filter("other-group", [known(51, { processGroupId: 51 })], machine(PLAIN));
  filter("no-group-asked", [{ parentPid: 50, pid: 51, startTime: "linux-ticks:1051" }], machine(PLAIN));
  filter("other-parent-asked", [known(51, { parentPid: 7 })], machine(PLAIN));
  filter("order-and-twice", [known(52), known(51), known(52)], machine(PLAIN));
  filter("pid-twice-in-the-table", [known(11, { processGroupId: 10 })], machine([[11, 10, 10], [11, 1, 10]]));
  // Darwin: the command column is part of the start time.
  const mac = { run: { stdout: `${line(50, 1, 50)} /invented/bin/tool  --flag  a b\n${line(51, 50, 50)}\n${line(52, 51, 52)} /invented/bin/other\n` } };
  tree("darwin", 50, mac, "darwin");
  group("darwin", 50, mac, "darwin");
  const macKnown = (command) => [{ parentPid: 1, pid: 50, processGroupId: 50, startTime: `Mon Jan 5 09:00:00 2026|command:${command}` }];
  filter("darwin-same-command", macKnown("/invented/bin/tool --flag a b"), mac, "darwin");
  filter("darwin-other-command", macKnown("/invented/bin/other"), mac, "darwin");
  tree("darwin-status-1", 50, { run: { status: 1, stdout: "" } }, "darwin");
};

const silent = (run) => {
  begin({ run });
  const answer = onPlatform("linux", () => original.captureProcessTreeSnapshot({ pid: 50 })) ?? null;
  rows.push({ kind: "silent", name: "no-options", platform: "linux", input: { child: 50 }, run, answer, programs, reads });
};

const mode = process.argv[2];
if (mode === "two") {
  filter("run-blank-output", [{ parentPid: 1, pid: 50, processGroupId: 50, startTime: "linux-ticks:1050" }], { ...machine(PLAIN), run: { status: 0, stdout: " \n\n" } });
  silent({ status: 1, stdout: machine(PLAIN).run.stdout.slice(0, 120) });
  const out = fileURLToPath(new URL("./process_tree_snapshot_two_probe.out", import.meta.url));
  if (existsSync(out) || rows.slice(1).some((row) => row.programs.length !== 1)) {
    console.log("REFUSED: the record stands, or a case does not hold one call");
    process.exit(1);
  }
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (/[^\n -~]/.test(text)) {
    console.log("REFUSED: a character outside ASCII");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length);
  process.exit(0);
}
small();
const plain = rows[1];
if (plain.programs.length !== 1 || plain.programs[0].program !== "ps" || plain.reads.length === 0) {
  console.log("REFUSED: the plain case did not reach the doubles");
  process.exit(1);
}
if (mode === "small") {
  for (const row of rows.slice(1)) {
    console.log(row.kind, row.name, "answer", JSON.stringify(row.answer)?.slice(0, 160), "programs", row.programs.length, "reads", row.reads.length, "warnings", row.warnings.length);
  }
} else if (mode === "record") {
  rest();
  const out = fileURLToPath(new URL("./process_tree_snapshot_probe.out", import.meta.url));
  if (existsSync(out)) {
    console.log("REFUSED: the record stands");
    process.exit(1);
  }
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("")
    .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
  writeFileSync(out, text);
  console.log("rows", rows.length);
}
