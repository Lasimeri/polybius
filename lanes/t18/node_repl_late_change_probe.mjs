// Lane t18, step 4 of the host: the rows that the coordinator's rulings B and E still owed.
//
// Under /usr/bin/node, the ORIGINAL's node_repl host (packages/node-repl-host, bundled by its own build
// script under target/t18/probe-scratch) answers its client; a row holds what the client receives:
//   result, meta, image  what was handed in and is changed afterwards, before and after the code's end
//   merge                the code's metas before and after a meta that the browser's bridge merges
//   clone                values that the worker's message or the client's JSON cannot hold as they are
//   missing              `bun` and `bun:` names, in `require`, `require.resolve` and `import()`
// Under `bun`, the original's NodeReplSession (packages/core/src/repl, its source, restrictProcess on) runs
// the codes of kind `bun`: whether the engine's own global can be reached from the model's context, with
// the engine's global in place (`own_global`) and taken out of the child's realm first (`taken_out`).
//
// A row holds: kind, name, code, the runtime's facts, the answer. It holds NO path (SCRATCH, ORIGINAL and
// PROJECT stand for them), no token, no elapsed time, no id of a request. The original pins node 24.14.0;
// that version is NOT measured.
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_late_change_probe.mjs one|record
//      HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/node_repl_late_change_probe.mjs one|record
// `one` prints fields of one small case a kind and writes nothing; `record` writes the rows of its runtime
// into node_repl_late_change_probe.out and keeps the rows of the other one.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { resolve } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { asLine } from "./browser_script.mjs";

const here = import.meta.dirname;
if (!process.env.HOME || !`${resolve(process.env.HOME)}/`.startsWith(`${here}/scratch/`)) {
  console.error("node_repl_late_change_probe: HOME must lie under lanes/t18/scratch/");
  process.exit(78);
}
const mode = process.argv[2];
if (mode !== "one" && mode !== "record") {
  console.error("node_repl_late_change_probe: one or record");
  process.exit(1);
}

const base = resolve(here, "../../..");
const built = `${base}/ref/ZCodium-build`;
const packages = `${built}/apps/zcode-cli/packages`;
const host = `${packages}/node-repl-host`;
const scratch = `${base}/target/t18/probe-scratch/node_repl_late_change`;
mkdirSync(`${scratch}/tmp`, { recursive: true });
process.env.TMPDIR = `${scratch}/tmp`;

const versionOf = (path) => JSON.parse(readFileSync(`${path}/package.json`, "utf8")).version;
const underBun = Boolean(process.versions.bun);
const runtime = underBun ? "bun" : "node";
const facts = {
  runtime,
  runtime_version: underBun ? process.versions.bun : process.versions.node,
  original: underBun
    ? "source of @zcode/core repl, no host"
    : "bundle built by the probe with the original's build script",
  not_measured: "node 24.14.0",
};
const masked = (text) =>
  text.replaceAll(scratch, "SCRATCH").replaceAll(built, "ORIGINAL").replaceAll(base, "PROJECT");

// ---- the cases under node ----

const RESULT = 'const r = { content: [{ type: "text", text: "first" }] }; nodeRepl.emitStructuredResult(r); ';
const BRIDGE = 'const bridge = globalThis[Symbol.for("zcode.node-repl.browser-control-bridge")]; ';
const READ = 'await bridge.execute("b1", 1, { method: "getState", tabId: "t1" }); ';
const CLOSE = 'await bridge.execute("b1", 1, { method: "finalizeTabs" })';
const WAIT = "await new Promise((go) => setTimeout(go, 50)); ";
const SURFACE = '"zcode/toolSurface"';

const ofResult = {
  result_block_changed_after: `${RESULT}r.content[0].text = "second"; undefined`,
  result_block_added_after: `${RESULT}r.content.push({ type: "text", text: "added" }); undefined`,
  result_block_without_a_type_added_after: `${RESULT}r.content.push({ text: "no type" }); undefined`,
  result_content_replaced_after: `${RESULT}r.content = [{ type: "text", text: "other" }]; undefined`,
  result_content_made_a_number_after: `${RESULT}r.content = 5; undefined`,
  result_fields_added_after: `${RESULT}r.structuredContent = { n: 1 }; r._meta = { late: true }; r.isError = true; undefined`,
  result_handed_in_twice: `${RESULT}r.content[0].text = "second"; nodeRepl.emitStructuredResult(r); r.content[0].text = "third"; undefined`,
  result_changed_in_a_timer_before_the_end: `${RESULT}setTimeout(() => { r.content[0].text = "timer"; }, 5); ${WAIT}undefined`,
  result_changed_in_a_timer_after_the_end: `${RESULT}setTimeout(() => { r.content[0].text = "timer"; }, 0); undefined`,
  result_changed_in_an_immediate_after_the_end: `${RESULT}require("node:timers").setImmediate(() => { r.content[0].text = "immediate"; }); undefined`,
  result_changed_in_microtasks_after_the_end: `${RESULT}let n = 0; const step = () => { r.content[0].text = String(++n); if (n < 200) queueMicrotask(step); }; queueMicrotask(step); undefined`,
  result_changed_in_a_next_tick_after_the_end: `${RESULT}process.nextTick(() => { r.content[0].text = "tick"; }); undefined`,
  result_changed_before_a_throw: `${RESULT}r.content[0].text = "second"; throw new Error("late")`,
};
const ofMeta = {
  meta_first_level_changed_after: "const m = { a: 1 }; nodeRepl.setResponseMeta(m); m.a = 2; m.b = 3; undefined",
  meta_second_level_changed_after: "const m = { a: { x: 1 } }; nodeRepl.setResponseMeta(m); m.a.x = 2; m.a.y = 3; undefined",
  meta_second_level_replaced_after: "const m = { a: { x: 1 } }; nodeRepl.setResponseMeta(m); m.a = { x: 2 }; undefined",
  meta_changed_in_a_timer_before_the_end: `const m = { a: { x: 1 } }; nodeRepl.setResponseMeta(m); setTimeout(() => { m.a.x = "timer"; }, 5); ${WAIT}undefined`,
  meta_changed_in_a_timer_after_the_end: 'const m = { a: { x: 1 } }; nodeRepl.setResponseMeta(m); setTimeout(() => { m.a.x = "timer"; }, 0); undefined',
  meta_changed_before_a_throw: 'const m = { a: { x: 1 } }; nodeRepl.setResponseMeta(m); m.a.x = 2; throw new Error("late")',
  meta_twice_keeps_the_first_place: "nodeRepl.setResponseMeta({ a: 1, b: 1 }); nodeRepl.setResponseMeta({ c: 1, a: 2 }); undefined",
  meta_with_a_getter: "let n = 0; nodeRepl.setResponseMeta({ get a() { return ++n; } }); n = 10; undefined",
  meta_with_a_symbol_and_an_inherited_key: 'const m = Object.create({ inherited: 1 }); m.own = 1; m[Symbol("s")] = 1; Object.defineProperty(m, "hidden", { value: 1 }); nodeRepl.setResponseMeta(m); undefined',
  meta_of_a_class: "class Own { constructor() { this.a = 1; } } nodeRepl.setResponseMeta(new Own()); undefined",
  meta_refused: '[null, undefined, 0, 1, "a", [1], () => 1, Symbol("s")].map((it) => { try { nodeRepl.setResponseMeta(it); return "taken"; } catch (e) { return [e.name, e.message, e instanceof TypeError].join("|"); } }).join("\\n")',
};
const ofImage = {
  image_bytes_changed_after: "const b = new Uint8Array([1, 2, 3]); nodeRepl.emitImage(b); b[0] = 9; undefined",
  image_record_changed_after: 'const i = { base64: "AQID", mimeType: "image/jpeg" }; nodeRepl.emitImage(i); i.base64 = "CQID"; i.mimeType = "image/png"; undefined',
  log_of_an_object_changed_after: "const o = { n: 1 }; console.log(o); o.n = 2; undefined",
};
const ofMerge = {
  merge_alone: `${BRIDGE}${READ}undefined`,
  merge_between_two_metas: `${BRIDGE}nodeRepl.setResponseMeta({ mine: 1, browser_use: "code" }); ${READ}nodeRepl.setResponseMeta({ last: 1, mine: 2, "zcode/browserUse": "code" }); undefined`,
  merge_after_a_surface: `${BRIDGE}nodeRepl.setResponseMeta({ ${SURFACE}: { own: 1, kind: "code" } }); ${READ}undefined`,
  merge_before_a_surface: `${BRIDGE}${READ}nodeRepl.setResponseMeta({ ${SURFACE}: { own: 1, kind: "code" } }); undefined`,
  merge_after_a_surface_that_is_a_list: `${BRIDGE}nodeRepl.setResponseMeta({ ${SURFACE}: [1] }); ${READ}undefined`,
  merge_after_a_surface_that_is_a_text: `${BRIDGE}nodeRepl.setResponseMeta({ ${SURFACE}: "text" }); ${READ}undefined`,
  surface_changed_between_the_call_and_the_merge: `${BRIDGE}const s = { own: 1 }; nodeRepl.setResponseMeta({ ${SURFACE}: s }); s.own = 2; ${READ}undefined`,
  surface_changed_while_the_bridge_waits: `${BRIDGE}const s = { own: 1 }; nodeRepl.setResponseMeta({ ${SURFACE}: s }); const open = bridge.execute("b1", 1, { method: "getState", tabId: "t1" }); s.own = 2; await open; undefined`,
  surface_changed_after_the_merge: `${BRIDGE}const s = { own: 1 }; nodeRepl.setResponseMeta({ ${SURFACE}: s }); ${READ}s.own = 2; undefined`,
  surface_below_the_first_level_changed_after_the_merge: `${BRIDGE}const s = { own: { x: 1 } }; nodeRepl.setResponseMeta({ ${SURFACE}: s }); ${READ}s.own.x = 2; undefined`,
  the_bridges_list_changed_by_the_code: `${BRIDGE}const seen = ${CLOSE}; seen.meta.openTabIds.push("of the code"); seen.meta.currentUrl = "https://changed.test/"; undefined`,
  the_bridges_screenshot_and_the_same_image: `${BRIDGE}const seen = await bridge.execute("b1", 1, { method: "screenshot", tabId: "t1" }); nodeRepl.emitImage({ base64: seen.image.base64 }); undefined`,
  the_bridges_screenshot_changed_by_the_code: `${BRIDGE}const seen = await bridge.execute("b1", 1, { method: "screenshot", tabId: "t1" }); nodeRepl.emitImage({ base64: seen.image.base64 }); seen.image.base64 = "CQID"; undefined`,
  the_bridges_screenshot_changed_to_an_image_of_the_code: `${BRIDGE}const seen = await bridge.execute("b1", 1, { method: "screenshot", tabId: "t1" }); nodeRepl.emitImage({ base64: "CQID" }); seen.image.base64 = "CQID"; undefined`,
};
const VALUES = {
  function: "() => 1",
  symbol: 'Symbol("s")',
  bigint: "5n",
  undefined: "undefined",
  numbers: "[NaN, Infinity, -0, 1e21, 0.1]",
  date: "new Date(0)",
  date_invalid: "new Date(NaN)",
  map: "new Map([[1, 2]])",
  regexp: "/a/g",
  error: 'new Error("e")',
  bytes: "new Uint8Array([1, 2])",
  buffer: "Buffer.from([1, 2])",
  class: "new (class Own { constructor() { this.a = 1; } get b() { return 2; } })()",
  getter: "({ get a() { return 1; } })",
  to_json: '({ a: 1, toJSON: "text" })',
  to_json_function: "({ a: 1, toJSON() { return 2; } })",
  number_keys: '({ b: 1, 2: 1, a: 1, 1: 1, "-1": 1 })',
  hole: "[1, , 3]",
  cycle: "(() => { const o = {}; o.o = o; return o; })()",
  proxy: "new Proxy({ a: 1 }, {})",
  promise: "Promise.resolve(1)",
  url: 'new URL("https://a.test/")',
};
const ofClone = Object.fromEntries(
  Object.entries(VALUES).map(([name, value]) => [
    `clone_${name}`,
    `nodeRepl.setResponseMeta({ before: 1, deep: { v: ${value} } }); console.log("log"); "result"`,
  ]),
);
const FIELDS = `(e) => JSON.stringify({ constructor: e?.constructor?.name, name: e?.name, code: e?.code, message: e?.message, text: String(e), keys: Object.keys(e ?? {}), requireStack: e?.requireStack, isError: e instanceof Error })`;
const NAMES = { bun: "bun", bun_ffi: "bun:ffi", bun_no_such: "bun:no-such", bun_test_path: "bun/test", plain: "no-such-module-of-the-probe", node_no_such: "node:no-such" };
const ofMissing = Object.fromEntries(
  Object.entries(NAMES).flatMap(([name, specifier]) => {
    const quoted = JSON.stringify(specifier);
    return [
      [`require_${name}`, `const told = ${FIELDS}; let seen; try { require(${quoted}); seen = "found"; } catch (e) { seen = told(e); } seen`],
      [`resolve_${name}`, `const told = ${FIELDS}; let seen; try { require.resolve(${quoted}); seen = "found"; } catch (e) { seen = told(e); } seen`],
      [`import_${name}`, `const told = ${FIELDS}; let seen; try { await import(${quoted}); seen = "found"; } catch (e) { seen = told(e); } seen`],
      [`uncaught_import_${name}`, `await import(${quoted})`],
    ];
  }),
);

// ---- the cases under bun ----

const ofBun = {
  typeof_name: "typeof Bun",
  typeof_through_global_this: '[typeof globalThis.Bun, "Bun" in globalThis, Object.getOwnPropertyNames(globalThis).includes("Bun")].join()',
  names_of_the_context: "Object.getOwnPropertyNames(globalThis).sort().join()",
  typeof_through_the_facade: '[typeof process.Bun, process === require("node:process"), typeof require("node:process").Bun, typeof require("process").Bun, "bun" in process.versions].join()',
  typeof_through_import_of_process: '[typeof (await importModule("node:process")).Bun, typeof (await importModule("process")).default.Bun].join()',
  the_contexts_own_function: '[typeof Function("return typeof Bun")(), Function("return typeof Bun")(), (0, eval)("typeof Bun")].join()',
  a_function_of_the_childs_realm: 'setTimeout.constructor("return typeof Bun")()',
  a_class_of_the_childs_realm: 'Buffer.constructor("return typeof Bun")()',
  vm_run_in_this_context: 'require("node:vm").runInThisContext("typeof Bun")',
  vm_run_in_new_context: 'require("node:vm").runInNewContext("typeof Bun")',
  a_module_loader_of_its_own: 'let seen; try { seen = typeof require("node:module").createRequire("/")("bun"); } catch (e) { seen = [e.name, e.code].join(); } seen',
  the_name_in_require: 'let seen; try { seen = typeof require("bun"); } catch (e) { seen = [e.name, e.code].join(); } seen',
  the_name_in_import: 'let seen; try { seen = typeof (await importModule("bun")); } catch (e) { seen = [e.name, e.code].join(); } seen',
  the_loader_after_an_import_inside_eval: `let seen; try { seen = typeof (await eval('import("bun")')); } catch (e) { seen = [e.name, e.code, e.message].join(); } seen`,
};

const rowsOf = (kind, codes, more = {}) =>
  Object.entries(codes).map(([name, code]) => ({ kind, name, code, ...more }));

// ---- the host's client and the browser's broker, scripted ----

const META = {
  browserUse: true,
  backendType: "iab",
  browserId: "b1",
  browserGeneration: 1,
  openTabIds: ["t1"],
  tabId: "t1",
  currentUrl: "https://page.test/",
};
function answerOf(line) {
  const { id, op, command } = JSON.parse(line);
  if (op !== "execute") return { id, ok: false, error: "scripted broker: only execute" };
  const image = command.method === "screenshot" ? { image: { base64: "AQID", mimeType: "image/png" } } : {};
  return { id, ok: true, result: { ok: true, ...image, meta: META, elapsedMs: 1 } };
}

let entry;
let Client;
async function prepare() {
  entry = `${scratch}/server.mjs`;
  const { buildNodeReplHostBundle } = await import(pathToFileURL(`${host}/scripts/build.mjs`).href);
  await buildNodeReplHostBundle({ outfile: entry, cuaHelperBuildId: "" });
  const client = `${built}/node_modules/@modelcontextprotocol/client/dist/index.mjs`;
  ({ Client } = await import(pathToFileURL(client).href));
}

/** One host, one call of `js`; the answer is taken from the wire. */
async function throughHost(code) {
  const broker = createServer((socket) => {
    createInterface({ input: socket }).once("line", (line) => {
      socket.end(`${JSON.stringify(answerOf(line))}\n`);
    });
  });
  const socketPath = `${scratch}/b.sock`;
  await new Promise((done, failed) => broker.once("error", failed).listen(socketPath, done));
  const child = spawn(process.execPath, [entry], {
    cwd: scratch,
    env: {
      HOME: process.env.HOME,
      PATH: "/usr/bin",
      TMPDIR: `${scratch}/tmp`,
      ZCODE_PLUGIN_ROOT: scratch,
      ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET: socketPath,
      ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN: "token-of-the-probe",
    },
    stdio: ["pipe", "pipe", "pipe"],
  });
  const gone = new Promise((done) => child.once("exit", done));
  let stderr = "";
  child.stderr.setEncoding("utf8").on("data", (text) => (stderr += text));
  const wire = new Map();
  let lastCall;
  const transport = {
    async start() {
      createInterface({ input: child.stdout }).on("line", (line) => {
        const message = JSON.parse(line);
        if (message.id !== undefined) wire.set(message.id, message);
        transport.onmessage?.(message);
      });
    },
    async send(message) {
      if (message.method === "tools/call") lastCall = message.id;
      child.stdin.write(`${JSON.stringify(message)}\n`);
    },
    async close() {
      transport.onclose?.();
    },
  };
  const mcp = new Client(
    { name: "node-repl-late-change-probe", version: "0.0.0" },
    { versionNegotiation: { mode: { pin: "2026-07-28" } } },
  );
  let thrown;
  try {
    await mcp.connect(transport);
    const call = {
      name: "js",
      arguments: { code, timeout_ms: 5000 },
      _meta: { "com.zcode/request-context": { session_id: "session-of-the-probe" } },
    };
    await mcp.callTool(call, { timeout: 8_000 }).catch((error) => {
      thrown = `${error.name}: ${error.message}`;
    });
  } finally {
    child.kill("SIGKILL");
  }
  await gone;
  await new Promise((done) => broker.close(done));
  const { result, error } = wire.get(lastCall) ?? {};
  return {
    answer: result ? { result } : error ? { error } : { no_answer_within_ms: 8_000 },
    ...(thrown ? { client_throws: thrown } : {}),
    ...(stderr ? { stderr } : {}),
  };
}

/** The original's session under `bun`; the engine's global is taken out of this realm for the second half. */
async function inSession(code) {
  const { NodeReplSession } = await import(`${packages}/core/src/repl/node-repl-session.ts`);
  const session = new NodeReplSession({ restrictProcess: true });
  const { result, error } = await session.run(code, { syncTimeoutMs: 5000 });
  session.dispose();
  return { answer: error ? { error: { name: error.name, message: error.message } } : { result } };
}

const all = underBun
  ? [
      ...rowsOf("bun", ofBun, { engine: "own_global" }),
      ...rowsOf("bun", ofBun, { engine: "taken_out" }),
    ]
  : [
      ...rowsOf("result", ofResult),
      ...rowsOf("meta", ofMeta),
      ...rowsOf("image", ofImage),
      ...rowsOf("merge", ofMerge),
      ...rowsOf("clone", ofClone),
      ...rowsOf("missing", ofMissing),
    ];
const small = [
  "result_block_changed_after", "meta_second_level_changed_after", "image_bytes_changed_after",
  "merge_between_two_metas", "clone_function", "clone_date", "require_bun", "import_bun", "import_bun_ffi",
  "typeof_name", "a_function_of_the_childs_realm", "a_module_loader_of_its_own",
];
const wanted = all.filter((it) => mode === "record" || small.includes(it.name));

if (!underBun) await prepare();
const rows = [];
let takenOut;
/** Takes the engine's global out of this realm; what the engine allowed goes into the rows. */
function takeOut() {
  const { configurable, writable } = Object.getOwnPropertyDescriptor(globalThis, "Bun") ?? {};
  const deleted = Reflect.deleteProperty(globalThis, "Bun");
  const set = "Bun" in globalThis ? Reflect.set(globalThis, "Bun", undefined) : undefined;
  return { configurable, writable, deleted, set, typeof_after: typeof globalThis.Bun };
}
for (const it of wanted) {
  if (it.engine === "taken_out") it.taken_out = takenOut ??= takeOut();
  const seen = underBun ? await inSession(it.code) : await throughHost(it.code);
  rows.push(masked(asLine({ ...it, ...facts, ...seen })));
}
if (mode === "one") {
  for (const row of rows) {
    const { name, engine, taken_out, answer, client_throws, stderr } = JSON.parse(row);
    const under = engine ? ` (${engine} ${JSON.stringify(taken_out ?? {})})` : "";
    console.log(`${name}${under}: ${JSON.stringify(answer).slice(0, 600)}`);
    if (client_throws || stderr) console.log(`  client ${client_throws}, stderr ${(stderr ?? "").length}`);
  }
} else {
  const out = `${here}/node_repl_late_change_probe.out`;
  const kept = existsSync(out)
    ? readFileSync(out, "utf8").split("\n").filter((line) => line && JSON.parse(line).runtime !== runtime)
    : [];
  const both = runtime === "node" ? [...rows, ...kept] : [...kept, ...rows];
  writeFileSync(out, `${both.join("\n")}\n`);
  console.log(`${runtime}: ${rows.length} rows written, ${kept.length} kept`);
}
process.exit(0);
