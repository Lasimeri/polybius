// Lane t18, step 4: what packages/core/src/repl/node-repl-runtime-helpers.ts of the ORIGINAL gives the
// model's code, under node. Kinds:
//   facade  `process` as the code sees it in the original's host: names, order, types, freezing, the host's
//           `argv`, `execArgv` and `pid`; what `require` carries (through the host's worker)
//   text    the text of a value as the result of a run (stringifyReplResult)
//   log     the same value through console.log, beside a text
//   error   the fields of what the code throws (normalizeReplError)
// `text`, `log` and `error` run the bundle's own executor in this process, because the client is not told
// the name of an error. A row holds no stack, only its first line, and no path (SCRATCH, ORIGINAL, PROJECT).
// The original pins node 24.14.0; that version is NOT measured.
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_helpers_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_helpers_probe");
const record = process.argv[2] === "record";
const { entry, call, masked, hostVersion } = await originalHost("node_repl_helpers");

const FACADE = {
  names: "JSON.stringify(Object.keys(process))",
  types: "JSON.stringify(Object.entries(process).map(([name, value]) => [name, Array.isArray(value) ? 'array' : typeof value]))",
  frozen: "JSON.stringify([['process', Object.isFrozen(process)], ...Object.entries(process).map(([name, value]) => [name, Object.isFrozen(value)])])",
  argv: "JSON.stringify(process.argv)",
  exec_argv: "JSON.stringify(process.execArgv)",
  pid: "String(process.pid)",
  names_that_are_missing: "JSON.stringify(['exit', 'stdout', 'stdin', 'stderr', 'on', 'kill', 'exitCode', 'title'].map((name) => typeof process[name]))",
  a_write: "try { process.argv = 1; } catch (e) { console.log(e.name); } Array.isArray(process.argv)",
  prototype: "String(Object.getPrototypeOf(process) === Object.prototype)",
  cwd_is_the_one_of_node_repl: "process.cwd() === nodeRepl.cwd",
  require_gives_the_facade: 'JSON.stringify([require("process") === process, require("node:process") === process, Object.keys(await import("process")).length, (await import("node:process")).default === process])',
  import_of_process_names: 'JSON.stringify(Object.keys(await import("node:process")))',
  require_carries: "JSON.stringify([typeof require, require.name, require.length, Object.keys(require), typeof require.resolve, typeof require.main, require.cache === require('node:module')._cache])",
  resolve_of_process: "JSON.stringify([require.resolve('process'), require.resolve('node:process')])",
};
const VALUES = {
  undefined: "undefined", null: "null", true: "true", number: "1.5", minus_zero: "-0", nan: "NaN",
  infinity: "Infinity", big: "1e21", bigint: "5n", symbol: 'Symbol("s")', empty_text: '""',
  text: '"a\\nb"', object: "({ a: 1, b: { c: [1, 2] } })", empty_object: "({})", empty_array: "[]",
  array: "[1, undefined, null, NaN, () => 1]", number_keys: "({ b: 1, 1: 1, 0: 1 })",
  function: "(a) => a + 1", class: "class Own { a = 1 }", date: "new Date(0)", regexp: "/a/g",
  map: "new Map([[1, 2]])", set: "new Set([1])", error: 'new TypeError("t")',
  cycle: "(() => { const o = {}; o.o = o; return o; })()", bigint_inside: "({ a: 5n })",
  bytes: "new Uint8Array([1, 2, 255])", no_bytes: "new Uint8Array(0)", buffer: "Buffer.from([1, 2])",
  floats: "new Float32Array([1.5, 2])", many_bytes: "new Uint8Array(150)",
  data_view: "new DataView(new ArrayBuffer(2))", array_buffer: "new ArrayBuffer(2)",
  to_json: "({ toJSON: () => 5 })", to_json_undefined: "({ toJSON: () => undefined })",
  to_json_throws: '({ toJSON() { throw new Error("no"); } })', promise: "[Promise.resolve(1)]",
  null_prototype_cycle: "(() => { const o = Object.create(null); o.o = o; return o; })()",
};
const THROWN = {
  error: 'throw new Error("boom")', type_error: 'throw new TypeError("t")', range: "new Array(-1)",
  own_class: 'class Own extends Error { constructor(m) { super(m); this.name = "Own"; } } throw new Own("m")',
  reference: "noSuchName", syntax: "let let = 1", text: 'throw "text"', number: "throw 5",
  null: "throw null", undefined: "throw undefined", object: "throw { a: 1 }", list: "throw [1, 2]",
  shaped: 'throw { name: "N", message: "M", stack: "S\\nT" }', shaped_wrong: "throw { name: 1, message: 2, stack: 3 }",
  function: "throw () => 1", symbol: 'throw Symbol("s")', after_an_await: 'await 0; throw new RangeError("later")',
  with_a_cause: 'throw new Error("outer", { cause: new Error("inner") })', empty_message: "throw new Error()",
  null_prototype: "throw Object.create(null)",
};

const cases = [
  ...Object.entries(FACADE).map(([name, code]) => ({ kind: "facade", name, code })),
  ...Object.entries(VALUES).map(([name, value]) => ({ kind: "text", name, code: `return ${value}` })),
  ...Object.entries(VALUES).map(([name, value]) => ({ kind: "log", name, code: `console.log("a", ${value}); return undefined` })),
  ...Object.entries(THROWN).map(([name, code]) => ({ kind: "error", name, code })),
];
const small = ["facade names", "facade pid", "text object", "log bytes", "error shaped_wrong", "error reference"];

const { createInProcessNodeReplExecutor } = await import(pathToFileURL(entry).href);
async function direct(code) {
  const seen = await createInProcessNodeReplExecutor()({
    code,
    requestMeta: {},
    signal: new AbortController().signal,
    syncTimeoutMs: 5_000,
  }).catch((error) => ({ rejected: `${error.name}: ${error.message}` }));
  if (seen.rejected) return { the_run_itself_rejects: seen.rejected };
  const { stack, ...error } = seen.error ?? {};
  return {
    has_result: seen.result !== undefined,
    ...(seen.result === undefined ? {} : { result: seen.result }),
    logs: seen.logs,
    ...(seen.error ? { error, stack: typeof stack, stack_begins: String(stack).split("\n")[0] } : {}),
  };
}

const rows = [];
for (const it of cases) {
  if (!record && !small.includes(`${it.kind} ${it.name}`)) continue;
  let seen;
  if (it.kind === "facade") {
    const { pid, answer, stderr } = await call(it.code);
    const text = answer.result?.content?.[0]?.text;
    seen = it.name === "pid"
      ? { is_the_pid_of_the_host: text === `=> ${pid}` }
      : { answer: text ?? answer, ...(stderr ? { stderr } : {}) };
  } else {
    seen = await direct(it.code);
  }
  const facts = { runtime: "node", runtime_version: process.versions.node, host_version: hostVersion };
  rows.push(masked(asLine({ ...it, ...seen, ...facts, not_measured: "node 24.14.0" })));
}
if (record) {
  writeFileSync(`${here}/node_repl_helpers_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { kind, name, code: _, runtime: _r, runtime_version: _v, host_version: _h, not_measured: _n, ...seen } = JSON.parse(row);
    console.log(`${kind} ${name}: ${JSON.stringify(seen).slice(0, 400)}`);
  }
}
process.exit(0);
