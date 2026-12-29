// Lane t23 run 82: the ORIGINAL's concurrency controller (dynamic-workflow engine/concurrency.ts),
// its compiled copy. The class imports nothing at run time: no double, no program, no connection.
// One row is one controller and one sequence of signals:
//   { kind, name, initial, growthLimit?, steps: [{ signal, args, answer, snapshot }] }
// `args` begins with the signal's `now` (the signal "snapshot" has none); `answer` is what the
// method gave back; `snapshot` is the whole snapshot behind it. JSON has no NaN and no infinite
// number: they stand as the texts "NaN", "Infinity" and "-Infinity".
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/concurrency_controller_probe.mjs small
//      (one line for the first row of each kind, nothing is written), then the same with `record`.
import { existsSync, writeFileSync } from "node:fs";

const REPO = "/path/to/polybius-dev/Rust-Port";
const ENGINE = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/dynamic-workflow/dist/engine";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { ConcurrencyController } = await import(`${ENGINE}/concurrency.js`);

const OUT = "lanes/t23/concurrency_controller_probe.out";
const T = 1_000_000;
const IDLE = 300_000;
const ROWS = [];

const plain = (value) => {
  if (typeof value === "number" && !Number.isFinite(value)) return String(value);
  if (Array.isArray(value)) return value.map(plain);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, plain(item)]));
  }
  return value;
};

const row = (kind, name, [initial, growthLimit], ...steps) => {
  const subject = growthLimit === undefined
    ? new ConcurrencyController("p/m", initial)
    : new ConcurrencyController("p/m", initial, growthLimit);
  ROWS.push({
    kind,
    name,
    initial,
    ...(growthLimit === undefined ? {} : { growthLimit }),
    // An argument is one signal or a list of signals.
    steps: steps.flatMap((step) => (typeof step[0] === "string" ? [step] : step)).map(([signal, ...args]) => {
      const answer = subject[signal](...args);
      return { signal, args: plain(args), answer: plain(answer), snapshot: plain(subject.snapshot()) };
    }),
  });
};

const observe = (now) => ["observe", now];
const can = (now) => ["canAdmit", now];
const admit = (now) => ["admitted", now];
const good = (now, epoch) => ["succeeded", now, epoch];
const bad = (now, epoch, retry, reason = "rate_limited") =>
  retry === undefined ? ["throttled", now, epoch, reason] : ["throttled", now, epoch, reason, retry];
const transient = (now) => ["failedTransient", now];
const ended = (now) => ["ended", now];
const waiters = (now, count) => ["waiters", now, count];
const limit = (now, to) => ["setGrowthLimit", now, to];
const seed = (now, to) => ["seed", now, to];
// `count` requests, each admitted and then ended well under `epoch`.
const goods = (now, epoch, count) =>
  Array.from({ length: count }, (_, at) => [admit(now + at), good(now + at, epoch)]).flat();
// The cap falls from the initial by the factor; nothing is in flight behind it, the epoch is 1.
const fallen = (now = T) => [admit(now), bad(now, 0)];
// The cap stands one above a proven 8 (initial 8, a waiter); the epoch is 0.
const grown = [waiters(T, 2), ...goods(T, 0, 4)];

row("construct", "no growth limit", [8], ["snapshot"]);
row("construct", "a limit above the initial", [8, 16], ["snapshot"]);
row("construct", "a limit at the initial", [8, 8], ["snapshot"]);
row("construct", "a limit below the initial", [8, 3], ["snapshot"]);
row("construct", "an initial of one", [1, 2], ["snapshot"]);

for (const [name, step] of [
  ["snapshot", ["snapshot"]], ["canAdmit", can(T)], ["observe", observe(T)], ["admitted", admit(T)],
  ["succeeded", good(T, 0)], ["throttled", bad(T, 0)], ["failedTransient", transient(T)],
  ["ended", ended(T)], ["waiters", waiters(T, 3)], ["setGrowthLimit", limit(T, 12)],
  ["seed", seed(T, 12)],
]) row("alone", name, [8, 16], [step]);

row("growth", "four successes with a waiter", [8, 16], grown);
row("growth", "three successes with a waiter", [8, 16], waiters(T, 1), ...goods(T, 0, 3));
row("growth", "four without a waiter, then a waiter and a fifth", [8, 16], ...goods(T, 0, 4), waiters(T, 1), ...goods(T + 9, 0, 1));
row("growth", "at the limit", [8], waiters(T, 1), ...goods(T, 0, 5));
row("growth", "up to the limit and no further", [2, 4], waiters(T, 1), ...goods(T, 0, 13));
row("growth", "a transient failure clears the streak", [8, 16], waiters(T, 1), ...goods(T, 0, 3), admit(T), transient(T), ...goods(T, 0, 4));
row("growth", "an ended request keeps the streak", [8, 16], waiters(T, 1), ...goods(T, 0, 3), admit(T), ended(T), ...goods(T, 0, 1));

row("throttle", "no last good value", [8, 16], admit(T), bad(T, 0));
row("throttle", "above the last good value", [8, 16], grown, admit(T), bad(T, 0));
row("throttle", "above the last good value, then at it", [8, 16], grown, admit(T), bad(T, 0), admit(T), bad(T, 1));
row("throttle", "a cap that is its own last good value", [8], ...goods(T, 0, 4), admit(T), bad(T, 0));
row("throttle", "provider_overloaded", [8, 16], admit(T), bad(T, 0, undefined, "provider_overloaded"));
row("throttle", "offpeak_queued", [8, 16], admit(T), bad(T, 0, undefined, "offpeak_queued"));
row("throttle", "at the floor", [1], admit(T), bad(T, 0));
row("throttle", "at the floor with a retry-after", [1], admit(T), bad(T, 0, 500));
row("throttle", "down from 32 to the floor", [32], ...Array.from({ length: 14 }, (_, epoch) => [admit(T), bad(T, epoch)]).flat());

row("old_epoch", "two of one batch", [8, 16], admit(T), admit(T), bad(T, 0), bad(T, 0));
row("old_epoch", "a throttle clears the streak and sets the cooldown", [8, 16], admit(T), fallen(), ...goods(T, 1, 2), bad(T + 5, 0, 700));
row("old_epoch", "a success does not count", [8, 16], admit(T), fallen(), ...goods(T, 1, 3), good(T, 0));

row("cooldown", "below, at and above its end", [8], admit(T), bad(T, 0, 1000), can(T), can(T + 999), can(T + 1000), can(T + 1001));
row("cooldown", "a later end wins", [8], admit(T), admit(T), bad(T, 0, 1000), bad(T, 0, 2000), can(T + 1500));
row("cooldown", "a shorter one does not shorten it", [8], admit(T), admit(T), bad(T, 0, 2000), bad(T, 0, 1000), can(T + 1500));
row("cooldown", "a retry-after of zero", [8], admit(T), bad(T, 0, 0), can(T));
row("cooldown", "a negative retry-after", [8], admit(T), bad(T, 0, -5), can(T));
row("cooldown", "no retry-after, and a full house", [2], admit(T), can(T), admit(T), can(T), bad(T, 0), can(T), ended(T), can(T));

row("idle", "one millisecond below", [8, 16], fallen(), observe(T + IDLE - 1));
row("idle", "at the limit", [8, 16], fallen(), observe(T + IDLE));
row("idle", "above the limit, then once more", [8, 16], fallen(), observe(T + IDLE + 1), observe(T + 2 * IDLE));
row("idle", "a request in flight holds it off", [8, 16], admit(T), fallen(), observe(T + IDLE), ended(T + IDLE), observe(T + IDLE));
row("idle", "a cooldown that still runs is dropped", [8, 16], admit(T), bad(T, 0, 600_000), can(T + IDLE), observe(T + IDLE), can(T + IDLE));
row("idle", "clean and at the initial", [8, 16], admit(T), ended(T), observe(T + IDLE));
row("idle", "at the initial with a streak: the epoch turns", [8, 16], ...goods(T, 0, 2), observe(T + IDLE + 9));
row("idle", "at the initial with a last throttle alone", [1], fallen(), observe(T + IDLE));
row("idle", "a grown cap", [8, 16], grown, observe(T + IDLE + 9));
row("idle", "a time that runs backwards", [8, 16], fallen(), observe(T - IDLE));
row("idle", "no request was ever admitted", [8, 16], bad(T, 0), observe(T + 9 * IDLE));
for (const [name, step] of [
  ["canAdmit does not reset", can(T + IDLE)], ["admitted does not reset", admit(T + IDLE)],
  ["by succeeded", good(T + IDLE, 1)], ["by throttled", bad(T + IDLE, 1)],
  ["by failedTransient", transient(T + IDLE)], ["by ended", ended(T + IDLE)],
  ["by waiters", waiters(T + IDLE, 2)], ["by setGrowthLimit", limit(T + IDLE, 12)],
]) row("idle", name, [8, 16], fallen(), [step]);

row("limit", "raised", [8, 16], limit(T, 32));
row("limit", "the same", [8, 16], limit(T, 16));
row("limit", "below the cap, the last good value above it", [8, 16], waiters(T, 1), seed(T, 16), ...goods(T, 1, 4), limit(T, 12));
row("limit", "below the cap, the last good value below it", [8, 16], grown, ...goods(T, 0, 4), limit(T, 9));
row("limit", "below the initial", [8, 16], seed(T, 16), limit(T, 3));
row("limit", "a throttle of the epoch before it", [8, 16], seed(T, 16), admit(T), limit(T, 10), bad(T, 1), can(T));
row("limit", "lowered to a cap that stands at it", [8, 16], seed(T, 12), limit(T, 12));

row("seed", "above the cap", [8, 16], seed(T, 12));
row("seed", "above the growth limit", [8, 16], seed(T, 40));
row("seed", "at the cap", [8, 16], seed(T, 8));
row("seed", "below the cap", [8, 16], seed(T, 4));
row("seed", "299,999 ms behind a throttle", [8, 16], admit(T), fallen(), seed(T + IDLE - 1, 12));
row("seed", "300,000 ms behind a throttle, one in flight", [8, 16], admit(T), fallen(), seed(T + IDLE, 12));
row("seed", "it forgets the good and the bad value, then falls by the factor", [8, 32], grown, admit(T), bad(T, 0), admit(T + IDLE), seed(T + IDLE, 32), bad(T + IDLE, 2), admit(T + IDLE), bad(T + IDLE, 3));
row("seed", "it clears the streak", [8, 16], ...goods(T, 0, 3), seed(T, 12), ...goods(T, 1, 1));

row("finds", "a reset, then a throttle from the admitted epoch: one change", [8, 16], fallen(), bad(T + IDLE, 1, 500));
row("finds", "a reset, then a throttle from the epoch behind it: two", [8, 16], fallen(), bad(T + IDLE, 2, 500));
row("finds", "an admitted throttle after a long flight: no reset", [8, 16], fallen(), admit(T), bad(T + 2 * IDLE, 1));
row("finds", "a reset, then a seed: two", [8, 16], fallen(), seed(T + IDLE, 12));

for (const to of [10.9, 8.5, 0, -3, -3.5, Number.NaN, Infinity, -Infinity]) {
  row("numbers", `a growth limit of ${to}`, [8, 16], waiters(T, 1), seed(T, 12), limit(T, to), can(T), ...goods(T, 2, 4), admit(T), bad(T, 2));
}
for (const to of [10.9, 8.9, -3.5, Number.NaN, Infinity, -Infinity]) {
  row("numbers", `a seed of ${to}`, [8, 16], seed(T, to), can(T), admit(T), bad(T, 1));
}
for (const after of [0.5, 1500.75, Number.NaN, Infinity, -Infinity]) {
  row("numbers", `a retry-after of ${after}`, [8, 16], admit(T), bad(T, 0, after), can(T + 1), can(T + 1501), observe(T + IDLE));
}
// Whether the controller ever leaves a cap that is no number.
for (const [name, step] of [["a seed", seed(T, Number.NaN)], ["a growth limit", limit(T, Number.NaN)]]) {
  row("numbers", `a cap of NaN by ${name}, then every signal`, [8, 16], waiters(T, 1), step, can(T), admit(T), good(T, 1), ...goods(T, 1, 3), admit(T), bad(T, 1), observe(T + IDLE), can(T + IDLE), ...goods(T + IDLE, 3, 4));
}
row("numbers", "a growth limit of NaN, then an idle reset and a limit",[8, 16], fallen(), limit(T, Number.NaN), can(T), observe(T + IDLE), can(T + IDLE), limit(T + IDLE, 16));

row("numbers", "a cap that grows under a growth limit of Infinity", [8, 16], waiters(T, 1), limit(T, Infinity), ...goods(T, 0, 40));

const names = new Set(ROWS.map((item) => `${item.kind}/${item.name}`));
if (names.size !== ROWS.length) throw new Error("two rows have one name");
const raised = ROWS.find((item) => item.name === "four successes with a waiter").steps.at(-1);
if (raised.answer.length !== 1 || raised.answer[0].reason !== "recovered") throw new Error("the class was not reached");
const kinds = [...new Set(ROWS.map((item) => item.kind))];
const mode = process.argv.at(-1);
if (mode === "small") {
  for (const kind of kinds) {
    const first = ROWS.find((item) => item.kind === kind);
    const last = first.steps.at(-1);
    console.log(kind, ROWS.filter((item) => item.kind === kind).length, "|", first.name, "| cap", last.snapshot.cap, "epoch", last.snapshot.epoch, "in flight", last.snapshot.inFlight);
  }
} else if (mode === "record" || mode === "again") {
  // The first line is the head: every kind with its number of rows.
  const count = (kind) => ROWS.filter((item) => item.kind === kind).length;
  const head = { kind: "head", rows: Object.fromEntries(kinds.map((kind) => [kind, count(kind)])) };
  const text = [head, ...ROWS].map((item) => `${JSON.stringify(item)}\n`).join("");
  if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a byte outside ASCII");
  if (/media|home/i.test(text)) throw new Error("a fact of the machine");
  // `again` writes a standing record anew, where a row came on top.
  if (mode === "record" && existsSync(OUT)) throw new Error("the record stands already");
  writeFileSync(OUT, text);
}
console.log(mode, "rows", ROWS.length, "signals", ROWS.reduce((sum, item) => sum + item.steps.length, 0));
