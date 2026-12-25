// Lane t18: what the ORIGINAL's node_repl host (packages/node-repl-host) answers in the four cases that
// the reading left open: (a) the call's own limit and the budget of the synchronous part are equal;
// (b) the model's code leaves a rejection that nobody handles; (c) `while(true){}` against the budget
// of the `vm` context alone; (d) an `import()` that the instrumenting did not rewrite.
//
// Under /usr/bin/node: the bundle that the original's own scripts/build.mjs makes, written under
// target/t18/probe-scratch (it writes nothing else). Under `bun`: the source, cases (c) and (d).
// The original pins node 24.14.0; that version is NOT measured.
//
// The host runs as its client runs it: a process of its own, MCP over its own pipes, spoken by the
// original's client library; a scripted peer sits on the browser broker's socket and counts who calls.
// Each host is killed at the end of its case and the row holds how it went. (c) also runs without the
// server: the bundle's executor alone in a process of its own (`direct`), so no outer limit exists.
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_host_probe.mjs one|record
//      HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/node_repl_host_probe.mjs one|record
// `one` prints one short line a kind and writes nothing; `record` writes the rows of its runtime into
// node_repl_host_probe.out and keeps the rows of the other one.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { resolve } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { asLine } from "./browser_script.mjs";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("node_repl_host_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}
const [mode, directModule, directCode, directBudget] = process.argv.slice(2);

// The child of case (c): the executor alone, with a signal that never fires.
if (mode === "direct") {
  const { createInProcessNodeReplExecutor } = await import(directModule);
  const started = performance.now();
  const result = await createInProcessNodeReplExecutor()({
    code: directCode,
    requestMeta: {},
    signal: new AbortController().signal,
    syncTimeoutMs: Number(directBudget),
  });
  const elapsed = Math.round(performance.now() - started);
  await new Promise((done) => process.stdout.write(`${JSON.stringify({ result, elapsed })}\n`, done));
  process.exit(0);
}
// `more-one` and `more-record`: the two kinds that run 50 added, with a record of their own,
// node_repl_host_more_probe.out: (e) the names that the model's code sees in `process.env`, never a value,
// beside the names that the host was given (`given`); (b) under `bun` too.
const more = mode === "more-one" || mode === "more-record";
const record = mode === "record" || mode === "more-record";
if (!more && mode !== "one" && mode !== "record") {
  console.error("node_repl_host_probe: one, record, more-one or more-record");
  process.exit(1);
}

const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const host = `${built}/apps/zcode-cli/packages/node-repl-host`;
const scratch = `${base}/target/t18/probe-scratch/node_repl_host`;
mkdirSync(`${scratch}/tmp`, { recursive: true });
process.env.TMPDIR = `${scratch}/tmp`;

const versionOf = (path) => JSON.parse(readFileSync(`${path}/package.json`, "utf8")).version;
const underBun = Boolean(process.versions.bun);
const runtime = underBun ? "bun" : "node";
const facts = {
  runtime,
  runtime_version: underBun ? process.versions.bun : process.versions.node,
  original: underBun ? "source (of the host; @zcode/core from its compiled dist)" :"bundle built by the probe with the original's build script",
  host_version: versionOf(host),
  mcp_server_version: versionOf(`${built}/node_modules/@modelcontextprotocol/server`),
  ...(underBun ? {} : { esbuild_version: versionOf(`${built}/node_modules/esbuild`) }),
  not_measured: "node 24.14.0",
};

let entry = `${host}/src/server.ts`;
if (!underBun) {
  entry = `${scratch}/server.mjs`;
  const { buildNodeReplHostBundle } = await import(pathToFileURL(`${host}/scripts/build.mjs`).href);
  await buildNodeReplHostBundle({ outfile: entry, cuaHelperBuildId: "" });
}
const client = `${built}/node_modules/@modelcontextprotocol/client/dist`;
const { Client } = await import(pathToFileURL(`${client}/index.mjs`).href);

const masked = (text) =>
  text.replaceAll(scratch, "SCRATCH").replaceAll(built, "ORIGINAL").replaceAll(base, "PROJECT");
const environment = {
  HOME: process.env.HOME,
  PATH: "/usr/bin",
  TMPDIR: `${scratch}/tmp`,
  ...(process.env.LD_PRELOAD ? { LD_PRELOAD: process.env.LD_PRELOAD } : {}),
  ...(process.env.ZCODE_NETJAIL_LOG ? { ZCODE_NETJAIL_LOG: process.env.ZCODE_NETJAIL_LOG } : {}),
};
const exitOf = (child) =>
  new Promise((done) => child.once("exit", (code, signal) => done({ code, signal })));

/** Calls `js` once for each code, in one host; the answers are taken from the wire. */
async function throughHost(codes, timeoutMs) {
  let connections = 0;
  const broker = createServer((socket) => {
    connections += 1;
    socket.end(`${JSON.stringify({ id: null, ok: false, error: "scripted peer" })}\n`);
  });
  const socketPath = `${scratch}/b.sock`;
  await new Promise((done, failed) => broker.once("error", failed).listen(socketPath, done));
  const child = spawn(process.execPath, [entry], {
    cwd: scratch,
    env: {
      ...environment,
      ZCODE_PLUGIN_ROOT: scratch,
      ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET: socketPath,
      ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN: "token-of-the-probe",
    },
    stdio: ["pipe", "pipe", "pipe"],
  });
  const gone = exitOf(child);
  let stderr = "";
  child.stderr.setEncoding("utf8").on("data", (text) => (stderr += text));
  const wire = new Map();
  const transport = {
    async start() {
      createInterface({ input: child.stdout }).on("line", (line) => {
        const message = JSON.parse(line);
        if (message.id !== undefined) wire.set(message.id, message);
        transport.onmessage?.(message);
      });
    },
    async send(message) {
      if (message.method === "tools/call") transport.lastCall = message.id;
      child.stdin.write(`${JSON.stringify(message)}\n`);
    },
    async close() {
      transport.onclose?.();
    },
  };
  const mcp = new Client(
    { name: "node-repl-host-probe", version: "0.0.0" },
    { versionNegotiation: { mode: { pin: "2026-07-28" } } },
  );
  const answers = [];
  try {
    await mcp.connect(transport);
    for (const [index, code] of codes.entries()) {
      const started = performance.now();
      const call = { name: "js", arguments: { code, ...(index === 0 || timeoutMs.all ? { timeout_ms: timeoutMs.ms } : {}) } };
      const seen = await mcp.callTool(call, { timeout: 15_000 }).then(
        () => undefined,
        (error) => `${error.name}: ${error.message}`,
      );
      const elapsed = Math.round(performance.now() - started);
      const { result, error } = wire.get(transport.lastCall) ?? {};
      answers.push({
        elapsed_ms: elapsed,
        ...(result ? { result } : {}),
        ...(error ? { error } : {}),
        ...(!result && !error ? { no_answer_within_ms: 15_000 } : {}),
        ...(seen ? { client_throws: seen } : {}),
      });
    }
  } finally {
    child.kill("SIGKILL");
  }
  const exit = await gone;
  await new Promise((done) => broker.close(done));
  return { answers, stderr, host_exit: exit, broker_connections: connections };
}

/** The executor alone, killed after 10 seconds. */
async function direct(code, budget) {
  const child = spawn(
    process.execPath,
    [import.meta.filename, "direct", pathToFileURL(entry).href, code, String(budget)],
    { cwd: scratch, env: environment, stdio: ["ignore", "pipe", "pipe"] },
  );
  const gone = exitOf(child);
  let stdout = "";
  let stderr = "";
  child.stdout.setEncoding("utf8").on("data", (text) => (stdout += text));
  child.stderr.setEncoding("utf8").on("data", (text) => (stderr += text));
  const limit = setTimeout(() => child.kill("SIGKILL"), 10_000);
  const exit = await gone;
  clearTimeout(limit);
  return {
    ...(stdout ? JSON.parse(stdout) : { no_answer_within_ms: 10_000 }),
    stderr,
    child_exit: exit,
  };
}

const LOOP = "while(true){}";
const after = "1 + 1";
const viaHost = (kind, name, code, ms) => ({
  kind,
  name,
  code,
  timeout_ms: ms,
  run: async () => {
    const { answers, ...rest } = await throughHost([code, after], { ms });
    return { answer: answers[0], next_call: { code: after, ...answers[1] }, ...rest };
  },
});
const equalLimits = (name, code, ms, times) => ({
  kind: "a",
  name,
  code,
  timeout_ms: ms,
  run: async () => {
    const { answers, ...rest } = await throughHost(Array(times).fill(code), { ms, all: true });
    const tally = new Map();
    for (const { elapsed_ms: _, ...answer } of answers) {
      const key = JSON.stringify(answer);
      tally.set(key, (tally.get(key) ?? 0) + 1);
    }
    return {
      calls: times,
      answers: [...tally].map(([answer, count]) => ({ count, ...JSON.parse(answer) })),
      elapsed_ms: answers.map((it) => it.elapsed_ms),
      ...rest,
    };
  },
});
const alone = (name, code, budget) => ({
  kind: "c",
  name,
  code,
  budget_ms: budget,
  run: () => direct(code, budget),
});

const all = [
  equalLimits("a_loop_meets_both", LOOP, 300, 10),
  equalLimits("a_loop_meets_both_longer", LOOP, 1500, 4),
  equalLimits("a_wait_on_a_timer_meets_the_call_limit_only", "await new Promise((r) => setTimeout(r, 60000))", 300, 3),
  equalLimits("a_wait_on_nothing_ends_the_worker", "await new Promise(() => {})", 300, 3),
  equalLimits("a_loop_after_an_await", "await 0; while(true){}", 300, 3),
  viaHost("b", "b_rejection_then_a_value", 'Promise.reject(new Error("nobody")); "done"', 5000),
  viaHost("b", "b_rejection_then_a_wait", 'console.log("before"); Promise.reject(new TypeError("nobody")); await new Promise((r) => setTimeout(r, 100)); "after"', 5000),
  viaHost("b", "b_rejection_with_a_text", 'Promise.reject("plain text"); await new Promise((r) => setTimeout(r, 100)); "after"', 5000),
  viaHost("b", "b_throw_in_a_timer", 'setTimeout(() => { throw new Error("late"); }, 10); await new Promise((r) => setTimeout(r, 100)); "after"', 5000),
  alone("c_loop_against_the_budget", LOOP, 300),
  alone("c_loop_against_a_longer_budget", LOOP, 1500),
  alone("c_loop_caught_by_the_code", "try { while(true){} } catch (e) { 'caught' }", 300),
  viaHost("d", "d_rewritten", 'const p = await import("node:path"); typeof p.join', 5000),
  viaHost("d", "d_inside_eval", `const p = await eval('import("node:path")'); typeof p.join`, 5000),
  viaHost("d", "d_inside_a_new_function", `const p = await new Function('return import("node:path")')(); typeof p.join`, 5000),
  viaHost("d", "d_code_that_the_parser_refuses", 'var o = 010; const p = await import("node:path"); console.log(o, typeof p.join)', 5000),
];
const given = [
  ...Object.keys(environment),
  "ZCODE_PLUGIN_ROOT",
  "ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET",
  "ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN",
];
const names = (name, code) => ({ ...viaHost("e", name, code, 5000), given });
const added = [
  names("e_names", "JSON.stringify(Object.keys(process.env))"),
  names("e_the_token_is_readable", 'process.env.ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN === "token-of-the-probe"'),
  names("e_frozen_and_one_object", '[Object.isFrozen(process.env), require("node:process").env === process.env, (await import("node:process")).env === process.env].join()'),
  names("e_a_name_set_by_the_code", 'try { process.env.OWN = "1"; } catch (e) { console.log(e.name); } String(process.env.OWN)'),
  names("e_a_child_of_the_code", 'require("node:child_process").execFileSync("/usr/bin/env", { encoding: "utf8" }).trim().split("\\n").map((line) => line.split("=")[0]).join()'),
  ...(underBun ? all.filter((it) => it.kind === "b") : []),
];
const small = ["a_wait_on_a_timer_meets_the_call_limit_only","b_rejection_then_a_value", "c_loop_against_the_budget", "d_inside_eval", "e_names"];
const wanted = (more ? added : all).filter(
  (it) => (record || small.includes(it.name)) &&
    (more || !underBun || it.kind === "c" || it.kind === "d" || it.name === "a_wait_on_nothing_ends_the_worker"),
);

const rows = [];
for (const { run, ...what } of wanted) {
  const seen = await run();
  rows.push(masked(asLine({ ...what, ...facts, ...seen })));
}
if (more && !record) {
  for (const row of rows) {
    const { name, runtime: under, given: had, answer, next_call, host_exit } = JSON.parse(row);
    console.log(`${under} ${name}: given ${(had ?? []).length}\n  answer ${JSON.stringify(answer).slice(0, 700)}\n  next ${JSON.stringify(next_call).slice(0, 200)}, host ${JSON.stringify(host_exit)}`);
  }
} else if (!record) {
  for (const row of rows) console.log(row.slice(0, 1500));
} else {
  const out = `${here}/node_repl_host_${more ? "more_" : ""}probe.out`;
  const kept = existsSync(out)
    ? readFileSync(out, "utf8").split("\n").filter((line) => line && JSON.parse(line).runtime !== runtime)
    : [];
  const both = runtime === "node" ? [...rows, ...kept] : [...kept, ...rows];
  writeFileSync(out, `${both.join("\n")}\n`);
  console.log(`${runtime}: ${rows.length} rows written, ${kept.length} kept`);
}
process.exit(0);
