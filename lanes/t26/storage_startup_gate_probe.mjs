// Rows of the original for zcode-agent/zcodeStorageStartupGate.ts and bot-project-runtime/module.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/storage_startup_gate_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/storage_startup_gate_probe.mjs record
//
// No database is opened: a gate only reads the frames it is given. Each `script` row is one gate
// under a mocked clock. A step is `new` (required, the limit or null for the default), `accept`
// (a frame), `wait` (a name; it can be aborted by that name), `aborted-wait` (its signal is aborted
// before), `abort` (a name), `tick`, `dispose`, or `react` (steps that the listener takes inside
// the next event). Beside each step stand what `accept` answered, the events with `isWaiting` as
// the listener saw it, what the listener's own `accept` answered, the ended waits, and the gate's
// snapshot and `isWaiting` afterwards. A random id is written as its form with the number of its
// first appearance. The `module` row is the constant.
import { existsSync, writeFileSync } from "node:fs";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./storage_startup_gate_probe.out", import.meta.url));
const taken = existsSync(out);
const services = new URL("../../../ref/ZCodium-build/packages/services/src/", import.meta.url);
const { ZCodeStorageStartupGate } = await import(new URL("zcode-agent/zcodeStorageStartupGate.ts", services).href);
const { botProjectRuntimeModule } = await import(new URL("bot-project-runtime/module.ts", services).href);
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const rows = [{ kind: "meta", node: process.version }, { kind: "module", value: botProjectRuntimeModule }];

const script = async (name, steps) => {
  let gate;
  let events = [];
  let inside = [];
  let ended = [];
  let reactions = [];
  const signals = new Map();
  const ids = [];
  const masked = (value) =>
    value === undefined
      ? null
      : JSON.parse(
          JSON.stringify(value).replace(/[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/g, (id) => {
            if (!ids.includes(id)) ids.push(id);
            return `UUID-${ids.indexOf(id) + 1}`;
          }),
        );
  const wait = (label, signal) =>
    gate.wait(signal).then(
      () => ended.push([label, null]),
      (error) => ended.push([label, error.message]),
    );
  const take = ([what, first, second]) => {
    if (what === "new") {
      gate = second === null ? new ZCodeStorageStartupGate(first) : new ZCodeStorageStartupGate(first, second);
      gate.onDidChange((state) => {
        events.push({ state: masked(state), waiting: gate.isWaiting });
        const now = reactions;
        reactions = [];
        for (const step of now) inside.push(take(step));
      });
    } else if (what === "accept") {
      return gate.accept(first);
    } else if (what === "wait") {
      signals.set(first, new AbortController());
      wait(first, signals.get(first).signal);
    } else if (what === "wait-without-a-signal") {
      wait(first);
    } else if (what === "aborted-wait") {
      wait(first, AbortSignal.abort(new Error("stopped")));
    } else if (what === "abort") {
      signals.get(first).abort(new Error("stopped"));
    } else if (what === "tick") {
      mock.timers.tick(first);
    } else if (what === "dispose") {
      gate.dispose();
    } else if (what === "react") {
      reactions = first;
    } else {
      throw new Error("no such step");
    }
    return null;
  };
  const answers = [];
  for (const step of steps) {
    const answer = take(step);
    for (let turn = 0; turn < 4; turn += 1) await setImmediate();
    ended.sort(([a], [b]) => (a < b ? -1 : 1));
    answers.push({ step, answer, events, inside, ended, snapshot: masked(gate.snapshot), waiting: gate.isWaiting });
    events = [];
    inside = [];
    ended = [];
  }
  rows.push({ kind: "script", name, answers });
};

const frame = (phase, sequence, more = {}) => [
  "accept",
  { schemaVersion: 1, attemptId: "attempt-1", sequence, databaseId: "opaque-db", databaseKind: "session", phase, elapsedMs: 0, ...more },
];
const failed = (sequence, errorCode, more = {}) => frame("failed", sequence, { errorCode, ...more });
const required = ["new", true, null];
const free = ["new", false, null];
const wait = ["wait", "w"];
const later = ["wait", "later"];
const dispose = ["dispose"];

// The cases of the original's own test.
await script("only-the-right-ready-opens", [required, wait, frame("checking", 1), frame("migrating", 3), frame("ready", 2), frame("ready", 4, { attemptId: "other-attempt" }), frame("ready", 4), dispose]);
await script("a-long-migration-is-no-timeout", [required, frame("checking", 1), frame("migrating", 2), wait, ["tick", 240000], frame("ready", 3), dispose]);
await script("silence-ends-at-its-limit", [["new", true, 30], wait, ["tick", 29], ["tick", 1], later, dispose]);
await script("a-failed-frame-ends-the-wait", [required, wait, failed(1, "checksum_mismatch"), later, dispose]);
await script("a-closed-connection-ends-the-wait", [required, frame("migrating", 1), wait, dispose, later]);
await script("an-older-agent-is-not-waited-for", [free, wait, frame("ready", 1, { secret: "invalid-extra-field" }), frame("checking", 1), frame("ready", 2), frame("migrating", 3), dispose]);
// The first status.
await script("the-default-limit", [required, wait, ["tick", 29999], ["tick", 1]]);
await script("no-limit-where-nothing-is-required", [free, ["tick", 30000], wait]);
await script("a-refused-frame-leaves-the-limit", [["new", true, 30], frame("checking", 0), ["tick", 30], wait]);
await script("a-first-frame-at-the-limits-edge", [["new", true, 30], ["tick", 29], frame("checking", 1), ["tick", 1], wait, dispose]);
await script("a-frame-behind-the-limit", [["new", true, 30], ["tick", 30], frame("checking", 2), frame("ready", 3), wait]);
// Which frame follows which.
await script("every-phase", [required, wait, frame("checking", 1), frame("waiting_for_lock", 2), frame("migrating", 3), frame("committing", 4), frame("ready", 5)]);
await script("another-database", [required, frame("checking", 1), frame("migrating", 2, { databaseId: "other-db" }), wait]);
await script("another-kind-of-the-same-database", [required, frame("checking", 1), frame("migrating", 2, { databaseKind: "tasks-index" }), wait]);
await script("the-same-sequence", [required, frame("checking", 2), frame("migrating", 2), frame("migrating", 1)]);
await script("a-first-frame-with-a-high-sequence", [required, frame("ready", 9), wait]);
await script("nothing-behind-ready", [required, frame("ready", 1), failed(2, "io_error"), frame("checking", 3), wait, ["tick", 30000], dispose, later]);
await script("nothing-behind-failed", [required, failed(1, "corrupt"), frame("ready", 2), failed(3, "io_error"), wait]);
await script("failed-where-nothing-is-required", [free, failed(1, "open_failed"), wait, dispose]);
await script("open-frames-where-nothing-is-required", [free, wait, frame("checking", 1), later, frame("ready", 2)]);
await script("ready-at-once-where-nothing-is-required", [free, frame("ready", 1), wait, dispose]);
for (const code of ["storage_full", "permission_denied", "io_error", "out_of_memory", "corrupt", "open_failed", "lock_timeout", "checksum_mismatch", "sql_failed", "startup_status_timeout", "transport_closed", "unsupported_runtime"]) {
  await script(`failed-${code}`, [required, wait, failed(1, code)]);
}
// Frames that the schema refuses.
await script("refused-frames", [
  required,
  ["accept", null],
  ["accept", "ready"],
  ["accept", []],
  ["accept", {}],
  frame("failed", 1),
  frame("asleep", 1),
  frame("ready", 1.5),
  frame("ready", -1),
  frame("ready", 9007199254740992),
  frame("ready", 1, { schemaVersion: 2 }),
  frame("ready", 1, { attemptId: "" }),
  frame("ready", 1, { elapsedMs: -1 }),
  failed(1, "asleep"),
  wait,
]);
await script("an-error-code-on-an-open-frame", [required, frame("migrating", 1, { errorCode: "io_error" }), dispose]);
await script("the-frames-other-members-stay", [required, frame("migrating", 1, { completed: 2, total: 5, elapsedMs: 12.5 }), dispose]);
await script("the-highest-sequence", [required, frame("migrating", 9007199254740991), dispose]);
// Waits.
await script("an-aborted-wait", [required, wait, later, ["abort", "w"], frame("ready", 1), ["abort", "later"]]);
await script("aborted-before-the-wait", [required, ["aborted-wait", "w"], failed(1, "io_error"), ["aborted-wait", "later"]]);
await script("aborted-before-a-free-wait", [free, ["aborted-wait", "w"]]);
await script("waits-without-a-signal", [required, ["wait-without-a-signal", "a"], failed(1, "io_error"), ["wait-without-a-signal", "b"]]);
// Dispose.
await script("dispose-before-any-frame", [required, wait, dispose, dispose, ["tick", 30000], later]);
await script("dispose-where-nothing-is-required", [free, dispose, wait, frame("checking", 1), later, frame("ready", 2)]);
await script("dispose-twice-with-a-wait-between", [free, dispose, frame("checking", 1), wait, dispose, later]);
// What a listener does inside the event.
await script("a-wait-inside-the-limits-event", [["new", true, 30], ["react", [later]], ["tick", 30]]);
await script("dispose-inside-the-limits-event", [["new", true, 30], wait, ["react", [later, dispose]], ["tick", 30], ["wait", "last"]]);
await script("a-frame-inside-the-limits-event", [["new", true, 30], wait, ["react", [frame("ready", 2)]], ["tick", 30]]);
await script("a-wait-inside-a-failed-frames-event", [required, ["react", [later]], failed(1, "io_error")]);
await script("a-frame-inside-a-frames-event", [required, wait, ["react", [frame("ready", 2)]], frame("checking", 1)]);
await script("dispose-inside-a-frames-event", [required, wait, ["react", [dispose]], frame("checking", 1), later]);
await script("a-wait-inside-the-dispose-event", [required, frame("checking", 1), ["react", [later]], dispose]);

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const name of ["silence-ends-at-its-limit", "dispose-inside-the-limits-event"]) console.log(ascii(rows.find((row) => row.name === name)));
  console.log(ascii(rows[1]));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
