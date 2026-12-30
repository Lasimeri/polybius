// Rows of the original for git/providers/gitCommandProvider.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/command_provider_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/command_provider_probe.mjs record
//
// NO PROGRAM IS STARTED: doubles stand in the place of node:child_process, of the environment
// provider's module, of ../config.js (with its real two constants), and, while a case runs, of the
// timers and of Date.now. Every path, name and value is invented. The script stops before its cases
// when a double was not taken, and behind the first case when spawn or the timer noted nothing.
//
// NOT RECORDED: what node itself does at a failed start (the double emits or throws what the case
// says), what a timer does with a time it cannot hold, and the branch of win32 (lines 50 to 64).
//
// `log` holds every call in its order, each with the time of the invented clock in front. In a row
// "@undefined" stands for an undefined value; a text above 200 units is told by its length.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { EventEmitter } from "node:events";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./command_provider_probe.out", import.meta.url));
const taken = existsSync(out);
const mode = process.argv[2];

const ROOT = "file:///path/to/polybius-dev";
const BELOW = "packages/services/src/git";
const DIRECTORY = `${ROOT}/ref/ZCodium-build/${BELOW}`;
const FILE = "/gitCommandProvider.ts";
const { DEFAULT_GIT_COMMAND_TIMEOUT_MS, DEFAULT_GIT_OUTPUT_BYTES } = await import(`${DIRECTORY}/config.ts`);
const sourceOf = (directory) => readFileSync(new URL(`${directory}/providers${FILE}`), "utf8");
const sameSource = sourceOf(DIRECTORY) === sourceOf(`${ROOT}/Source_Examples/ZCodium/${BELOW}`);

const doubles = new Set();
const world = {};
globalThis.commandProviderDoubles = {
  DEFAULT_GIT_COMMAND_TIMEOUT_MS,
  DEFAULT_GIT_OUTPUT_BYTES,
  spawn: (...given) => world.spawn(...given),
  createGitEnvironmentProvider: (...given) => world.defaultProvider(...given),
};
const names = {
  "node:child_process": "spawn",
  "../config.js": "DEFAULT_GIT_COMMAND_TIMEOUT_MS, DEFAULT_GIT_OUTPUT_BYTES",
  "./gitEnvironmentProvider.js": "createGitEnvironmentProvider",
};
registerHooks({
  resolve: (specifier, context, next) => {
    if (!names[specifier] || !context.parentURL?.endsWith(FILE)) return next(specifier, context);
    doubles.add(specifier);
    const source = `export const { ${names[specifier]} } = globalThis.commandProviderDoubles;`;
    return { url: `data:text/javascript,${encodeURIComponent(source)}`, format: "module", shortCircuit: true };
  },
});
const { createGitCommandProvider } = await import(`${DIRECTORY}/providers${FILE}`);
if (doubles.size !== 3) throw new Error("a double was not taken");

const turn = () => new Promise((done) => setImmediate(done));
const PROGRAM = "/invented/program";
const CWD = "/invented/tree";

const told = (value) => {
  if (value === undefined) return "@undefined";
  if (typeof value === "string" && value.length > 200) return { units: value.length };
  return value;
};
const tell = (object) => Object.fromEntries(Object.entries(object).map(([name, value]) => [name, told(value)]));
const untold = (object) =>
  Object.fromEntries(Object.entries(object).map(([name, value]) => [name, value === "@undefined" ? undefined : value]));

// Plays one case: the calls it begins with, then its steps. A step acts on the child started last.
async function play({ command = {}, options = {}, program = PROGRAM, base = { BASE: "1" }, refuses, noProvider, steps }) {
  const log = [];
  const answers = [];
  const alarms = [];
  let now = 0;
  let child;
  const note = (...what) => log.push([now, ...what]);

  const provider = {
    resolveGitBinary: async () => {
      note("program asked");
      if (program === "@fails") throw new Error("invented: no answer");
      return program;
    },
    createCommandEnv: () => {
      note("environment asked");
      return { ...base };
    },
  };
  world.defaultProvider = (...given) => {
    note("default provider made", given.length);
    return provider;
  };
  world.spawn = (file, args, { env, ...rest }) => {
    note("spawn", { file, args, options: rest, env: tell(env) });
    if (refuses) throw new Error(refuses);
    const stream = (name) => Object.assign(new EventEmitter(), { destroy: () => note("destroy", name) });
    child = Object.assign(new EventEmitter(), {
      pid: 4242,
      stdout: stream("stdout"),
      stderr: stream("stderr"),
      kill: (...given) => {
        note("kill", ...given);
        return true;
      },
      unref: () => note("unref"),
    });
    return child;
  };

  const real = { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout, now: Date.now };
  globalThis.setTimeout = (work, ms) => {
    const number = alarms.length;
    note("timer", number, ms);
    alarms.push({ at: now + ms, work, live: true });
    return number;
  };
  globalThis.clearTimeout = (number) => {
    note("timer cleared", number);
    if (alarms[number]) alarms[number].live = false;
  };
  Date.now = () => 1_000_000 + now;

  const advance = async (to) => {
    for (;;) {
      const due = alarms.filter((alarm) => alarm.live && alarm.at <= to).sort((a, b) => a.at - b.at)[0];
      if (!due) break;
      due.live = false;
      now = Math.max(now, due.at);
      due.work();
      await turn();
    }
    now = to;
  };

  try {
    const made = createGitCommandProvider(noProvider ? undefined : { environmentProvider: provider, platform: "linux", ...options });
    const run = () => {
      const answer = { settled: null };
      answers.push(answer);
      const { env, ...rest } = command;
      const asked = { cwd: CWD, args: ["word"], ...rest, ...(env ? { env: untold(env) } : {}) };
      made.run(asked).then(
        (result) => {
          note("answered");
          Object.assign(answer, { settled: now, result: tell(result) });
        },
        (error) => {
          note("rejected");
          Object.assign(answer, { settled: now, rejected: error.message });
        },
      );
    };
    run();
    await turn();
    for (const [what, given, more] of steps) {
      if (what === "at") await advance(given);
      else if (what === "stdout" || what === "stderr") child[what].emit("data", Buffer.from(given, "utf8"));
      else if (what === "stdout hex") child.stdout.emit("data", Buffer.from(given, "hex"));
      else if (what === "stderr hex") child.stderr.emit("data", Buffer.from(given, "hex"));
      else if (what === "stdout letters") child.stdout.emit("data", Buffer.alloc(given, "a"));
      else if (what === "close") child.emit("close", given, more);
      else if (what === "error") child.emit("error", new Error(given));
      else if (what === "error value") child.emit("error", given);
      else if (what === "run") run();
      else if (what === "resolve") note("resolved", await made.resolveGitBinary());
      else throw new Error(`no such step: ${what}`);
      await turn();
    }
  } finally {
    globalThis.setTimeout = real.setTimeout;
    globalThis.clearTimeout = real.clearTimeout;
    Date.now = real.now;
  }
  const listeners = child && {
    data: child.stdout.listenerCount("data") + child.stderr.listenerCount("data"),
    error: child.listenerCount("error"),
    close: child.listenerCount("close"),
  };
  return { log, answers, ...(listeners ? { listeners } : {}) };
}

const TERM = "SIGTERM";
const KILL = "SIGKILL";
const small = { maxOutputBytes: 4 };
const quick = { command: { timeoutMs: 100 }, options: { timeoutKillGraceMs: 10, timeoutForceKillGraceMs: 20 } };
const cases = [
  // How it ends by itself, and the defaults.
  ["end", "clean", { steps: [["stdout", "one "], ["stderr", "note"], ["stdout", "two"], ["at", 50], ["close", 0, null]] }],
  ["end", "code 1", { steps: [["stderr", "invented fault"], ["at", 5], ["close", 1, null]] }],
  ["end", "a signal of another", { steps: [["at", 5], ["close", null, TERM]] }],
  ["end", "still running", { steps: [["stdout", "one"], ["at", 14999]] }],
  ["end", "a piece behind the end", { steps: [["stdout", "one"], ["close", 0, null], ["stdout", "two"], ["at", 60000]] }],
  ["end", "arguments as given", { command: { args: ["--option=value", "--", "a b", "", "-x"] }, steps: [["close", 0, null]] }],
  ["end", "no provider given", { noProvider: true, steps: [["close", 0, null]] }],
  ["end", "two runs and a question", { steps: [["close", 0, null], ["run"], ["close", 0, null], ["resolve"]] }],
  // The limit of time.
  ["time", "ends at the first signal", { steps: [["at", 15000], ["at", 15100], ["close", null, TERM], ["at", 60000]] }],
  ["time", "ends at the second signal", { steps: [["at", 16999], ["at", 17100], ["close", null, KILL], ["at", 60000]] }],
  ["time", "given up", { steps: [["at", 18999], ["at", 19000], ["at", 60000]] }],
  ["time", "closes behind the giving up", { steps: [["at", 19000], ["close", 0, null]] }],
  ["time", "own times, given up", { ...quick, steps: [["at", 99], ["at", 109], ["at", 129], ["at", 130]] }],
  ["time", "own times, code 0 in the grace", { ...quick, steps: [["at", 105], ["close", 0, null], ["at", 500]] }],
  ["time", "output in the grace", { ...quick, steps: [["stdout", "a"], ["at", 100], ["stdout", "b"], ["at", 110], ["stderr", "c"], ["close", null, KILL]] }],
  ["time", "a limit of 0", { command: { timeoutMs: 0 }, steps: [["at", 0], ["close", null, TERM]] }],
  // The limit of output.
  ["output", "just at the limit", { command: small, steps: [["stdout", "ab"], ["stdout", "cd"], ["close", 0, null]] }],
  ["output", "each stream its own", { command: small, steps: [["stdout", "abcd"], ["stderr", "efgh"], ["close", 0, null]] }],
  ["output", "a piece crosses", { command: small, steps: [["stdout", "abc"], ["stdout", "de"], ["stdout", "f"], ["stderr", "g"], ["at", 5], ["close", null, TERM]] }],
  ["output", "an error piece crosses", { command: small, steps: [["stdout", "a"], ["stderr", "bcdef"], ["stdout", "g"], ["close", null, TERM]] }],
  ["output", "crosses and ends with code 0", { command: small, steps: [["stdout", "abcde"], ["close", 0, null]] }],
  ["output", "bytes and not letters", { command: small, steps: [["stdout hex", "c3a9c3a9"], ["stdout hex", "61"], ["close", null, TERM]] }],
  ["output", "a limit of 0", { command: { maxOutputBytes: 0 }, steps: [["stdout", ""], ["stdout", "a"], ["close", null, TERM]] }],
  ["output", "the default, just at it", { steps: [["stdout letters", 524288], ["close", 0, null]] }],
  ["output", "the default, one above", { steps: [["stdout letters", 524288], ["stdout letters", 1], ["close", null, TERM]] }],
  ["output", "crosses, then the limit of time", { ...quick, command: { ...small, timeoutMs: 100 }, steps: [["stdout", "abcde"], ["at", 99], ["at", 109], ["at", 129], ["at", 130]] }],
  // The decoding, piece by piece.
  ["text", "a letter in one piece", { steps: [["stdout hex", "c3a9"], ["close", 0, null]] }],
  ["text", "a letter over two pieces", { steps: [["stdout hex", "61c3"], ["stdout hex", "a962"], ["close", 0, null]] }],
  ["text", "a letter over two error pieces", { steps: [["stderr hex", "e282"], ["stderr hex", "ac"], ["close", 1, null]] }],
  ["text", "a byte that is no text", { steps: [["stdout hex", "61ff62"], ["close", 0, null]] }],
  // The environment.
  ["environment", "laid over", { base: { KEPT: "1", CHANGED: "2", GONE: "3" }, command: { env: { CHANGED: "4", ADDED: "5", GONE: "@undefined", EMPTY: "" } }, steps: [["close", 0, null]] }],
  ["environment", "an empty one", { base: { KEPT: "1" }, command: { env: {} }, steps: [["close", 0, null]] }],
  // A start that fails, as the double gives it.
  ["start", "an error event", { steps: [["error", "spawn /invented/program ENOENT"], ["at", 60000]] }],
  ["start", "an error behind output", { steps: [["stdout", "kept"], ["stderr", "replaced"], ["error", "invented"]] }],
  ["start", "an error, then the close", { steps: [["error", "invented"], ["close", 1, null]] }],
  ["start", "an error behind the limit of time", { ...quick, steps: [["at", 100], ["error", "invented"], ["at", 500]] }],
  ["start", "a value that is no error", { steps: [["error value", "invented text"]] }],
  ["start", "spawn throws", { refuses: "invented: refused", steps: [["at", 60000]] }],
  // No program.
  ["program", "none", { program: null, steps: [] }],
  ["program", "an empty name", { program: "", steps: [] }],
  ["program", "the provider fails", { program: "@fails", steps: [] }],
];

const shown = ["clean", "given up", "a piece crosses", "a letter over two pieces", "laid over", "an error event", "none"];
const chosen = mode === "small" ? cases.filter(([, name]) => shown.includes(name)) : cases;
const rows = [
  {
    kind: "meta",
    node: process.version,
    same_source: sameSource,
    default_time_ms: DEFAULT_GIT_COMMAND_TIMEOUT_MS,
    default_output_bytes: DEFAULT_GIT_OUTPUT_BYTES,
  },
];
for (const [kind, name, given] of chosen) {
  const played = await play(given);
  if (rows.length === 1 && !["spawn", "timer"].every((what) => played.log.some((entry) => entry[1] === what))) {
    throw new Error("a double noted nothing");
  }
  rows.push({ kind, name, given, ...played });
}

const ascii = (text) => text.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map((row) => ascii(JSON.stringify(row)));
const values = Object.values(process.env).filter((value) => value.length > 5);
const foreign = lines.filter((line) => /media|home/i.test(line) || values.some((value) => line.includes(value))).length;
const open = rows.filter((row) => row.answers?.some((answer) => answer.settled === null)).map((row) => row.name);
const sound = foreign === 0 && sameSource;
const written = mode === "record" && !taken && sound;
if (written) writeFileSync(out, `${lines.join("\n")}\n`);
console.log(JSON.stringify({ mode, rows: rows.length, foreign, same_source: sameSource, open, written }));
if (mode === "small") for (const { name, log, answers } of rows.slice(1)) console.log(ascii(JSON.stringify({ name, log, answers })));
