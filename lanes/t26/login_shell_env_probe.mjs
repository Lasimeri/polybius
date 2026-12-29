// Rows of the original for runtime-tools/runtimeLoginShellEnvCapture.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/login_shell_env_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/login_shell_env_probe.mjs record
//
// NO SHELL AND NO PROGRAM IS STARTED: doubles stand in the place of node:child_process and of the
// one call of node:fs, and of process.kill and the timer while a case runs. The script stops before
// its first case when a double was not taken. Every environment is invented and handed in; the
// summary counts the lines that hold a value of the environment of this process.
import { existsSync, writeFileSync } from "node:fs";
import { EventEmitter } from "node:events";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./login_shell_env_probe.out", import.meta.url));
const taken = existsSync(out);
const mode = process.argv[2];

const FILE = "/runtimeLoginShellEnvCapture.ts";
const doubles = new Set();
const world = {};
globalThis.loginShellDoubles = {
  accessSync: (path, how) => world.accessSync(path, how),
  execFileSync: (...given) => world.execFileSync(...given),
  spawn: (...given) => world.spawn(...given),
};
const source = {
  "node:child_process": "export const { execFileSync, spawn } = globalThis.loginShellDoubles;",
  "node:fs": "export const { accessSync } = globalThis.loginShellDoubles; export const constants = { X_OK: 1 };",
};
registerHooks({
  resolve: (specifier, context, next) => {
    if (!source[specifier] || !context.parentURL?.replace(/\?.*$/, "").endsWith(FILE)) return next(specifier, context);
    doubles.add(specifier);
    return { url: `data:text/javascript,${encodeURIComponent(source[specifier])}`, format: "module", shortCircuit: true };
  },
  load: (url, context, next) => next(url.includes(`${FILE}?`) ? url.replace(/\?.*$/, "") : url, context),
});
const SERVICES = "file:///path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
let loads = 0;
const realPlatform = process.platform;
const setPlatform = (value) => Object.defineProperty(process, "platform", { value });
const load = async (platform = "linux") => {
  setPlatform(platform);
  try {
    return await import(`${SERVICES}/runtime-tools${FILE}?load=${(loads += 1)}`);
  } finally {
    setPlatform(realPlatform);
  }
};

const rows = [{ kind: "meta", node: process.version }];
const turn = () => new Promise((done) => setImmediate(done));
const entries = (answer) => (answer ? Object.entries(answer) : answer);
const START = "__ZCODE_LOGIN_ENV_START__\0";
const END = "__ZCODE_LOGIN_ENV_END__\0";
const LIMIT = 2 * 1024 * 1024;
const access = (present, asked) => (path) => {
  asked.push(path);
  if (!present.includes(path)) throw new Error("invented: not there");
};

// One call of captureLoginShellEnvSnapshot, played step by step.
async function play(options, steps, present = []) {
  const seen = { asked: [], start: null, kills: [], timer: null, cleared: false };
  const child = Object.assign(new EventEmitter(), {
    pid: 4242,
    stdout: Object.assign(new EventEmitter(), { destroy: () => seen.kills.push("destroy-out") }),
    stderr: Object.assign(new EventEmitter(), { destroy: () => seen.kills.push("destroy-err") }),
    kill: (signal) => seen.kills.push(["child", signal]),
  });
  world.accessSync = access(present, seen.asked);
  world.spawn = (program, args, given) => {
    seen.start = { program, args, options: given };
    return child;
  };
  const module = await load();
  const real = { kill: process.kill, setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout };
  let groupIsGone = false;
  let fire;
  process.kill = (pid, signal) => {
    seen.kills.push(["process", pid, signal]);
    if (groupIsGone) throw new Error("invented: no such process");
  };
  globalThis.setTimeout = (work, ms) => {
    seen.timer = ms;
    fire = work;
    return { invented: true };
  };
  globalThis.clearTimeout = () => (seen.cleared = true);
  let answer;
  let settledAfter = null;
  setPlatform("linux");
  try {
    let step = 0;
    module.captureLoginShellEnvSnapshot(options).then((value) => {
      answer = entries(value);
      settledAfter = step;
    });
    await turn();
    for (const [what, ...given] of steps) {
      step += 1;
      if (what === "out" || what === "err") child[`std${what}`].emit("data", Buffer.from(given[0]));
      else if (what === "hex") child.stdout.emit("data", Buffer.from(given[0], "hex"));
      else if (what === "fill") child[`std${given[0]}`].emit("data", Buffer.alloc(given[1], "x"));
      else if (what === "close") child.emit("close", ...given);
      else if (what === "error") child.emit("error", Object.assign(new Error("invented"), { code: given[0] }));
      else if (what === "deadline") fire();
      else if (what === "group-is-gone") groupIsGone = true;
      else throw new Error(`no such step: ${what}`);
      await turn();
    }
  } finally {
    setPlatform(realPlatform);
    process.kill = real.kill;
    globalThis.setTimeout = real.setTimeout;
    globalThis.clearTimeout = real.clearTimeout;
  }
  return { ...seen, settled: settledAfter !== null, settledAfter, answer };
}

// The bootstrap path.
const linux = await load();
const darwin = await load("darwin");
if (doubles.size !== 2) throw new Error("a double was not taken");
for (const current of [null, "", "/invented/bin", "/usr/bin:/invented/bin:/usr/bin", "::/invented/a::/invented/b:", "/bin:/sbin"]) {
  const given = current ?? undefined;
  rows.push({ kind: "bootstrap", current, linux: linux.buildShellBootstrapPath(given), darwin: darwin.buildShellBootstrapPath(given) });
}

// What is started, and with what.
const good = `${START}INVENTED_ONE=1\0${END}`;
const done = [["out", good], ["close", 0, null]];
for (const shellPath of ["/invented/zsh", "/invented/bash", "/invented/sh", "/invented/fish", "/invented/bash5", "/invented/zsh/", "zsh", "/invented/my zsh"]) {
  const baseEnv = { INVENTED_KEY: "invented value", TERM: "invented-term", CI: "0", PATH: "/invented/bin:/bin" };
  const { start, timer, cleared, answer, asked } = await play({ baseEnv, platform: "linux", shellPath }, done);
  rows.push({ kind: "start", shellPath, baseEnv, start, timer, cleared, asked, answer });
}
for (const [name, options] of [
  ["no-path", { baseEnv: { INVENTED_KEY: "v" }, platform: "linux", shellPath: "/invented/sh" }],
  ["own-limit", { baseEnv: {}, platform: "linux", shellPath: "/invented/sh", timeoutMs: 25 }],
  ["win32", { baseEnv: {}, platform: "win32", shellPath: "/invented/sh" }],
  ["vitest", { baseEnv: { VITEST: "true" }, platform: "linux", shellPath: "/invented/sh" }],
  ["vitest-empty", { baseEnv: { VITEST: "" }, platform: "linux", shellPath: "/invented/sh" }],
  ["shell-null", { baseEnv: {}, platform: "linux", shellPath: null }],
  ["shell-empty", { baseEnv: {}, platform: "linux", shellPath: "" }],
]) {
  const { start, timer, answer } = await play(options, name.startsWith("vitest-") || !["win32", "vitest", "shell-null", "shell-empty"].includes(name) ? done : []);
  rows.push({ kind: "options", case: name, options, start, timer, answer });
}

// Which shell is taken.
for (const [SHELL, present] of [
  ["/invented/fish", ["/invented/fish", "/bin/zsh", "/bin/bash", "/bin/sh"]],
  ["/invented/gone", ["/bin/zsh", "/bin/bash", "/bin/sh"]],
  ["", ["/bin/bash", "/bin/sh"]],
  [null, ["/bin/sh"]],
  ["/invented/gone", []],
]) {
  const baseEnv = SHELL === null ? {} : { SHELL };
  const { asked, start, answer } = await play({ baseEnv, platform: "linux" }, present.length ? done : [], present);
  rows.push({ kind: "choice", SHELL, present, asked, program: start?.program ?? null, args: start?.args[0] ?? null, answer });
}

// How the environment is cut out of the output.
const cuts = {
  plain: `${START}INVENTED_ONE=1\0INVENTED_TWO=two\0${END}`,
  "noise-around": `Welcome!\n$ INVENTED_NOISE=1\0${START}INVENTED_ONE=1\0${END}bye\0INVENTED_LATE=1\0`,
  "line-break": `${START}INVENTED_ONE=a\nb=c\n\0INVENTED_TWO=2\0${END}`,
  "equals-in-value": `${START}INVENTED_ONE=a=b==\0${END}`,
  "empty-value": `${START}INVENTED_ONE=\0${END}`,
  "no-equals": `${START}INVENTED_ONE\0INVENTED_TWO=2\0${END}`,
  "no-name": `${START}=1\0INVENTED_TWO=2\0${END}`,
  "nul-inside": `${START}INVENTED_ONE=a\0b\0INVENTED_TWO=2\0${END}`,
  "nul-inside-with-equals": `${START}INVENTED_ONE=a\0INVENTED_FAKE=b\0${END}`,
  "names-refused": `${START}1A=1\0A-B=1\0A.B=1\0A B=1\0BASH_FUNC_x%%=() { :; }\0\u00c4=1\0INVENTED_OK=1\0${END}`,
  "names-odd": `${START}_=1\0a1_=2\0 INVENTED_SPACE =3\0\nINVENTED_BREAK=4\0\u00a0INVENTED_NBSP\ufeff=5\0${END}`,
  "names-of-an-object": `${START}__proto__=1\0constructor=2\0toString=3\0${END}`,
  "name-twice": `${START}INVENTED_ONE=1\0INVENTED_TWO=2\0INVENTED_ONE=3\0${END}`,
  "own-variables": `${START}SHLVL=1\0PWD=/invented\0OLDPWD=/invented\0_=/usr/bin/env\0TERM=dumb\0CI=1\0PATH=/invented/bin\0${END}`,
  "empty-snapshot": `${START}${END}`,
  "no-start": `INVENTED_ONE=1\0${END}`,
  "no-end": `${START}INVENTED_ONE=1\0`,
  "nothing": "",
  "end-before-start": `${END}${START}INVENTED_ONE=1\0`,
  "marks-without-nul": `${START.slice(0, -1)}\nINVENTED_ONE=1\0${END}`,
  "two-snapshots": `${START}INVENTED_ONE=1\0${END}${START}INVENTED_TWO=2\0${END}`,
  "value-ends-with-the-start": `${START}INVENTED_ONE=1\0INVENTED_TWO=${START}INVENTED_THREE=3\0${END}`,
  "value-ends-with-the-end": `${START}INVENTED_ONE=1\0INVENTED_TWO=${END}INVENTED_THREE=3\0${END}`,
  "wide-value": `${START}INVENTED_ONE=\u00e9\u4e2d\0${END}`,
};
for (const [name, output] of Object.entries(cuts)) {
  const { answer } = await play({ baseEnv: {}, platform: "linux", shellPath: "/invented/sh" }, [["out", output], ["close", 0, null]]);
  rows.push({ kind: "cut", case: name, output, answer });
}

// Bytes that are no text, and a character that is cut between two chunks.
const hex = (text) => Buffer.from(text).toString("hex");
for (const [name, chunks] of Object.entries({
  "byte-that-is-no-text": [`${hex(`${START}INVENTED_ONE=a`)}ff${hex(`b\0${END}`)}`],
  "whole-character": [hex(`${START}INVENTED_ONE=\u00e9\0${END}`)],
  "character-cut": [`${hex(`${START}INVENTED_ONE=`)}c3`, `a9${hex(`\0${END}`)}`],
  "mark-cut": [hex(START.slice(0, 9)), hex(`${START.slice(9)}INVENTED_ONE=1\0${END}`)],
})) {
  const { answer } = await play({ baseEnv: {}, platform: "linux", shellPath: "/invented/sh" }, [...chunks.map((chunk) => ["hex", chunk]), ["close", 0, null]]);
  rows.push({ kind: "bytes", case: name, chunks, answer });
}

// How it ends.
const room = LIMIT - Buffer.byteLength(good);
for (const [name, steps] of Object.entries({
  "exit-0": done,
  "exit-1": [["out", good], ["close", 1, null]],
  "a-signal": [["out", good], ["close", null, "SIGTERM"]],
  "not-started": [["error", "ENOENT"]],
  "stderr-is-left-out": [["err", `${START}INVENTED_WRONG=1\0${END}`], ["out", good], ["close", 0, null]],
  "stderr-alone": [["err", good], ["close", 0, null]],
  "never-ends": [["out", good], ["deadline"], ["close", null, "SIGKILL"]],
  "never-ends-and-the-group-is-gone": [["group-is-gone"], ["deadline"]],
  "just-fits": [["fill", "out", room], ["out", good], ["close", 0, null]],
  "just-fits-over-both": [["fill", "err", room], ["out", good], ["close", 0, null]],
  "one-byte-too-many": [["fill", "out", room + 1], ["out", good], ["close", 0, null]],
  "one-byte-too-many-over-both": [["fill", "err", room + 1], ["out", good], ["close", 0, null]],
})) {
  const { kills, cleared, settled, settledAfter, answer } = await play({ baseEnv: {}, platform: "linux", shellPath: "/invented/sh" }, steps);
  rows.push({ kind: "end", case: name, steps, kills, cleared, settled, settledAfter, answer });
}

// The Sync function and what it keeps.
for (const [name, calls] of Object.entries({
  "keeps-the-snapshot": [{ output: good }, { output: `${START}INVENTED_TWO=2\0${END}` }],
  "keeps-the-failure": [{ throws: true }, { output: good }],
  "keeps-that-there-is-no-shell": [{ present: [] }, { output: good }],
  "keeps-an-output-without-marks": [{ output: "invented" }, { output: good }],
})) {
  const module = await load();
  const answers = [];
  const starts = [];
  setPlatform("linux");
  try {
    for (const { output, throws, present = ["/invented/bash"] } of calls) {
      world.accessSync = access(present, []);
      world.execFileSync = (program, args, options) => {
        starts.push({ program, args, options });
        if (throws) throw new Error("invented");
        return output;
      };
      answers.push(entries(module.captureLoginShellEnvSnapshotSync({ SHELL: "/invented/bash", INVENTED_KEY: "v" })));
    }
  } finally {
    setPlatform(realPlatform);
  }
  rows.push({ kind: "sync", case: name, calls, starts, answers });
}

const ascii = (text) => text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map((row) => ascii(JSON.stringify(row)));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const own = Object.values(process.env).filter((value) => value.length > 5);
const ofThisProcess = lines.filter((line) => own.some((value) => line.includes(value))).length;
const summary = `rows ${rows.length}, leaks ${leaks}, lines with a value of this process's environment ${ofThisProcess}`;
if (mode === "small") {
  const at = (kind, name) => lines[rows.findIndex((row) => row.kind === kind && (!name || row.case === name))];
  for (const line of [at("start"), at("end", "never-ends"), at("cut", "names-odd"), at("sync")]) console.log(line);
  console.log(summary);
} else if (mode === "record") {
  if (taken || leaks > 0 || ofThisProcess > 0) {
    console.log(`not written: exists ${taken}; ${summary}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}
