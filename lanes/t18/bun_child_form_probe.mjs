// Lane t18: what the form of step 4 (lanes/t18/STATUS.md, "The form of step 4") rests on, measured before its
// Rust. No file of the original runs here: these are facts of the two runtimes. node 24.14.0, which the
// original pins, is not measured; every row says so.
//
// leave    (bun)   a child that listens to standard input and holds two more pipes: does it leave by itself?
// inherit  (bun)   a child deletes two names from process.env and starts a process: which of the two names and
//                  which of its two extra descriptors reach that process?
// facade   (both)  the plain values of `process` that the original's facade copies; of a path only its last part
// uncaught (both)  what a worker's `error` event gives for a rejection that nobody handles
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/bun_child_form_probe.mjs one|record
//      HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/bun_child_form_probe.mjs one|record
// `record` writes the rows of its runtime into bun_child_form_probe.out and keeps those of the other one.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync, readlinkSync, writeFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { Worker } from "node:worker_threads";
import { asLine } from "./browser_script.mjs";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("bun_child_form_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}

const underBun = Boolean(process.versions.bun);
const mode = process.argv[2];
const NAMES = ["FORM_PROBE_OUT_FD", "FORM_PROBE_IN_FD"];
const tell = (it) => writeFileSync(1, `${JSON.stringify(it)}\n`);

// ---- the children under study ----

const never = () => new Promise(() => {});
const leaving = {
  listens: () => void process.stdin.on("data", () => {}),
  listens_and_unrefs: () => void process.stdin.on("data", () => {}).unref(),
  unrefs_with_a_timer: () => {
    process.stdin.on("data", () => {}).unref();
    setTimeout(() => tell("timer"), 100);
  },
  unrefs_and_waits_on_nothing: async () => {
    process.stdin.on("data", () => {}).unref();
    await never();
  },
  // `begin` is open: held until the line comes after 300 ms, then let go again.
  refs_until_the_answer: () => {
    process.stdin.on("data", (line) => {
      tell(`settled ${String(line).trim()}`);
      process.stdin.unref();
    });
    process.stdin.unref();
    process.stdin.ref();
    tell("begun");
  },
};

// The shell's own look into the directory is gone by the time its name is read: that one fails, rightly.
const LIST = "for fd in /proc/$$/fd/*; do readlink \"$fd\"; done; true";
const starting = {
  execFileSync: () => [execFileSync("/usr/bin/env", { encoding: "utf8" }), execFileSync("/bin/sh", ["-c", LIST], { encoding: "utf8" })],
  spawnSync: () => [spawnSync("/usr/bin/env", { encoding: "utf8" }).stdout, spawnSync("/bin/sh", ["-c", LIST], { encoding: "utf8" }).stdout],
  spawn: async () => {
    const run = (file, args) =>
      new Promise((done) => {
        let text = "";
        spawn(file, args, { stdio: ["ignore", "pipe", "ignore"] }).on("close", () => done(text)).stdout.on("data", (chunk) => (text += chunk));
      });
    return [await run("/usr/bin/env", []), await run("/bin/sh", ["-c", LIST])];
  },
  bun_spawnSync: () => [Bun.spawnSync(["/usr/bin/env"]).stdout.toString(), Bun.spawnSync(["/bin/sh", "-c", LIST]).stdout.toString()],
};

if (mode === "leave") {
  void leaving[process.argv[3]]();
} else if (mode === "inherit") {
  const [, , , way, deletes] = process.argv;
  const own = [3, 4].map((fd) => readlinkSync(`/proc/self/fd/${fd}`));
  if (deletes === "deleted") for (const name of NAMES) delete process.env[name];
  const [environment, table] = await starting[way]();
  tell({
    names_that_reach_it: NAMES.filter((name) => environment.split("\n").some((line) => line.startsWith(`${name}=`))),
    its_environment_is_there: environment.includes("PATH="),
    descriptors_that_reach_it: [3, 4].filter((_, index) => table.split("\n").includes(own[index])),
    its_table_is_there: table.trim().split("\n").length >= 3,
  });
  process.exit(0);
} else {
  await parent();
}

// ---- the parent ----

/** Runs this file as a child with two pipes beside the three standard ones; killed after 3 seconds. */
function child(args, answerAfter) {
  return new Promise((done) => {
    const started = performance.now();
    const it = spawn(process.execPath, [import.meta.filename, ...args], {
      env: { ...process.env, [NAMES[0]]: "3", [NAMES[1]]: "4" },
      stdio: ["pipe", "pipe", "pipe", "pipe", "pipe"],
    });
    const seen = { stdout: "", stderr: "" };
    it.stdout.on("data", (chunk) => (seen.stdout += chunk));
    it.stderr.on("data", (chunk) => (seen.stderr += chunk));
    if (answerAfter) setTimeout(() => it.stdin.write("answer\n"), answerAfter);
    let killed = false;
    const limit = setTimeout(() => {
      killed = true;
      it.kill("SIGKILL");
    }, 3000);
    it.on("exit", (code, signal) => {
      const elapsed = performance.now() - started;
      clearTimeout(limit);
      setTimeout(() => done({ ...seen, leaves_by_itself: !killed, code, signal, answered_first: Boolean(answerAfter) && elapsed >= answerAfter }), 50);
    });
  });
}

function uncaught(code) {
  return new Promise((done) => {
    const worker = new Worker(`${code}; setTimeout(() => {}, 200)`, { eval: true });
    const events = [];
    worker.on("error", (error) =>
      events.push(
        error && typeof error === "object"
          ? { error: { name: error.name, message: error.message, ...(error.code ? { code: error.code } : {}) } }
          : { value: String(error), type: typeof error },
      ),
    );
    worker.on("exit", (exit) => done({ events, exit }));
  });
}

async function parent() {
  if (mode !== "one" && mode !== "record") {
    console.error("bun_child_form_probe: one or record");
    process.exit(1);
  }
  const facts = {
    runtime: underBun ? "bun" : "node",
    runtime_version: underBun ? process.versions.bun : process.versions.node,
    not_measured: "node 24.14.0",
  };
  const cases = [];
  if (underBun) {
    for (const name of Object.keys(leaving))
      cases.push(["leave", name, () => child(["leave", name], name === "refs_until_the_answer" ? 300 : 0)]);
    for (const way of Object.keys(starting))
      for (const names of ["kept", "deleted"])
        cases.push(["inherit", `${way}_${names}`, async () => {
          const { stdout, ...rest } = await child(["inherit", way, names]);
          return { ...(stdout ? JSON.parse(stdout) : {}), stderr: rest.stderr, code: rest.code };
        }]);
  }
  cases.push(["facade", "values", () => ({
    version: process.version,
    release: { ...process.release },
    versions: Object.keys(process.versions),
    versions_node: process.versions.node,
    exec_path: basename(process.execPath),
    exec_argv: process.execArgv.length,
    argv: process.argv.map((it) => basename(it)),
    title: typeof process.title,
  })]);
  for (const [name, value] of Object.entries({
    a_text: '"plain text"', a_number: "5", an_object: "{ a: 1 }", a_list: "[1, 2]", null: "null", undefined: "undefined",
    a_symbol: 'Symbol("s")', a_function: "function named() {}", an_error: 'new RangeError("own")', an_error_like: '{ name: "N", message: "m" }',
  })) cases.push(["uncaught", `rejects_with_${name}`, () => uncaught(`Promise.reject(${value})`)]);
  cases.push(["uncaught", "throws_a_text_in_a_timer", () => uncaught('setTimeout(() => { throw "late"; }, 10)')]);

  const small = ["listens_and_unrefs", "execFileSync_deleted", "values", "rejects_with_a_number"];
  const rows = [];
  for (const [kind, name, run] of cases)
    if (mode === "record" || small.includes(name)) rows.push(asLine({ kind, name, ...facts, ...(await run()) }));
  if (mode === "one") {
    for (const row of rows) console.log(row.slice(0, 700));
  } else {
    const out = `${here}/bun_child_form_probe.out`;
    const kept = existsSync(out)
      ? readFileSync(out, "utf8").split("\n").filter((line) => line && JSON.parse(line).runtime !== facts.runtime)
      : [];
    writeFileSync(out, `${[...kept, ...rows].join("\n")}\n`);
    console.log(`${facts.runtime}: ${rows.length} rows written, ${kept.length} kept`);
  }
  process.exit(0);
}
