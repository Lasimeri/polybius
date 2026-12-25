// Lane t18, step 4: what the PORT's child does (NODE_REPL_CHILD of crates/zc-core/src/repl/executors.rs, taken
// out of that file, with its ENGINE_SWITCHES), under `bun`, against a host that is scripted here and plays
// Rust's side of the frames. The codes are those of the records of the ORIGINAL that stand; a row names
// its record in `of` and its row by `kind` and `name`, and a Rust test compares the two.
//
// The original instruments the code before it runs it; instrument.rs is not ported, so the original's own
// instrument.ts does it here. The metas, the merges and the indices of the screenshots are folded as
// node-repl-session.ts and browser-bridge.ts do, and the original's result.ts makes the answer.
//
// `own` holds the cases that no record of the original has: the environment, the engine's options, the values of
// an `ask` and a `begin`, the end of the host. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/node_repl_child_probe.mjs one|record [NAME...]
// `one` with names runs these cases alone; `differ` writes nothing and names the rows in which the child and the
// standing record part.
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { asLine } from "./browser_script.mjs";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`) || !process.versions.bun) {
  console.error("node_repl_child_probe: runs under ./x js with a HOME under lanes/t18/scratch/");
  process.exit(78);
}
const [, , mode, ...names] = process.argv;
if (mode !== "one" && mode !== "record" && mode !== "differ") {
  console.error("node_repl_child_probe: one, record or differ");
  process.exit(1);
}

const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const packages = `${built}/apps/zcode-cli/packages`;
const scratch = `${base}/target/t18/probe-scratch/node_repl_child`;
mkdirSync(`${scratch}/tmp`, { recursive: true });
writeFileSync(`${scratch}/preload.mjs`, 'process.env.PRELOAD_RAN = "yes";\n');
const masked = (text) => text.replaceAll(scratch, "SCRATCH").replaceAll(built, "ORIGINAL").replaceAll(base, "PROJECT");

const source = readFileSync(resolve(here, "../../crates/zc-core/src/repl/executors.rs"), "utf8");
const TEXT = source.split('pub const NODE_REPL_CHILD: &str = r##"')[1].split('"##;')[0];
const SWITCHES = source.split("pub const ENGINE_SWITCHES: [&str; 4] = [")[1].split("];")[0].match(/--[^"]+/g);
const { toMcpRunResult } = await import(`${packages}/node-repl-host/src/result.ts`);
const { instrumentForContextPersistence, parseReplCode, rewriteDynamicImportsForRepl } = await import(
  `${packages}/core/src/repl/instrument.ts`
);

/** executors.ts 45 to 54. */
function prepared(code) {
  const rewritten = rewriteDynamicImportsForRepl(code);
  const parsed = parseReplCode(rewritten);
  const effective = "ast" in parsed ? instrumentForContextPersistence(rewritten, parsed.ast) : rewritten;
  return `(async () => {\n${effective}\n})()`;
}

// ---- the scripted bridge ----

const META = {
  browserUse: true, backendType: "iab", browserId: "b1", browserGeneration: 1,
  openTabIds: ["t1"], tabId: "t1", currentUrl: "https://page.test/",
};
/** browser-bridge.ts 171 to 203, for the commands of the records. */
function executed(command) {
  const image = command.method === "screenshot" ? { image: { base64: "AQID", mimeType: "image/png" } } : {};
  const value = { ok: true, ...image, meta: META, elapsedMs: 1 };
  const finalized = command.method === "finalizeTabs";
  const merge = (openTabIds) => ({
    "zcode/browserUse": true,
    "zcode/toolSurface": {
      kind: "browserUse", backend: META.backendType, browserId: META.browserId,
      ...(finalized ? { openTabIds, sessionEnded: true } : {}),
    },
    browser_use: { url: META.currentUrl },
    ...(finalized ? {} : { "zcode/browserTurnScreenshot": { browserGeneration: 1, browserId: "b1", tabId: "t1" } }),
  });
  const shared = [...(image.image ? ["image"] : []), ...(finalized ? ["meta.openTabIds"] : [])];
  return { value, merge, shared };
}
const BRIDGE = {
  number: 1, key: { symbol: "zcode.node-repl.browser-control-bridge" }, class: "Object",
  values: [["documentationRoot", "docs"]], asks: ["assertAvailable"], begins: ["list", "execute"],
};
const ECHO = {
  number: 2, key: { name: "echo" }, class: "Echo",
  values: [["none", { $: "undefined" }]], asks: ["now", "refuse"], begins: ["later", "refuseLater", "never", "mergePlain"],
};

// ---- the host's side ----

function mergeSurface(target, meta) {
  const name = "zcode/toolSurface";
  const isRecord = (it) => it && typeof it === "object" && !Array.isArray(it);
  const [current, next] = [target[name], meta[name]];
  Object.assign(target, isRecord(current) && isRecord(next) ? { ...meta, [name]: { ...current, ...next } } : meta);
}

/** node-repl-session.ts 77 to 98 and 400 to 445, from the frames. */
function folded(done, handed, merges) {
  const part = new Map(done.shared);
  const responseMeta = {};
  for (const it of handed) {
    if (it.what === "meta") Object.assign(responseMeta, new Map(done.metas).get(it.number));
    if (it.what === "merged") {
      mergeSurface(responseMeta, merges.get(it.id).merge(part.get(it.id)?.["meta.openTabIds"]));
    }
  }
  const images = handed.filter((it) => it.what === "image").map(({ base64, mimeType }) => ({ base64, mimeType }));
  const left = [...part.values()].map((it) => it.image).filter(Boolean).map((it) => `${it.mimeType}\0${it.base64}`);
  const indices = images.flatMap((it, index) => {
    const at = left.indexOf(`${it.mimeType}\0${it.base64}`);
    if (at < 0) return [];
    left.splice(at, 1);
    return [index];
  });
  const structuredResults = done.results.map(([, it]) => it);
  return {
    ...(done.result === undefined ? {} : { result: done.result }),
    logs: handed.filter((it) => it.what === "log").map((it) => it.text).reduce((all, one) => all + (all ? "\n" : "") + one, ""),
    ...(done.error ? { error: done.error } : {}),
    ...(images.length > 0 ? { images } : {}),
    ...(indices.length > 0 ? { browserScreenshotImageIndices: indices } : {}),
    ...(structuredResults.length > 0 ? { structuredResults } : {}),
    ...(Object.keys(responseMeta).length > 0 ? { responseMeta } : {}),
  };
}

const HOST_ENV = { HOME: process.env.HOME, PATH: "/usr/bin", TMPDIR: `${scratch}/tmp`, ZCODE_PLUGIN_ROOT: scratch };
const JAIL = Object.fromEntries(Object.entries(process.env).filter(([name]) => name === "LD_PRELOAD" || name.startsWith("ZCODE_NETJAIL")));
const ENGINES_LINE = /^Internal error: directory mismatch for directory .*\n/gm;

function run(code, { budget = 5_000, env = {}, patience = 8_000, raw = false, act } = {}) {
  return new Promise((settled) => {
    const hostEnv = { ...HOST_ENV, ...env };
    const { BUN_OPTIONS, ...startEnv } = hostEnv;
    const it = spawn(process.execPath, [...SWITCHES, "-e", TEXT], {
      cwd: scratch,
      env: { ...JAIL, ...startEnv, NODE_REPL_CHILD_WRITES: "3", NODE_REPL_CHILD_READS: "4" },
      stdio: ["pipe", "pipe", "pipe", "pipe", "pipe"],
    });
    const [stdin, , , frames, answers] = it.stdio;
    for (const pipe of [stdin, answers]) pipe.on("error", () => {});
    const handed = [];
    const asked = [];
    const merges = new Map();
    let seen;
    let stderr = "";
    let stdout = "";
    it.stderr.on("data", (chunk) => (stderr += chunk));
    it.stdout.on("data", (chunk) => (stdout += chunk));
    const limit = setTimeout(() => {
      seen ??= { no_end_within_ms: patience };
      it.kill("SIGKILL");
    }, patience);
    const answer = (kind, { id, object, member, args }) => {
      asked.push([kind, object, member, args]);
      const pipe = kind === "ask" ? answers : stdin;
      const reply = (fields) => pipe.write(`${JSON.stringify({ kind: kind === "ask" ? "answer" : "settle", id, ...fields })}\n`);
      const ok = (value, merged = false, shared = [], surface = merged) => reply({ ok: true, value, merged, surface, shared });
      if (member === "never") return;
      if (member === "mergePlain") {
        merges.set(id, { merge: () => ({ plain: 1 }) });
        return ok(1, true, [], false);
      }
      if (member === "execute") {
        const { value, merge, shared } = executed(args[2]);
        merges.set(id, { merge });
        // The records' broker answers over a socket: not in the turn of the request.
        setTimeout(() => ok(value, true, shared), 5);
      } else if (member.startsWith("refuse")) {
        reply({ ok: false, error: { name: args[0], message: "refused" } });
      } else ok(args.length === 1 ? args[0] : args);
    };
    let rest = "";
    frames.setEncoding("utf8").on("data", (chunk) => {
      rest += chunk;
      for (let at = rest.indexOf("\n"); at >= 0; at = rest.indexOf("\n")) {
        const frame = JSON.parse(rest.slice(0, at));
        rest = rest.slice(at + 1);
        if (seen) continue;
        const { kind, ...fields } = frame;
        if (kind === "hand") handed.push(fields);
        else if (kind === "ask" || kind === "begin") answer(kind, fields);
        else if (kind === "done") {
          if (fields.uncaught) seen = { uncaught: fields.uncaught };
          else if (fields.unsendable) seen = { unsendable: fields.unsendable };
          else {
            const all = folded(fields, handed, merges);
            const { stack, ...error } = all.error ?? {};
            seen = {
              run: { ...all, ...(all.error ? { error, stack: typeof stack } : {}) },
              answer: toMcpRunResult(all),
            };
          }
          it.kill("SIGKILL");
        }
      }
    });
    it.on("close", (status, signal) => {
      clearTimeout(limit);
      const words = stderr.replace(ENGINES_LINE, "");
      settled({
        ...(seen ?? { exit: { status, signal } }),
        ...(raw ? { asked, handed } : {}),
        ...(words ? { stderr: words.slice(0, 400) } : {}),
        ...(stdout ? { stdout: stdout.slice(0, 400) } : {}),
      });
    });
    const start = {
      kind: "start", code: prepared(code), syncTimeoutMs: budget, requestMeta: { session_id: "s1" },
      process: { argv: ["host", "server"], env: Object.entries(hostEnv), execArgv: [], pid: 4242 },
      ...(BUN_OPTIONS === undefined ? {} : { engineOptions: BUN_OPTIONS }),
      objects: [BRIDGE, ECHO],
    };
    stdin.write(`${JSON.stringify(start)}\n`);
    act?.({ stdin, it });
  });
}

// ---- the cases ----

// The rows of the missing modules have no name of their own: the way and the specifier are it.
const named = (row) => (row.way ? { ...row, name: `${row.way}:${row.specifier}` } : row);
const rowsOf = (file) => readFileSync(`${here}/${file}`, "utf8").split("\n").filter(Boolean).map((line) => named(JSON.parse(line)));
const cases = [];
for (const of of ["missing_module", "missing_module_more", "clone_more"])
  for (const { kind, name, code } of rowsOf(`node_repl_${of}_probe.out`)) cases.push({ of, kind, name, code });
writeFileSync(`${scratch}/asks_for_a_missing_one.cjs`, 'require("no-such-inner");\n');
writeFileSync(`${scratch}/asks_for_a_missing_one.mjs`, 'import "no-such-inner";\n');
for (const { kind, name, code } of rowsOf("node_repl_helpers_probe.out")) cases.push({ of: "helpers", kind, name, code });
for (const { kind, name, code, engine } of rowsOf("node_repl_late_change_probe.out"))
  if (engine !== "taken_out") cases.push({ of: "late_change", kind, name, code });
for (const { name, code } of rowsOf("node_repl_end_probe.out")) cases.push({ of: "end", kind: "end", name, code });
for (const file of ["node_repl_host_probe.out", "node_repl_host_more_probe.out"])
  for (const { kind, name, code, runtime, timeout_ms, budget_ms } of rowsOf(file))
    if (runtime === "node" && /^(?:a_wait_on_nothing|b_|c_|d_)/.test(name))
      cases.push({ of: "host", kind, name, code, options: { budget: budget_ms ?? timeout_ms } });

const VALUES = `[undefined, null, true, 1.5, -0, NaN, Infinity, -Infinity, "t", [1, , 3], { $: 1, a: undefined }, /a\\/b/gi, new Uint8Array([1, 2]), Buffer.from([1]), (a) => a, Symbol("s"), new Date(0)]`;
const NAMES = 'Object.keys(process.env).filter((name) => !/^(?:LD_PRELOAD|ZCODE_NETJAIL)/.test(name)).join(" ")';
const OF_A_PROCESS = 'require("node:child_process").execFileSync("/usr/bin/env", { encoding: "utf8" }).split("\\n").filter((line) => /^(?:BUN_OPTIONS|NODE_REPL_CHILD|PRELOAD_RAN|TMPDIR=)/.test(line)).map((line) => line.split("=")[0]).join(" ")';
const options = { env: { BUN_OPTIONS: `--preload=${scratch}/preload.mjs` } };
const own = {
  names_of_the_facades_environment: [NAMES],
  names_with_the_engines_options: [NAMES, options],
  the_preload_of_the_engines_options: ['JSON.stringify([process.env.BUN_OPTIONS !== undefined, process.env.PRELOAD_RAN ?? null])', options],
  a_process_of_the_code: [OF_A_PROCESS],
  a_process_of_the_code_with_the_engines_options: [OF_A_PROCESS, options],
  values_of_an_ask: [`JSON.stringify(echo.now(...${VALUES}).map((it) => typeof it === "number" ? String(it) + Object.is(it, -0) : Object.prototype.toString.call(it)))`, { raw: true }],
  values_of_a_begin: [`JSON.stringify((await echo.later(...${VALUES})).map((it) => typeof it === "number" ? String(it) + Object.is(it, -0) : Object.prototype.toString.call(it)))`],
  members_of_an_object: ["JSON.stringify([Object.keys(echo), echo.constructor.name, 'none' in echo, typeof echo.now])"],
  a_refused_ask: ['const told = []; for (const name of ["Error", "TypeError", "BrowserCommandError"]) try { echo.refuse(name); } catch (e) { told.push([e.name, e.message, e.constructor.name]); } JSON.stringify(told)'],
  a_refused_begin: ['await echo.refuseLater("TypeError")'],
  a_big_integer_in_an_ask: ["echo.now({ a: 5n })"],
  a_cycle_in_an_ask: ["const o = {}; o.o = o; echo.now(o)"],
  an_ask_while_a_begin_is_open: ['const later = echo.later("x".repeat(300000)); const now = echo.now(1); JSON.stringify([now, (await later).length])'],
  a_begin_holds_the_child: ["await echo.never()", { patience: 1_500 }],
  a_begin_that_is_answered_lets_it_leave: ["await echo.later(1); await new Promise(() => {})"],
  the_end_of_the_host_during_a_begin: ["await echo.never()", { act: ({ stdin }) => setTimeout(() => stdin.end(), 700) }],
  a_big_integer_and_a_function: ["nodeRepl.setResponseMeta({ a: 5n, b: () => 1 }); undefined"],
  a_function_that_a_later_meta_replaces: ["nodeRepl.setResponseMeta({ a: () => 1, b: 1 }); nodeRepl.setResponseMeta({ a: 2 }); undefined"],
  a_merge_without_a_surface_leaves_the_codes_own_live: ['const s = { kind: "own" }; nodeRepl.setResponseMeta({ "zcode/toolSurface": s }); await echo.mergePlain(); s.kind = "changed"; undefined'],
  request_meta: ["JSON.stringify(nodeRepl.requestMeta)"],
  names_of_the_context: ["JSON.stringify(Reflect.ownKeys(globalThis).map(String).filter((name) => !(name in {}) && /^(?:[a-z]|B|URL|Text|Symbol\\()/.test(name)))"],
};
for (const [name, [code, more]] of Object.entries(own)) cases.push({ of: "own", kind: "own", name, code, options: more });

const rows = [];
if (mode === "record") {
  // Which text this record was taken from: its bytes and their FNV-1a hash of 64 bits, with the switches.
  const bytes = Buffer.from(TEXT);
  const hash = bytes.reduce((all, byte) => BigInt.asUintN(64, (all ^ BigInt(byte)) * 0x100000001b3n), 0xcbf29ce484222325n);
  rows.push(asLine({ of: "text", length: bytes.length, fnv1a64: hash.toString(16).padStart(16, "0"), switches: SWITCHES }));
}
for (const { of, kind, name, code, options: more } of cases) {
  if (mode === "one" && !names.includes(name) && !names.includes(`${kind}:${name}`) && !names.includes(`${of}:`)) continue;
  const facts = { runtime: "bun", runtime_version: process.versions.bun, not_measured: "node 24.14.0" };
  const row = { of, kind, name, ...(of === "own" ? { code } : {}), ...facts, ...(await run(code, more)) };
  rows.push(masked(asLine(row)));
}
if (mode === "differ") {
  // What a reader of either side is told: the content, whether it is an error, the meta without the server's name.
  const FILES = { helpers: ["node_repl_helpers_probe.out"], late_change: ["node_repl_late_change_probe.out"], end: ["node_repl_end_probe.out"], host: ["node_repl_host_probe.out", "node_repl_host_more_probe.out"], missing_module: ["node_repl_missing_module_probe.out"], missing_module_more: ["node_repl_missing_module_more_probe.out"], clone_more: ["node_repl_clone_more_probe.out"] };
  const NAME = "io.modelcontextprotocol/serverInfo";
  const told = (it) => JSON.stringify([it?.content, it?.isError ?? false, Object.entries(it?._meta ?? {}).filter(([name]) => name !== NAME)]);
  const texts = (seen) =>
    seen.answer ? told(seen.answer)
    : seen.uncaught ? told({ content: [{ type: "text", text: seen.uncaught.message ?? seen.uncaught.text }], isError: true })
    : JSON.stringify(seen.exit ?? seen.unsendable ?? seen.no_end_within_ms);
  let [same, paths] = [0, 0];
  for (const row of rows.map((line) => JSON.parse(line)).filter((it) => it.of !== "own")) {
    const { of, kind, name } = row;
    const standing = FILES[of].flatMap(rowsOf).find((it) => (it.kind ?? "end") === kind && it.name === name && (it.runtime === "node" || kind === "bun"));
    let [theirs, ours] = [told(standing.answer?.result), texts(row)];
    if (kind === "bun") [theirs, ours] = [JSON.stringify(standing.answer.result ?? standing.answer.error?.message), JSON.stringify(row.run?.result ?? row.run?.error?.message)];
    else if (kind === "caught") [theirs, ours] = [JSON.stringify(standing.seen), row.answer?.content?.[0]?.text.slice(3)];
    else if (kind === "facade")[theirs, ours] = [JSON.stringify(standing.answer), JSON.stringify(row.answer?.content?.[0]?.text)];
    else if (of === "helpers")
      [theirs, ours] = [[standing.result, standing.logs, standing.error, standing.the_run_itself_rejects], [row.run?.result, row.run?.logs, row.run?.error, row.uncaught && `${row.uncaught.name}: ${row.uncaught.message}`]].map((it) => JSON.stringify(it));
    else if (!standing.answer?.result) theirs = JSON.stringify(standing.answer?.error?.message ?? standing.answer ?? standing.result ?? standing.answer_text);
    // The file that imports is the host's there and the child's here: a named difference, counted.
    const mapped = theirs?.replaceAll("SCRATCH/server.mjs", "SCRATCH/[eval]");
    if (theirs === ours) same += 1;
    else if (mapped === ours) paths += 1;
    else {
      let at = 0;
      while (mapped?.[at] !== undefined && mapped[at] === ours?.[at]) at += 1;
      console.log(asLine([kind, name, at, mapped?.slice(at, at + 95), ours?.slice(at, at + 95)]));
    }
  }
  console.log(`${same} rows are the same, ${paths} part by the path of the file that imports`);
} else if (mode === "record") {
  writeFileSync(`${here}/node_repl_child_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { of, kind, name, code: _c, runtime: _r, runtime_version: _v, not_measured: _n, answer: _a, ...seen } = JSON.parse(row);
    console.log(asLine([of, kind, name, seen]).slice(0, 420));
  }
}
process.exit(0);
