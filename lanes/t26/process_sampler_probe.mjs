// Rows of the original for process/processResourceSampler.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_sampler_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_sampler_probe.mjs record
//
// NOTHING IS STARTED AND NO PROCESS TABLE IS READ: the lister, the file reader, the runner of a
// program, the clock and the count of processors are doubles in every row, and each records its
// calls. Every name, path and number is invented. A number that is not finite is written as a text.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const original = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/process/processResourceSampler.ts");
const rows = [{ kind: "meta", node: process.version }];

for (const text of [
  "0:00.12", "12:34.56", "1:02:03.45", "00:00:05", "2-01:00:00", "bogus", "", "  ", " 0:01 ", "5", "5.5", "0:0.0005", "0:0.0004",
  "1:2:3:4", ":5", "5:", ":", "::", "3-", "3-5", "-5", "-1-5", "-0:00", "1.5-0:00", "x-0:00", "0:-1", "1-2-3", "1e1:00", "0x10:00",
  "Infinity:00", "9e307:00:00", "0:00,12", "1:99:99", "0:1 2", "\u00a00:01\ufeff", "0:\u0661",
]) {
  const value = original.parseCpuTimeText(text);
  rows.push({ kind: "cpu", text, value: value === undefined ? null : Number.isFinite(value) ? value : String(value) });
}

const HUGE = "99999999999999999999";
for (const [name, text] of [
  ["two-and-garbage", "  100     1  2048 0:01.50 /opt/alpha/bin/alpha\n  200   100  4096 0:00.25 /opt/alpha/beta Helper (Second).x/beta Helper (Second)\ngarbage line"],
  ["empty", ""],
  ["crlf", "1 0 5 0:01 alpha\r\n2 1 6 0:02 beta\r\n"],
  ["lone-cr", "1 0 5 0:01 alpha\r2 1 6 0:02 beta"],
  ["no-command", "1 0 5 0:01\n2 0 5 0:01 \n3 0 5 0:01   "],
  ["pid-zero", "0 0 5 0:01 alpha"],
  ["bad-time", "1 0 5 soon alpha\n2 0 5 - beta"],
  ["negative", "-1 0 5 0:01 alpha\n1 -1 5 0:01 alpha"],
  ["float", "1.5 0 5 0:01 alpha"],
  ["tabs-and-wide-blanks", "\t1\t0\t5\t0:01\talpha \t\n\u00a02\u30000 5 0:01 beta\u3000"],
  ["line-separator-in-command", "1 0 5 0:01 al\u2028pha\n2 0 5 0:01 beta"],
  ["same-pid-twice", "1 0 5 0:01 alpha\n1 0 6 0:02 beta"],
  ["above-u64-pid", `${HUGE} 0 5 0:01 alpha\n2 0 5 0:01 beta`],
  ["above-u64-ppid", `1 ${HUGE} 5 0:01 alpha`],
  ["above-u64-rss", `1 0 ${HUGE} 0:01 alpha`],
  ["above-2-to-53", "1 0 9007199254740993 0:01 alpha"],
]) {
  rows.push({ kind: "darwin", name, text, table: original.parseDarwinProcessTable(text) });
}

for (const [name, text] of [
  ["one", "1234 100 104857600 15000000 alpha Helper.exe\r\n"],
  ["no-name", "1 0 1024 10000\n2 0 1024 10000 "],
  ["name-without-blank", "1 0 1024 10000alpha"],
  ["rounding", "1 0 511 1 a\n2 0 512 12345 b\n3 0 1536 9999 c"],
  ["pid-zero", "0 0 1024 1 alpha"],
  ["three-numbers", "1 0 1024 alpha"],
  ["above-u64-pid", `${HUGE} 0 1024 1 alpha`],
  ["above-u64-bytes", `1 0 ${HUGE} 1 alpha`],
  ["above-u64-time", `1 0 1024 ${HUGE} alpha`],
]) {
  rows.push({ kind: "windows", name, text, table: original.parseWindowsProcessTable(text) });
}

const TAIL = "0 0 20 0 1 0 5 1000 2000 18446744073709551615";
for (const [name, text] of [
  ["blanks-and-brackets", `321 (alpha (agent) x) S 100 321 321 0 -1 4194560 100 0 0 0 150 50 ${TAIL}`],
  ["empty", ""],
  ["no-brackets", "321 alpha S 100"],
  ["closed-before-open", "321 )alpha( S 100"],
  ["only-open", "321 (alpha"],
  ["empty-command", `7 () S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["line-end", `7 (alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}\n`],
  ["line-break-in-command", `7 (al\npha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["short", "7 (alpha) S 1 1 1 0 -1 0 0 0 0 0 3"],
  ["ends-with-stime", "7 (alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4"],
  ["nothing-behind", "7 (alpha)"],
  ["no-pid", `(alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["pid-zero", `0 (alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["pid-in-hex", `0x10 (alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["negative-parent", `7 (alpha) S -1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["negative-time", `7 (alpha) S 1 1 1 0 -1 0 0 0 0 0 -3 4 ${TAIL}`],
  ["above-u64-pid", `${HUGE} (alpha) S 1 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["above-u64-parent", `7 (alpha) S ${HUGE} 1 1 0 -1 0 0 0 0 0 3 4 ${TAIL}`],
  ["above-u64-time", `7 (alpha) S 1 1 1 0 -1 0 0 0 0 0 ${HUGE} 4 ${TAIL}`],
]) {
  rows.push({ kind: "stat", name, text, value: original.parseLinuxProcStat(text) ?? null });
}

for (const [name, text] of [
  ["one", "Name:\talpha\nVmPeak:\t  1 kB\nVmRSS:\t   5120 kB\n"],
  ["none", "Name:\talpha\n"],
  ["empty", ""],
  ["not-at-a-line-start", "xVmRSS: 5 kB"],
  ["other-unit", "VmRSS: 5 MB"],
  ["no-blanks", "VmRSS:5kB"],
  ["over-two-lines", "VmRSS:\n 5\n kB"],
  ["after-a-lone-cr", "Name: alpha\rVmRSS: 5 kB"],
  ["first-of-two", "VmRSS: 5 kB\nVmRSS: 6 kB"],
  ["above-u64", `VmRSS: ${HUGE} kB`],
]) {
  rows.push({ kind: "rss", name, text, value: original.parseLinuxVmRssKb(text) });
}

const attempt = async (work) => {
  try {
    return { value: (await work()) ?? null };
  } catch (error) {
    return { error: error.name };
  }
};

// createProcessResourceTableReader. `files` holds a text for each path that can be read; `cancel`
// is "before" or the number of the call at which the token fires.
const reader = async (name, platform, { entries = null, files = {}, stdout = null, cancel = null }) => {
  const controller = new AbortController();
  const calls = [];
  const note = (call) => {
    calls.push(call);
    if (calls.length === cancel) controller.abort();
  };
  if (cancel === "before") controller.abort();
  const read = original.createProcessResourceTableReader({
    platform,
    execFile: async (file, args, { signal, ...limits }) => {
      note(["run", file, args, limits, signal === controller.signal]);
      return stdout === null ? { error: new Error("refused"), stdout: "" } : { stdout };
    },
    readdir: async (path) => {
      note(["list", path]);
      if (entries === null) throw new Error("refused");
      return entries;
    },
    readFile: async (path) => {
      note(["read", path]);
      if (files[path] === undefined) throw new Error("gone");
      return files[path];
    },
  });
  rows.push({ kind: "reader", name, platform, entries, files, stdout, cancel, answer: await attempt(() => read(controller.signal)), calls });
};
const stat = (pid, ppid, command) => `${pid} (${command}) S ${ppid} 1 1 0 -1 0 0 0 0 0 10 10 ${TAIL}`;
const FILES = {
  "/proc/1/stat": stat(1, 0, "alpha"), "/proc/1/status": "VmRSS:\t 100 kB\n",
  "/proc/3/stat": stat(3, 1, "gamma"), "/proc/3/status": "Name:\tgamma\n",
};
await reader("linux", "linux", { entries: ["3", "1", "self", "cpuinfo", "1a", ""], files: FILES });
await reader("linux-gone-between-list-and-read", "linux", { entries: ["1", "2", "3"], files: FILES });
await reader("linux-gone-between-two-reads", "linux", { entries: ["1", "3"], files: { ...FILES, "/proc/1/status": undefined } });
await reader("linux-unreadable-stat", "linux", { entries: ["1", "3"], files: { ...FILES, "/proc/1/stat": "?" } });
await reader("linux-no-list", "linux", {});
await reader("linux-empty", "linux", { entries: [] });
await reader("linux-cancelled-before", "linux", { entries: ["1"], files: FILES, cancel: "before" });
await reader("linux-cancelled-at-the-list", "linux", { entries: ["1", "3"], files: FILES, cancel: 1 });
for (const platform of ["darwin", "freebsd"]) {
  await reader(`${platform}-table`, platform, { stdout: "1 0 5 0:01 alpha\n" });
  await reader(`${platform}-refused`, platform, {});
  await reader(`${platform}-cancelled-before`, platform, { stdout: "", cancel: "before" });
}

// createProcessResourceSampler. A step is a table (null: could not be read), a time, and whether
// the token of the step fires while the table is read.
const row = (pid, cpuTimeMs, command = "alpha", ppid = 0, rssKb = 1) => ({ pid, ppid, rssKb, cpuTimeMs, command });
const sampler = async (name, cpus, steps) => {
  let step;
  let reads = 0;
  let controller;
  const { sample } = original.createProcessResourceSampler({
    readTable: async (signal) => {
      reads += signal === controller.signal ? 1 : 0;
      if (step.cancel) controller.abort();
      return step.table ?? undefined;
    },
    now: () => step.now,
    logicalCpuCount: cpus,
  });
  const answers = [];
  for (step of steps) {
    controller = new AbortController();
    const answer = await attempt(() => sample(controller.signal));
    if (answer.value) answer.value = [...answer.value.values()];
    answers.push(answer);
  }
  rows.push({ kind: "sampler", name, cpus, steps, answers, reads });
};
const at = (now, ...table) => ({ now, table, cancel: false });
await sampler("shared-out-over-the-processors", 4, [at(1000, row(10, 1000)), at(2000, row(10, 1400)), at(3000, row(10, 5, "beta"))]);
await sampler("not-readable", 1, [{ now: 1, table: null, cancel: false }]);
await sampler("cancelled-while-read", 1, [{ ...at(1000, row(1, 100)), cancel: true }, at(2000, row(1, 200)), at(3000, row(1, 300))]);
await sampler("cancelled-and-not-readable", 1, [{ now: 1, table: null, cancel: true }]);
await sampler("no-processors", 0, [at(0, row(1, 0)), at(1000, row(1, 250))]);
await sampler("above-hundred", 1, [at(0, row(1, 0)), at(1000, row(1, 2500))]);
await sampler("rounding", 3, [at(0, row(1, 0), row(2, 0), row(3, 0)), at(1000, row(1, 100), row(2, 1.5), row(3, 1.4))]);
await sampler("time-goes-back", 1, [at(1000, row(1, 0)), at(1000, row(1, 10)), at(500, row(1, 20)), at(1500, row(1, 30))]);
await sampler("work-goes-back", 1, [at(0, row(1, 500)), at(1000, row(1, 400)), at(2000, row(1, 500))]);
await sampler("away-for-a-minute", 1, [at(0, row(1, 0)), at(60000), at(61000, row(1, 6100))]);
await sampler("away-for-longer", 1, [at(0, row(1, 0)), at(60001), at(61000, row(1, 6100))]);
await sampler("away-without-a-look", 1, [at(0, row(1, 0)), at(100000, row(1, 10000))]);
await sampler("same-pid-twice", 1, [at(0, row(1, 0), row(2, 0)), at(1000, row(1, 100), row(2, 0), row(1, 300, "beta", 7, 9))]);

// attributeHostProcessTree
const sample = (pid, ppid, command, cpuPercent = 1, rssKb = 1024) => ({ pid, ppid, rssKb, cpuPercent, command });
const attribute = (name, samples, hostPid, agents, builtin = []) => {
  const answer = original.attributeHostProcessTree({
    samples: new Map(samples.map((entry) => [entry.pid, entry])),
    hostPid,
    agents,
    builtinPluginPids: new Map(builtin),
  });
  rows.push({ kind: "attribute", name, samples, hostPid, agents, builtin, answer });
};
const agent = (pid, children = [], workspacePath = "/invented/demo") => ({ pid, provider: "invented", workspacePath, children });
const SERVERS = [
  { pid: 120, serverName: "plugin:one:first", mcpSource: "builtin", pluginName: "one" },
  { pid: 130, serverName: "plugin:two:tools", mcpSource: "plugin", pluginName: "two" },
  { pid: 140, serverName: "third", mcpSource: "custom" },
];
attribute("nearest-known-ancestor", [
  sample(1, 0, "root"), sample(50, 1, "/opt/alpha/alpha"), sample(60, 50, "alpha-host"), sample(70, 60, "/opt/tools/shell"),
  sample(100, 60, "/opt/alpha/alpha", 5, 2048), sample(110, 100, "/opt/tools/packer"), sample(120, 100, "alpha Helper (Plugin)"),
  sample(121, 120, "/opt/tools/runner"), sample(130, 100, "/opt/two/server"), sample(140, 100, "third-runner"),
  sample(150, 60, "Direct Helper.exe"), sample(151, 150, "below.EXE"), sample(999, 1, "unrelated"),
], 60, [agent(100, SERVERS)], [[150, "direct"]]);
attribute("agent-outside-the-tree", [sample(60, 1, "alpha-host"), sample(100, 1, "runner"), sample(101, 100, "server")], 60, [agent(100, [], "C:\\work\\demo")]);
attribute("unsorted", [sample(9, 5, "c"), sample(7, 5, "b"), sample(5, 0, "host"), sample(6, 9, "a")], 5, []);
attribute("own-parent", [sample(5, 5, "host"), sample(6, 5, "a"), sample(7, 7, "loop")], 5, [agent(7)]);
attribute("two-that-name-each-other", [sample(5, 6, "host"), sample(6, 5, "a"), sample(8, 9, "b"), sample(9, 8, "c")], 5, [agent(9)]);
attribute("two-that-name-each-other-unknown", [sample(5, 0, "host"), sample(8, 9, "b"), sample(9, 8, "c")], 5, []);
attribute("host-is-an-agent", [sample(5, 0, "host"), sample(6, 5, "a")], 5, [agent(5)]);
attribute("host-is-absent", [sample(6, 5, "a"), sample(7, 6, "b")], 5, []);
attribute("agent-is-absent", [sample(5, 0, "host"), sample(6, 5, "a")], 5, [agent(77, SERVERS)]);
attribute("nothing", [], 5, []);
attribute("one-pid-two-owners", [sample(5, 0, "host"), sample(120, 5, "a"), sample(121, 120, "b")], 5, [agent(120, SERVERS)], [[121, "x"], [121, "y"]]);
attribute("later-owner-wins", [sample(5, 0, "host"), sample(120, 5, "a")], 5, [agent(100, SERVERS)], [[120, "direct"]]);
attribute("outside-one-below-the-other", [sample(5, 0, "host"), sample(120, 100, "b"), sample(100, 1, "a"), sample(121, 120, "c")], 5, [agent(100, SERVERS)]);
attribute("display-names", ["", "  ", "/", "/opt/x/", " /opt/a b.exe ", ".exe", "/opt/.exe", "a.exe.exe", "C:\\x\\y.exe", "a.ex\u0435", "\u00a0x\ufeff"].map((command, index) => sample(index + 10, 5, command)), 5, []);

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\bhome\b|\/media\//i.test(line)).length;
if (process.argv[2] === "small") {
  for (const [kind, name] of [["cpu", undefined], ["darwin", "crlf"], ["windows", "one"], ["stat", "blanks-and-brackets"], ["rss", "one"], ["reader", "linux"], ["reader", "darwin-table"], ["sampler", "shared-out-over-the-processors"], ["attribute", "unsorted"]]) {
    console.log(ascii(rows.find((entry) => entry.kind === kind && entry.name === name)));
  }
  console.log(`rows ${rows.length}, leaks ${leaks}`);
} else if (process.argv[2] === "record") {
  const out = fileURLToPath(new URL("./process_sampler_probe.out", import.meta.url));
  if (existsSync(out) || leaks > 0) {
    console.log(`not written: exists ${existsSync(out)}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(`rows ${rows.length}, leaks ${leaks}`);
  }
}
