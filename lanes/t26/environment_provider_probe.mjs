// Rows of the original for git/providers/gitEnvironmentProvider.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/environment_provider_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/environment_provider_probe.mjs record
//
// NO PROGRAM IS STARTED: doubles stand in the place of node:child_process and of the two functions
// of ../config.js, and of the timer while a case runs. The candidates and the environment are
// tokens. The script stops before its cases when a double was not taken, and after the first case
// when the double of spawn did not note its call.
import { existsSync, writeFileSync } from "node:fs";
import { EventEmitter } from "node:events";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./environment_provider_probe.out", import.meta.url));
const taken = existsSync(out);
const mode = process.argv[2];

const DIRECTORY = "file:///path/to/polybius-dev/ref/ZCodium-build/packages/services/src/git";
const FILE = "/gitEnvironmentProvider.ts";
const { DEFAULT_GIT_DISCOVERY_TIMEOUT_MS } = await import(`${DIRECTORY}/config.ts`);

const doubles = new Set();
const world = {};
globalThis.environmentProviderDoubles = {
  DEFAULT_GIT_DISCOVERY_TIMEOUT_MS,
  spawn: (...given) => world.spawn(...given),
  getGitBinaryCandidates: () => world.candidates(),
  getGitCommandEnv: () => world.environment(),
};
const names = {
  "node:child_process": "spawn",
  "../config.js": "DEFAULT_GIT_DISCOVERY_TIMEOUT_MS, getGitBinaryCandidates, getGitCommandEnv",
};
registerHooks({
  resolve: (specifier, context, next) => {
    if (!names[specifier] || !context.parentURL?.endsWith(FILE)) return next(specifier, context);
    doubles.add(specifier);
    const source = `export const { ${names[specifier]} } = globalThis.environmentProviderDoubles;`;
    return { url: `data:text/javascript,${encodeURIComponent(source)}`, format: "module", shortCircuit: true };
  },
});
const { createGitEnvironmentProvider } = await import(`${DIRECTORY}/providers${FILE}`);
if (doubles.size !== 2) throw new Error("a double was not taken");

const turn = () => new Promise((done) => setImmediate(done));

// One provider, played step by step. A step acts on the child that was started last, or on the one
// whose number it names; `call` asks for the program once more.
async function play(candidates, steps, refuses = []) {
  const seen = { starts: [], timers: [], cleared: 0, kills: [], environments: 0, lists: 0, answers: [] };
  const children = [];
  const alarms = [];
  let step = 0;
  let last;
  world.candidates = () => {
    seen.lists += 1;
    return candidates;
  };
  world.environment = () => {
    seen.environments += 1;
    last = { TOKEN: `environment ${seen.environments}` };
    return last;
  };
  world.spawn = (program, args, { env, ...options }) => {
    seen.starts.push({ step, program, args, options, environment: env.TOKEN });
    if (refuses.includes(program)) throw new Error("invented: refused");
    const number = children.length;
    const child = Object.assign(new EventEmitter(), { kill: (...given) => seen.kills.push([number, ...given]) });
    children.push(child);
    return child;
  };
  const real = { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout };
  globalThis.setTimeout = (work, ms) => {
    seen.timers.push(ms);
    alarms.push(work);
    return alarms.length;
  };
  globalThis.clearTimeout = () => (seen.cleared += 1);
  try {
    const provider = createGitEnvironmentProvider();
    const call = () => {
      const answer = { asked: step, settled: null };
      seen.answers.push(answer);
      provider.resolveGitBinary().then(
        (program) => Object.assign(answer, { settled: step, program }),
        () => Object.assign(answer, { settled: step, failed: true }),
      );
    };
    call();
    await turn();
    for (const [what, given, number = children.length - 1] of steps) {
      step += 1;
      if (what === "call") call();
      else if (what === "status") children[number].emit("close", given, null);
      else if (what === "signal") children[number].emit("close", null, given);
      else if (what === "error") children[number].emit("error", new Error("invented"));
      else if (what === "limit") alarms[number]();
      else throw new Error(`no such step: ${what}`);
      await turn();
    }
  } finally {
    globalThis.setTimeout = real.setTimeout;
    globalThis.clearTimeout = real.clearTimeout;
  }
  return seen;
}

const A = "candidate-a";
const B = "candidate-b";
const C = "candidate-c";
const cases = [
  ["the first is good", [A, B], [["status", 0]]],
  ["the second is good", [A, B], [["status", 1], ["status", 0]]],
  ["the third is good", [A, B, C], [["status", 1], ["status", 127], ["status", 0]]],
  ["none is good", [A, B], [["status", 1], ["status", 2]]],
  ["no candidate", [], []],
  ["the first does not start", [A, B], [["error"], ["status", 0]]],
  ["none starts", [A, B], [["error"], ["error"]]],
  ["a signal ends the first", [A, B], [["signal", "SIGKILL"], ["status", 0]]],
  ["the first runs into the limit", [A, B], [["limit"], ["status", 0]]],
  ["the first is good behind the limit", [A, B], [["limit"], ["status", 0, 0], ["status", 0, 1]]],
  ["all run into the limit", [A, B], [["limit"], ["limit"]]],
  ["two callers at once", [A, B], [["call"], ["status", 1], ["call"], ["status", 0]]],
  ["a call behind the answer", [A, B], [["status", 0], ["call"]]],
  ["a call behind none found", [A], [["status", 1], ["call"], ["call"]]],
];

const rows = [{ kind: "meta", node: process.version, limit: DEFAULT_GIT_DISCOVERY_TIMEOUT_MS }];
for (const [name, candidates, steps] of mode === "small" ? cases.slice(0, 1) : cases) {
  const seen = await play(candidates, steps);
  if (rows.length === 1 && seen.starts.length !== 1) throw new Error("the double noted no start");
  rows.push({ kind: "search", name, candidates, steps, ...seen });
}
if (mode !== "small") {
  // A start that throws at once: the original keeps the failure for good.
  rows.push({ kind: "difference", name: "a start that throws", candidates: [A, B], refuses: [A], ...(await play([A, B], [["call"]], [A])) });
}
// The environment is asked anew at every call.
let asked = 0;
world.environment = () => ({ TOKEN: `environment ${(asked += 1)}` });
const provider = createGitEnvironmentProvider();
rows.push({ kind: "environment", answers: [provider.createCommandEnv(), provider.createCommandEnv()], asked });

const lines = rows.map((row) => JSON.stringify(row));
const values = Object.values(process.env).filter((value) => value.length > 5);
const foreign = lines.filter((line) => /media|home/i.test(line) || values.some((value) => line.includes(value))).length;
const wide = lines.filter((line) => /[^\x20-\x7e]/.test(line)).length;
const sound = foreign === 0 && wide === 0;
if (mode === "record" && !taken && sound) writeFileSync(out, `${lines.join("\n")}\n`);
const written = mode === "record" && !taken && sound;
console.log(JSON.stringify({ mode, rows: rows.length, foreign, wide, written, ...(mode === "small" ? { first: rows[1] } : {}) }));
