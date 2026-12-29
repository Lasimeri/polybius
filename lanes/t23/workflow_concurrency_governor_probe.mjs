// Lane t23 run 83: the ORIGINAL's governor of the workflows' concurrency (bootstrap
// app/workflow-concurrency-governor.ts), its compiled copy, over the original's own controller and
// failure policy. One row is one FRESH governor and one sequence of steps:
//   { kind, name, defaultConcurrency, steps: [{ op, args, at, answer, events, snapshots }] }
// `at` is the double's clock in front of the step. `events` is ONE list in the order of happening:
//   { change, to }              a listener was called (`to` is its label)
//   { timer, set: delay }, { timer, ended: true }, { timer, fired: true }
//   { granted }, { refused, reason: "the signal's own" | "made by the governor", message? }
// A grant and a refusal reach their waiter as a promise, so they stand behind all that their step
// did itself. `snapshots` holds the snapshot of each key of the row, null where there is no bucket.
// JSON has no NaN and no infinite number: they stand as the texts "NaN", "Infinity", "-Infinity".
// THE CLOCK AND THE TIMERS ARE DOUBLES; the engine's own Date.now and setTimeout throw meanwhile.
// It starts no program, opens no connection and writes no file but its record.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/workflow_concurrency_governor_probe.mjs small
//      (one line for each kind, nothing is written), then the same with `record`.
import { existsSync, writeFileSync } from "node:fs";

const REPO = "/path/to/polybius-dev/Rust-Port";
const APP = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist/app";
if (process.cwd() !== REPO) throw new Error("run from Rust-Port");
const { createWorkflowConcurrencyGovernor, getWorkflowConcurrencyGovernor } =
  await import(`${APP}/workflow-concurrency-governor.js`);

const OUT = "lanes/t23/workflow_concurrency_governor_probe.out";
const T0 = 1_000_000;
const IDLE = 300_000;
const KEY = "p/m";
const OTHER = "p/n";
const ROWS = [];

const plain = (value) => {
  if (value === undefined) return null;
  if (typeof value === "number" && !Number.isFinite(value)) return String(value);
  if (Array.isArray(value)) return value.map(plain);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value).filter(([, item]) => item !== undefined).map(([key, item]) => [key, plain(item)]),
    );
  }
  return value;
};
const settle = async () => {
  for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
};

/** One governor over the doubles, and what its row holds by label. */
const world = (defaultConcurrency) => {
  const w = { at: T0, events: [], timers: [], tickets: new Map(), signals: new Map(), listeners: new Map(), ends: new Map(), newest: undefined };
  w.governor = createWorkflowConcurrencyGovernor({
    defaultConcurrency,
    now: () => w.at,
    schedule: (callback, delay) => {
      const timer = { id: w.timers.length + 1, callback, stands: true };
      w.timers.push(timer);
      w.events.push({ timer: timer.id, set: delay });
      return () => {
        timer.stands = false;
        w.events.push({ timer: timer.id, ended: true });
      };
    },
  });
  w.keep = (label, ticket) => {
    w.tickets.set(label, ticket);
    w.newest = label;
  };
  w.wait = (label, promise, signal) =>
    promise.then(
      (ticket) => {
        w.keep(label, ticket);
        w.events.push({ granted: label });
      },
      (error) => {
        const own = error === signal?.reason;
        w.events.push(own
          ? { refused: label, reason: "the signal's own" }
          : { refused: label, reason: "made by the governor", message: error.message });
      },
    );
  w.signal = (label) => {
    if (!w.signals.has(label)) w.signals.set(label, new AbortController());
    return w.signals.get(label);
  };
  return w;
};

const model = (key) => {
  const [providerId, modelId] = key.split("/");
  return { model: { providerId, modelId } };
};
const OPS = {
  look: () => undefined,
  at: (w, after) => {
    w.at = T0 + after;
  },
  tryAdmit: (w, label, run, key) => {
    const ticket = w.governor.tryAdmit(run, key);
    if (ticket === undefined) return "none";
    w.keep(label, ticket);
    return "a ticket";
  },
  admit: (w, label, run, key, signal) => {
    const own = w.signal(signal ?? label).signal;
    w.wait(label, w.governor.admit(run, key, own), own);
    return "a promise";
  },
  abort: (w, label, how) => {
    if (how === "error") w.signal(label).abort(new Error("stopped"));
    else if (how === "text") w.signal(label).abort("a text");
    else w.signal(label).abort();
  },
  publish: (w, label, event) => w.tickets.get(label).publish(event),
  release: (w, label) => w.tickets.get(label).release(),
  releaseNewest: (w) => {
    const label = w.newest;
    w.tickets.get(label).release();
    return label;
  },
  tryAcquire: (w, label, key) => {
    w.keep(label, w.governor.observer().tryAcquire(model(key)));
    return "a ticket";
  },
  acquire: (w, label, key) => {
    w.wait(label, w.governor.observer().acquire(model(key)));
    return "a promise";
  },
  subscribe: (w, label, run, then) => {
    if (!w.listeners.has(label)) {
      let calls = 0;
      w.listeners.set(label, (change) => {
        w.events.push({ change: plain(change), to: label });
        calls += 1;
        if (then === "throws") throw new Error("the listener refuses");
        if (Array.isArray(then) && calls === 1) w.governor.setRunBound(...then);
      });
    }
    w.ends.set(label, w.governor.subscribe(run, w.listeners.get(label)));
  },
  unsubscribe: (w, label) => w.ends.get(label)(),
  setRunBound: (w, run, bound) => w.governor.setRunBound(run, bound),
  clearRunBound: (w, run) => w.governor.clearRunBound(run),
  fire: (w) => {
    const timer = w.timers.findLast((item) => item.stands);
    if (timer === undefined) return "no timer stands";
    timer.stands = false;
    w.events.push({ timer: timer.id, fired: true });
    timer.callback();
  },
  // Two steps with nothing between them, no waiter told meanwhile.
  both: (w, ...steps) => steps.map((step) => answerOf(w, step)),
};
const answerOf = (w, [op, ...args]) => {
  try {
    return OPS[op](w, ...args) ?? null;
  } catch (error) {
    return { threw: error.message };
  }
};

const row = async (kind, name, defaultConcurrency, ...list) => {
  const w = world(defaultConcurrency);
  const steps = [];
  for (const step of list.flatMap((item) => (typeof item[0] === "string" ? [item] : item))) {
    const at = w.at - T0;
    w.events = [];
    const answer = answerOf(w, step);
    await settle();
    const snapshots = Object.fromEntries([KEY, OTHER].map((key) => [key, plain(w.governor.snapshot(key))]));
    steps.push({ op: step[0], args: plain(step.slice(1)), at, answer: plain(answer), events: plain(w.events), snapshots });
  }
  ROWS.push({ kind, name, defaultConcurrency, steps });
};

const DONE = { type: "model_request_completed" };
const retry = (reason, retryAfterMs) => ({ type: "model_retry_scheduled", reason, ...(retryAfterMs === undefined ? {} : { retryAfterMs }) });
const failed = (more) => ({ type: "model_request_failed", retryable: false, ...more });
const T = (label, run = "r1", key = KEY) => ["tryAdmit", label, run, key];
const A = (label, run = "r1", signal = label, key = KEY) => ["admit", label, run, key, signal];
const M = (label, key = KEY) => ["tryAcquire", label, key];
const R = (label) => ["release", label];
const P = (label, event) => ["publish", label, event];
const BAD = (label, after) => P(label, retry("rate_limited", after));
const AT = (after) => ["at", after];
const NEXT = ["releaseNewest"];
const FIRE = ["fire"];
const LOOK = ["look"];
const SUB = (label, run, then) => ["subscribe", label, run, ...(then === undefined ? [] : [then])];
const UN = (label) => ["unsubscribe", label];
const BOUND = (run, to) => ["setRunBound", run, to];
const CLEAR = (run) => ["clearRunBound", run];
const ABORT = (label, how) => ["abort", label, how];
// `count` requests of the main agent, one behind the other, each ended well.
const mains = (count) => Array.from({ length: count }, (_, at) => [M(`g${at}`), P(`g${at}`, DONE)]).flat();

const real = { now: Date.now, setTimeout: globalThis.setTimeout };
const forbidden = () => {
  throw new Error("a real clock or a real timer was asked");
};
Date.now = forbidden;
globalThis.setTimeout = forbidden;

await row("admission", "a try below the cap and at it", 2, T("a"), T("b"), T("c"));
await row("admission", "a release frees a place", 1, T("a"), T("b", "r2"), R("a"), T("b", "r2"));
await row("admission", "an admit below the cap", 2, A("a"));
await row("admission", "an admit at the cap waits for a release", 1, T("a"), A("b", "r2"), R("a"), R("b"));
await row("admission", "a second release and an event behind it", 2, T("a"), R("a"), R("a"), P("a", DONE), BAD("a", 5_000));
await row("admission", "a key that nobody used", 2, LOOK);
await row("admission", "a try while someone waits and the gate is open", 2, T("a"), T("b"), BAD("a", 1_000), A("w", "r2"), R("b"), AT(1_000), T("c", "r3"), FIRE);
await row("admission", "a default of one, throttled at the floor", 1, T("a"), BAD("a"), T("b"));

await row("queue", "two runs take turns", 1, T("x"), A("a1"), A("a2"), A("a3"), A("b1", "r2"), A("b2", "r2"), NEXT, NEXT, NEXT, NEXT, NEXT, NEXT);
await row("queue", "a third run comes late", 1, T("x"), A("a1"), A("a2"), A("b1", "r2"), NEXT, A("c1", "r3"), NEXT, NEXT, NEXT, NEXT);
await row("queue", "a run with an empty queue leaves the turns", 1, T("x"), A("a1"), A("b1", "r2"), A("b2", "r2"), A("c1", "r3"), NEXT, NEXT, NEXT, NEXT, NEXT);
await row("queue", "the end of a main request serves the queue", 1, M("m"), A("a1"), A("b1", "r2"), R("m"), NEXT, NEXT);
await row("queue", "the main agent was granted last", 1, T("x"), A("a1"), A("b1", "r2"), M("m"), R("m"), R("x"), NEXT, NEXT);
await row("queue", "a try was granted last", 2, T("x", "r2"), T("y"), A("a1"), A("b1", "r2"), R("x"), NEXT, NEXT);

await row("main", "passes a full cap and counts as in flight", 1, T("a"), M("m"), T("b"), R("m"), R("a"));
await row("main", "passes a queue, which waits longer for it", 1, T("a"), A("w"), M("m"), R("a"), R("m"));
await row("main", "passes a cooldown", 2, T("a"), BAD("a", 5_000), M("m"), T("b"), R("m"));
await row("main", "its throttle reaches the run that waits", 2, SUB("l", "r1"), T("a", "r2"), T("b", "r2"), A("w"), M("m"), BAD("m"));
await row("main", "its successes raise the cap", 2, SUB("l", "r1"), T("a", "r2"), T("b", "r2"), A("w"), ...[mains(4)]);
await row("main", "acquire, the promise", 1, ["acquire", "m", KEY], ["acquire", "n", KEY], R("m"), R("n"));

for (const [name, event] of [
  ["a request started", { type: "model_request_started" }],
  ["a request completed", DONE],
  ["a retry, rate_limited", retry("rate_limited", 5_000)],
  ["a retry, provider_overloaded", retry("provider_overloaded")],
  ["a retry, offpeak_queued", retry("offpeak_queued")],
  ["a retry, reasoning_signature_repair", retry("reasoning_signature_repair", 5_000)],
  ["a retry, auth_refresh", retry("auth_refresh")],
  ["a retry, network_error", retry("network_error", 5_000)],
  ["a failure that may be retried", { ...failed({ reason: "rate_limited" }), retryable: true }],
  ["a failure, rate_limited", failed({ reason: "rate_limited", retryAfterMs: 5_000 })],
  ["a failure, rate_limited by a quota's code", failed({ reason: "rate_limited", retryAfterMs: 5_000, providerErrorCode: "1308" })],
  ["a failure, auth_failed", failed({ reason: "auth_failed" })],
  ["a failure, server_error", failed({ reason: "server_error" })],
  ["an event of another type", { type: "model_stream_progress" }],
]) {
  await row("events", name, 4, T("g"), P("g", DONE), T("h"), P("h", DONE), T("t"), P("t", event), P("t", DONE));
}

await row("cooldown", "nobody waits: no timer", 2, T("a"), BAD("a", 5_000));
await row("cooldown", "one waits: a timer to its end", 2, T("a"), BAD("a", 5_000), A("w"), AT(5_000), FIRE);
await row("cooldown", "the timer fires too early", 2, T("a"), BAD("a", 5_000), A("w"), AT(4_000), FIRE, AT(5_000), FIRE);
await row("cooldown", "a second waiter sets the timer anew", 2, T("a"), BAD("a", 5_000), A("w"), AT(1_000), A("v", "r2"), AT(5_000), FIRE, NEXT);
await row("cooldown", "a later retry-after of an old epoch", 4, T("a"), T("b"), BAD("a", 5_000), A("w"), AT(1_000), BAD("b", 9_000));
await row("cooldown", "an earlier retry-after of an old epoch", 4, T("a"), T("b"), BAD("a", 5_000), A("w"), AT(1_000), BAD("b", 1_000));
await row("cooldown", "a throttle without a retry-after", 2, T("a"), T("b"), A("w", "r2"), BAD("a"));
await row("cooldown", "it ends and a release comes before the timer", 2, T("a"), T("b"), BAD("a", 5_000), A("w"), AT(6_000), R("b"));
await row("cooldown", "an idle reset drops one that still runs", 2, T("a"), BAD("a", 600_000), A("w"), AT(IDLE), A("v", "r2"));
for (const after of [0, -5, 1500.75, Infinity, Number.NaN]) {
  await row("cooldown", `a retry-after of ${after}`, 4, T("a"), BAD("a", after), A("w"), AT(1_501), T("b"), FIRE);
}

await row("cancel", "before the admit, by an error", 2, ABORT("s", "error"), A("w", "r1", "s"));
await row("cancel", "before the admit, by a text", 2, ABORT("s", "text"), A("w", "r1", "s"));
await row("cancel", "while it waits, by an error", 1, T("a"), A("w", "r2", "s"), ABORT("s", "error"), R("a"));
await row("cancel", "while it waits, by a text", 1, T("a"), A("w", "r2", "s"), ABORT("s", "text"), R("a"));
await row("cancel", "while it waits, without a reason", 1, T("a"), A("w", "r2", "s"), ABORT("s"), R("a"));
await row("cancel", "one of two in a cooldown", 2, T("a"), BAD("a", 5_000), A("w", "r1", "s"), A("v", "r2"), AT(1_000), ABORT("s", "error"));
await row("cancel", "the last one in a cooldown", 2, T("a"), BAD("a", 5_000), A("w", "r1", "s"), ABORT("s", "error"));
await row("cancel", "behind the grant", 1, A("w", "r1", "s"), ABORT("s", "error"), R("w"));
await row("cancel", "a cancel, then a release, at once", 1, T("a"), A("w", "r2", "s"), ["both", ABORT("s", "error"), R("a")], T("b"));
await row("cancel", "a release, then a cancel, at once", 1, T("a"), A("w", "r2", "s"), ["both", R("a"), ABORT("s", "error")], T("b"), R("w"));

await row("changes", "a throttle of a run's only request reaches it", 4, SUB("l", "r1"), T("a"), BAD("a"));
await row("changes", "a run with no request on the key", 4, SUB("l", "r1"), T("a"), R("a"), T("b", "r2"), BAD("b"));
await row("changes", "a run that waits", 2, SUB("l", "r1"), T("a", "r2"), T("b", "r2"), A("w"), BAD("a"));
await row("changes", "a run on another key", 4, SUB("l", "r1"), T("a", "r1", OTHER), T("b", "r2"), BAD("b"));
await row("changes", "two listeners of one run", 4, SUB("l", "r1"), SUB("k", "r1"), T("a"), BAD("a"));
await row("changes", "one listener subscribed twice", 4, SUB("l", "r1"), SUB("l", "r1"), T("a"), BAD("a"));
await row("changes", "an unsubscribe", 4, SUB("l", "r1"), UN("l"), T("a"), BAD("a"));
await row("changes", "an old unsubscribe called again", 4, SUB("l", "r1"), UN("l"), SUB("k", "r1"), UN("l"), T("a"), BAD("a"));
await row("changes", "a recovery", 2, SUB("l", "r1"), T("a"), T("b"), A("w"), mains(4));
await row("changes", "a listener that throws", 4, SUB("l", "r1", "throws"), SUB("k", "r2"), T("a"), T("b", "r2"), BAD("a"), R("a"), P("b", DONE), SUB("j", "r1"), T("c", "r2"), BAD("c"));
await row("changes", "a listener that sets a bound", 4, SUB("l", "r1", ["r1", 20]), SUB("k", "r1"), T("a"), BOUND("r1", 16));
await row("changes", "an idle reset", 2, SUB("l", "r1"), T("a"), BAD("a", 600_000), A("w"), AT(IDLE), A("v"));

await row("bound", "before the first use", 4, SUB("l", "r1"), BOUND("r1", 16), T("a"));
await row("bound", "behind the first use, nothing in flight", 4, SUB("l", "r1"), T("a"), R("a"), BOUND("r1", 16));
await row("bound", "above the cap, below twice the default", 4, SUB("l", "r1"), T("a"), BOUND("r1", 6));
await row("bound", "below the cap", 4, SUB("l", "r1"), T("a"), BOUND("r1", 2));
await row("bound", "two runs, the largest counts", 4, SUB("l", "r1"), SUB("k", "r2"), T("a"), T("b", "r2"), BOUND("r1", 16), BOUND("r2", 12), BOUND("r2", 20));
await row("bound", "the largest is cleared", 4, SUB("l", "r1"), SUB("k", "r2"), T("a"), T("b", "r2"), R("a"), R("b"), BOUND("r1", 16), BOUND("r2", 12), CLEAR("r1"), CLEAR("r2"));
await row("bound", "cleared before the first use", 4, BOUND("r1", 16), CLEAR("r1"), T("a"));
await row("bound", "a cleared run comes back", 4, SUB("l", "r1"), T("a"), BOUND("r1", 16), CLEAR("r1"), BOUND("r1", 12), T("b"));
await row("bound", "within five minutes of a throttle and behind them", 4, SUB("l", "r1"), T("a"), T("b"), BAD("a"), BOUND("r1", 16), AT(IDLE), BOUND("r1", 16));
await row("bound", "raised while three wait: nobody is woken", 1, T("x"), A("w1"), A("w2"), A("w3", "r2"), BOUND("r1", 4), R("x"));
for (const to of [10.5, Infinity, -Infinity, Number.NaN]) {
  await row("bound", `a bound of ${to}`, 4, SUB("l", "r1"), T("a"), BOUND("r1", to), T("b"), CLEAR("r1"));
}
await row("bound", "NaN first, then 40", 4, T("a"), T("b", "r2"), BOUND("r1", Number.NaN), BOUND("r2", 40), CLEAR("r1"));
await row("bound", "40 first, then NaN", 4, T("a"), T("b", "r2"), BOUND("r1", 40), BOUND("r2", Number.NaN), CLEAR("r1"));

await row("keys", "a throttle of one leaves the other", 4, T("a"), T("b", "r1", OTHER), BAD("a"), P("b", DONE));
await row("keys", "a bound moves each key that the run used", 4, SUB("k", "r2"), T("a"), T("b", "r1", OTHER), T("c", "r2", OTHER), BOUND("r1", 16));
await row("keys", "a cooldown of one leaves the other", 2, T("a"), BAD("a", 5_000), T("c"), T("b", "r1", OTHER));

// The one governor of the process, a state of the module, stands last. It takes no argument; its
// default comes from the machine, so nothing of it is recorded but that it is one.
const one = getWorkflowConcurrencyGovernor();
ROWS.push({
  kind: "process",
  name: "two calls, one governor",
  arguments: getWorkflowConcurrencyGovernor.length,
  same: one === getWorkflowConcurrencyGovernor(),
  sameAsAFreshOne: one === createWorkflowConcurrencyGovernor({ defaultConcurrency: 4 }),
  oneObserver: one.observer() === one.observer(),
  unusedKey: plain(one.snapshot(KEY)),
});

Date.now = real.now;
globalThis.setTimeout = real.setTimeout;

const names = new Set(ROWS.map((item) => `${item.kind}/${item.name}`));
if (names.size !== ROWS.length) throw new Error("two rows have one name");
// The doubles hold: the plain cooldown set one timer of 5000 in the double, and it granted.
const held = ROWS.find((item) => item.name === "one waits: a timer to its end").steps;
if (JSON.stringify(held[2].events) !== '[{"timer":1,"set":5000}]') throw new Error("the timer's double was not reached");
if (!held[4].events.some((event) => event.granted === "w")) throw new Error("the timer granted nobody");

const kinds = [...new Set(ROWS.map((item) => item.kind))];
const count = (kind) => ROWS.filter((item) => item.kind === kind).length;
const mode = process.argv.at(-1);
if (mode === "small") {
  for (const kind of kinds) {
    const first = ROWS.find((item) => item.kind === kind);
    const last = first.steps?.at(-1);
    console.log(kind, count(kind), "|", first.name, "| events", last?.events.length, "cap", last?.snapshots[KEY]?.cap, "in flight", last?.snapshots[KEY]?.inFlight);
  }
} else if (mode === "record") {
  const head = { kind: "head", rows: Object.fromEntries(kinds.map((kind) => [kind, count(kind)])) };
  const text = [head, ...ROWS].map((item) => `${JSON.stringify(item)}\n`).join("");
  if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a byte outside ASCII");
  if (/media|home/i.test(text)) throw new Error("a fact of the machine");
  if (existsSync(OUT)) throw new Error("the record stands already");
  writeFileSync(OUT, text);
}
console.log(mode, "rows", ROWS.length, "steps", ROWS.reduce((sum, item) => sum + (item.steps?.length ?? 0), 0));
