// Rows of the original for process/processTreeWaiter.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_waiter_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/process_tree_waiter_probe.mjs record
//
// NO PROCESS IS STARTED, SIGNALLED, ASKED OR WAITED FOR: `process.kill` is a double over a table of
// invented ids and ends the probe at any signal but 0; the child and the terminator are plain
// objects; setTimeout, setInterval, their clears and Date.now run on a clock that only this script
// moves. The platform is set to "linux"; no win32 row is taken.
// One row, `node-timer`, is node's own timer with a delay above 2^31-1, taken before the doubles.
//
// A case is data. `inside` runs within the call of the terminator, `steps` at their times:
//   { set: [pid, "yes" | "ESRCH" | "EPERM"] }  what the table answers from now on
//   { exit: true }                             the child exits: its state first, then its listeners
//   { force: { pids, root } }                  the force step's answer, at once
//   { schedule: { pids, root } }               a timer at `forceAfterMs` for that answer, handed over
//   { fail: true }                             the terminator throws
// At equal times a step runs before a timer, and timers run in the order in which they were set.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const mode = process.argv[2];
if (mode !== "small" && mode !== "record") throw new Error("small or record");
const OUT = fileURLToPath(new URL("./process_tree_waiter_probe.out", import.meta.url));

// Node's own timer above its limit.
process.removeAllListeners("warning");
const warnings = [];
process.on("warning", (warning) => warnings.push(warning.name));
const early = await new Promise((resolve) => {
  const long = setTimeout(() => { clearTimeout(guard); resolve(true); }, 2 ** 31);
  const guard = setTimeout(() => { clearTimeout(long); resolve(false); }, 1000);
});
const rows = [
  { kind: "meta", node: process.version, note: "process.kill, the timers and the clock are doubles: no process was started, signalled, asked or waited for" },
  { kind: "node-timer", delay: 2 ** 31, firedWithinASecond: early, warnings },
];

await import("../t23/node_ts_hooks.mjs");

const ends = (why) => { process.stderr.write(`THE PROBE ENDS: ${why}\n`); process.exit(70); };
let now = 0;
let order = 0;
let timers = new Map();
let set = [];
let asked = [];
let table = new Map();
const add = (kind, task, delay) => {
  const timer = { id: ++order, kind, task, delay, due: now + delay };
  timers.set(timer.id, timer);
  set.push([kind, now, delay]);
  return timer;
};
const clear = (timer) => { if (timer) timers.delete(timer.id); };
process.kill = (pid, signal) => {
  if (signal !== 0) ends("a signal other than 0");
  const answer = table.get(pid) ?? "ESRCH";
  asked.push([now, pid, answer]);
  if (answer !== "yes") throw Object.assign(new Error(`kill ${answer}`), { code: answer, syscall: "kill" });
  return true;
};
globalThis.setTimeout = (task, delay) => add("timeout", task, delay);
globalThis.setInterval = (task, delay) => add("interval", task, delay);
globalThis.clearTimeout = clear;
globalThis.clearInterval = clear;
Date.now = () => 1700000000000 + now;
Object.defineProperty(process, "platform", { value: "linux" });

const { waitForProcessTreeTermination } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/process/processTreeWaiter.ts");

const identity = (pid) => ({ parentPid: 4000, pid, processGroupId: 4001, startTime: `invented-${pid}` });
const forceResult = ({ pids, root }) => ({ identities: pids.map(identity), ...(root === undefined ? {} : { unverifiedRootPid: root }) });
const settleMicrotasks = async () => { for (let turn = 0; turn < 8; turn += 1) await null; };

const run = async (name, input) => {
  now = 0; order = 0; timers = new Map(); set = []; asked = [];
  table = new Map(input.table ?? []);
  const log = [];
  const listeners = new Set();
  const child = {
    pid: input.pid,
    exitCode: input.exited ? 0 : null,
    signalCode: null,
    once: (event, listener) => { if (event !== "exit") ends("another event"); listeners.add(listener); },
    off: (event, listener) => { if (event !== "exit") ends("another event"); listeners.delete(listener); },
  };
  let calls = 0;
  let handed = null;
  let forced = [];
  const act = (action, options) => {
    if (action.set) table.set(...action.set);
    else if (action.exit) { child.exitCode = 0; for (const listener of [...listeners]) { listeners.delete(listener); listener(0, null); } }
    else if (action.force) options.onForceCleanup(forceResult(action.force));
    else if (action.schedule) options.onForceTimerScheduled(setTimeout(() => { forced.push(now); options.onForceCleanup(forceResult(action.schedule)); }, options.forceAfterMs));
    else if (action.fail) throw new Error("invented");
    else ends("an unknown action");
  };
  let waitOptions;
  const ownership = { childStillOwned: input.owned, currentIdentities: input.current.map(identity), knownIdentities: (input.known ?? input.current).map(identity) };
  const terminate = (given, options) => {
    calls += 1;
    if (given !== child) ends("another child");
    waitOptions = options;
    handed = {
      forceAfterMs: options.forceAfterMs,
      waitAfterForceMs: options.waitAfterForceMs ?? null,
      keepForceTimerRef: options.keepForceTimerRef,
      known: options.knownIdentities.map(({ pid }) => pid),
      sameOwnership: options.resolvedOwnership === ownership,
      traceId: options.traceId,
    };
    for (const action of input.inside ?? []) act(action, options);
  };
  const options = {
    traceId: "trace-1",
    log: {
      debug: (...args) => log.push(["debug", now, ...args]),
      warn: (...args) => log.push(["warn", now, ...args]),
    },
    ...(input.forceAfterMs === undefined ? {} : { forceAfterMs: input.forceAfterMs }),
    ...(input.waitAfterForceMs === undefined ? {} : { waitAfterForceMs: input.waitAfterForceMs }),
  };
  let ended = null;
  waitForProcessTreeTermination(child, options, ownership, false, terminate).then(
    (value) => { ended = { value, at: now }; },
    (error) => { ended = { error: error.message, at: now }; },
  );
  await settleMicrotasks();
  const steps = [...(input.steps ?? [])];
  for (;;) {
    const timer = [...timers.values()].sort((a, b) => a.due - b.due || a.id - b.id)[0];
    const step = steps[0];
    const at = Math.min(timer?.due ?? Infinity, step?.at ?? Infinity);
    if (at > input.until) break;
    now = at;
    if (step?.at === at) { steps.shift(); act(step, waitOptions); }
    else if (timer.kind === "timeout") { timers.delete(timer.id); timer.task(); }
    else { timer.due = now + timer.delay; timers.delete(timer.id); timer.id = ++order; timers.set(timer.id, timer); timer.task(); }
    await settleMicrotasks();
  }
  return { kind: "case", name, input, ended, terminated: calls, handed, asked, timers: set, log, forced, left: { timers: timers.size, listeners: listeners.size } };
};

const ROOT = 4001;
const tree = { pid: ROOT, owned: true, current: [ROOT, 4002], table: [[ROOT, "yes"], [4002, "yes"]] };
const gone = [{ set: [ROOT, "ESRCH"] }, { set: [4002, "ESRCH"] }];
const at = (time, ...actions) => actions.map((action) => ({ at: time, ...action }));
const cases = [
  ["no-pid", { ...tree, pid: undefined, until: 5000 }],
  ["gone-at-once", { ...tree, table: [], inside: [{ schedule: { pids: [] } }], until: 5000 }],
  ["exit-then-descendant", { ...tree, inside: [{ schedule: { pids: [] } }], steps: [...at(10, gone[0], { exit: true }), ...at(60, gone[1])], until: 5000 }],
  ["exit-takes-the-whole-tree", { ...tree, inside: [{ schedule: { pids: [] } }], steps: at(10, ...gone, { exit: true }), until: 5000 }],
  ["tree-gone-without-an-exit-event", { ...tree, inside: [{ schedule: { pids: [] } }], steps: at(10, ...gone), until: 5000 }],
  ["force-step-ends-all", { ...tree, inside: [{ schedule: { pids: [] } }], until: 5000 }],
  ["force-step-then-gone", { ...tree, inside: [{ schedule: { pids: [ROOT, 4002] } }], steps: at(2060, ...gone), until: 5000 }],
  ["residue", { ...tree, inside: [{ schedule: { pids: [ROOT, 4002] } }], steps: at(2060, gone[0]), until: 5000 }],
  ["residue-of-two", { ...tree, inside: [{ schedule: { pids: [4002, ROOT] } }], until: 5000 }],
  ["replaced-identities", { ...tree, inside: [{ schedule: { pids: [4003] } }], steps: at(5, { set: [4003, "yes"] }), until: 5000 }],
  ["wait-of-zero", { ...tree, waitAfterForceMs: 0, inside: [{ schedule: { pids: [ROOT, 4002] } }], until: 5000 }],
  ["own-times", { ...tree, forceAfterMs: 40, waitAfterForceMs: 30, inside: [{ schedule: { pids: [4002] } }], until: 5000 }],
  ["force-after-zero", { ...tree, forceAfterMs: 0, waitAfterForceMs: 30, inside: [{ schedule: { pids: [4002] } }], until: 5000 }],
  ["unverified-root", { ...tree, current: [4002], table: [[ROOT, "yes"]], inside: [{ schedule: { pids: [], root: ROOT } }], until: 5000 }],
  ["unverified-root-exits", { ...tree, current: [4002], inside: [{ schedule: { pids: [] } }], steps: [...at(10, { exit: true }), ...at(30, gone[1])], until: 5000 }],
  ["root-not-owned", { ...tree, owned: false, current: [4002], table: [[ROOT, "yes"]], inside: [{ schedule: { pids: [] } }], until: 5000 }],
  ["root-from-the-force-step-and-exited", { ...tree, exited: true, inside: [{ schedule: { pids: [], root: ROOT } }], until: 5000 }],
  ["exited-before-the-call", { ...tree, exited: true, inside: [{ schedule: { pids: [] } }], steps: at(40, ...gone), until: 5000 }],
  ["refused-with-eperm", { ...tree, table: [[ROOT, "EPERM"], [4002, "EPERM"]], inside: [{ schedule: { pids: [] } }], until: 5000 }],
  ["one-id-refused", { ...tree, table: [[ROOT, "yes"], [4002, "EPERM"]], inside: [{ schedule: { pids: [ROOT, 4002] } }], until: 5000 }],
  ["id-given-away-before-the-force-step", { ...tree, inside: [{ schedule: { pids: [] } }], steps: [...at(10, gone[0], gone[1], { set: [4002, "yes"] }, { exit: true })], until: 5000 }],
  ["force-step-inside-and-gone", { ...tree, inside: [...gone, { force: { pids: [] } }], until: 5000 }],
  ["force-step-inside-and-alive", { ...tree, inside: [{ force: { pids: [4002] } }], until: 5000 }],
  ["timer-handed-over-after-the-end", { ...tree, inside: [...gone, { force: { pids: [] } }, { schedule: { pids: [] } }], until: 5000 }],
  ["second-force-step", { ...tree, inside: [{ schedule: { pids: [ROOT, 4002] } }], steps: at(2110, { force: { pids: [4002] } }), until: 5000 }],
  ["force-step-after-the-end", { ...tree, table: [], steps: at(100, { force: { pids: [4002] } }), until: 5000 }],
  ["no-force-step-no-exit", { ...tree, until: 60000 }],
  ["no-force-step-but-an-exit", { ...tree, steps: at(10, { exit: true }), until: 200 }],
  ["wait-above-the-limit", { ...tree, waitAfterForceMs: 2 ** 31, inside: [{ schedule: { pids: [4002] } }], until: 2100 }],
  ["terminator-throws", { ...tree, inside: [{ fail: true }], until: 100 }],
];

// THE DOUBLES ARE PROVEN FIRST: the questions, the timers and the end must be this script's own.
{
  const row = await run("proof", { ...tree, inside: [{ schedule: { pids: [4002] } }], until: 5000 });
  if (row.asked.length === 0 || row.timers.length < 3 || row.ended?.at !== 2250) ends("the doubles do not hold");
}
const chosen = mode === "small" ? cases.filter(([name]) => ["no-pid", "exit-then-descendant", "residue"].includes(name)) : cases;
for (const [name, input] of chosen) rows.push(await run(name, input));

const ascii = (text) => text.replace(/[^\n -~]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (mode === "small") {
  for (const row of rows.slice(1)) {
    process.stdout.write(`${ascii(JSON.stringify(row.kind === "case" ? { name: row.name, ended: row.ended, terminated: row.terminated, asked: row.asked.length, timers: row.timers.length, log: row.log.length, left: row.left } : row))}\n`);
  }
} else {
  if (existsSync(OUT)) ends("the record stands and is not written again");
  writeFileSync(OUT, `${rows.map((row) => ascii(JSON.stringify(row))).join("\n")}\n`, { flag: "wx" });
  process.stdout.write(`${rows.length} rows, ${rows.filter((row) => row.kind === "case").length} cases\n`);
}
