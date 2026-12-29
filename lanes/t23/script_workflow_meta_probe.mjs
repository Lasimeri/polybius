// Lane t23 run 61: the ORIGINAL's bootstrap/src/app/script-workflow-meta.ts (its compiled copy), whole, with a
// double in the place of node:child_process. NO PROGRAM IS STARTED.
// One JSON object per line:
//   evaluator  {source, options}: the text that the child runs, and the options it is started with
//   read       {case, path, script, truncated, fails, child, log, answer}: readWorkflowScriptDocument
//              child: {stdout: [[text, times], ...], stderr: [...], code, waits, error}. `split`: the first chunk of
//              stdout is cut at that BYTE into two. `waits`: it ends only when it is killed, with no exit code.
//              log:   {read: the request without its trace, trace: it is the one given} | {spawn: "the host's
//                     program", own arguments} | {limit: ms} | {stdin} | {killed}
//              answer: {body, hash, meta, path, sameContent} | {throws: {name, message}}
//   hash       {case, value, text, answer}: stableHash(value); `text` is what was hashed
//   undefined  {case, value, text, answer}: the same, where the text "(undefined)" in `value` stands for undefined;
//              text null and answer {throws} where nothing was hashed
// The timer of the time limit is a double: it fires at once where the child waits, and never else.
// Every script and every text is invented; ASCII; the error texts of the engine are node's.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_meta_probe.mjs CASE ...   (a small run)
//      HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_meta_probe.mjs            (the record)
import childProcess from "node:child_process";
import crypto from "node:crypto";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import { fileURLToPath } from "node:url";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_meta_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

let log = [];
let plan;
let started;
const chunks = (list = []) => list.map(([text, times = 1]) => Buffer.from(text.repeat(times), "utf8"));
for (const name of ["spawn", "spawnSync", "exec", "execSync", "execFile", "execFileSync", "fork"]) {
  childProcess[name] = () => { throw new Error("no program is started"); };
}
childProcess.spawn = (program, args, options) => {
  if (program !== process.execPath) throw new Error("another program");
  started = { source: args.at(-1), options };
  log.push({ spawn: "the host's program", args: args.slice(0, -1) });
  const child = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stderr = new EventEmitter();
  child.kill = () => {
    log.push({ killed: true });
    if (plan.waits) setImmediate(() => child.emit("close", null));
    return true;
  };
  child.stdin = {
    end(text) {
      log.push({ stdin: text });
      setImmediate(() => {
        if (plan.error) return void child.emit("error", Object.assign(new Error(plan.error), { code: "ENOENT" }));
        let out = chunks(plan.stdout);
        if (plan.split) out = [out[0].subarray(0, plan.split), out[0].subarray(plan.split), ...out.slice(1)];
        for (const chunk of out) child.stdout.emit("data", chunk);
        for (const chunk of chunks(plan.stderr)) child.stderr.emit("data", chunk);
        if (!plan.waits) child.emit("close", plan.code === undefined ? 0 : plan.code);
      });
    },
  };
  return child;
};
let hashed;
const realHash = crypto.createHash;
crypto.createHash = (algorithm) => {
  const hash = realHash(algorithm);
  return {
    update(text) { hashed = text; hash.update(text); return this; },
    digest: (form) => hash.digest(form),
  };
};
syncBuiltinESMExports();
globalThis.fetch = () => { throw new Error("no network"); };

await import("./node_ts_hooks.mjs");
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const { readWorkflowScriptDocument, stableHash } = await import(`${DIST}/app/script-workflow-meta.js`);

const realTimeout = globalThis.setTimeout;
process.cwd = () => "/work/project";
const TRACE = { traceId: "trace_a", spanId: "span_a" };
const META = { description: "Reads a change", name: "review" };
const says = (value) => ({ stdout: [[JSON.stringify({ ok: true, value })]] });
const GOOD = says(META);
const PLAIN = "export const meta = { name: \"review\" };\nreturn 1;\n";
const CASES = [];
const read = (name, script, child = GOOD, more = {}) => CASES.push({ kind: "read", case: name, path: "/work/a.js", script, child, ...more });

// The cut.
read("plain", PLAIN);
read("no semicolon", "export const meta = { a: 1 }\nreturn 1;");
read("nothing behind it", "export const meta = { a: 1 }");
read("two semicolons", "export const meta = {};;  x");
read("semicolon on the next line", "export const meta = {}\n\n  ;\n\n  x");
read("blanks in the head", "export\n const\tmeta\n=\n\n{ a: 1 };x");
read("no blanks at the equals sign", "export const meta={};x");
read("the head stands in a comment first", "// export const meta = {b}\nexport const meta = {a};x");
read("a word before export", "reexport const meta = {};x");
read("text before it", "import x from \"y\";\nexport const meta = {};x");
read("empty script", "");
read("no meta", "return 1;");
read("another name", "export const metadata = {};");
read("a type annotation", "export const meta: Meta = {};");
read("a list", "export const meta = [];");
read("a comment before the brace", "export const meta = /* a */ {};");
read("nothing behind the equals sign", "export const meta =");
read("only blanks behind the equals sign", "export const meta =  \n ");
read("not closed", "export const meta = { a: { b: 1 }");
read("nested", "export const meta = { a: { b: { } }, c: {} };x }");
read("braces in three quotes", "export const meta = { a: '}', b: \"}\", c: `}` };x");
read("other quotes in a quote", "export const meta = { a: '\"}`', b: \"'}`\" };x");
read("escaped quotes", "export const meta = { a: '\\'}', b: \"\\\"}\", c: '\\\\' };x");
read("a text not closed", "export const meta = { a: 'b };x");
read("a text that ends in a backslash", "export const meta = { a: 'b\\");
read("a text over two lines", "export const meta = { a: 'b\n}' };x");
read("a template within a template", "export const meta = { a: `${`}`}` };x");
read("a line comment", "export const meta = { // } '\n a: 1 };x");
read("a line comment to the end", "export const meta = { // }");
read("a line comment with a carriage return", "export const meta = { // }\r a };x\n}y");
read("a block comment", "export const meta = { /* } ' \n */ a: 1 };x");
read("a block comment not closed", "export const meta = { /* };x");
read("a block comment of three signs", "export const meta = { /*/ } */ };x");
read("a slash alone", "export const meta = { a: 4 / 2 };x");
read("an expression with a brace", "export const meta = { a: /}/ };x");
read("a brace closed too early", "export const meta = {}}x");
read("blanks beyond ASCII", "export\u00a0const\u2003meta\ufeff=\u2028{}\u3000;\u2029\ufeffx\u00a0");
read("the next line sign is no blank", "export const meta = {}\u0085;x");
read("the next line sign before the brace", "export const meta =\u0085{};x");
read("a mark at the start", "\ufeffexport const meta = {};x");
read("letters beyond ASCII", "export const meta = { a: '\u{10400}\u00e9' };'\u{10400}\u00e9'");

// The path and the reader.
read("a relative path", PLAIN, GOOD, { path: "flows/a.js" });
read("a path with dots", PLAIN, GOOD, { path: "/work/./x/../a.js/" });
read("a relative path upwards", PLAIN, GOOD, { path: "../a.js" });
read("cut by the reader", PLAIN, GOOD, { truncated: true });
read("cut by the reader, relative", PLAIN, GOOD, { truncated: true, path: "a.js" });
read("the reader fails", PLAIN, GOOD, { fails: "cannot be read" });

// The value.
const PHASES = [{ title: "a", detail: "b", model: "c" }, { title: "d" }];
read("a whole value", PLAIN, says({ whenToUse: "often", phases: PHASES, name: "n", description: "d" }));
read("no name", PLAIN, says({ description: "d" }));
read("empty texts", PLAIN, says({ description: "", name: "", whenToUse: "" }));
read("an unknown key", PLAIN, says({ ...META, more: 1 }));
read("two phases of one title", PLAIN, says({ ...META, phases: [{ title: "a" }, { title: "a" }] }));
read("a phase with an unknown key", PLAIN, says({ ...META, phases: [{ title: "a", more: 1 }] }));
read("a name of another kind", PLAIN, says({ ...META, name: 1 }));
read("phases null", PLAIN, says({ ...META, phases: null }));
read("null", PLAIN, says(null));
read("a list as the value", PLAIN, says([]));
read("no value", PLAIN, { stdout: [["{\"ok\":true}"]] });

// The child.
const ends = (name, child) => read(name, PLAIN, child);
const TEXT = JSON.stringify({ ok: true, value: { description: "d\u00e9", name: "n" } });
ends("cut within a letter", { stdout: [[TEXT]], split: TEXT.indexOf("\u00e9") + 1 });
ends("an error stream beside a good end", { ...GOOD, stderr: [["a warning"]] });
ends("refused with a text", { stdout: [[JSON.stringify({ ok: false, error: "x is not defined" })]] });
ends("refused with an empty text", { stdout: [["{\"ok\":false,\"error\":\"\"}"]] });
ends("refused without a text", { stdout: [["{\"ok\":false}"]] });
ends("no word of the end", { stdout: [["{}"]] });
ends("ok is a number", { stdout: [[JSON.stringify({ ok: 1, value: META })]] });
ends("ok is an empty text", { stdout: [[JSON.stringify({ ok: "", value: META })]] });
ends("the error is a number", { stdout: [["{\"ok\":false,\"error\":7}"]] });
ends("output is null", { stdout: [["null"]] });
ends("output is a number", { stdout: [["7"]] });
ends("no output", {});
ends("output is no JSON", { stdout: [["printed"], [JSON.stringify({ ok: true, value: META })]] });
ends("exit code and an error text", { code: 1, stderr: [["  first\n"], ["second \n"]] });
ends("exit code alone", { code: 3 });
ends("exit code and blanks", { code: 1, stderr: [[" \n"]] });
ends("exit code and a good output", { ...GOOD, code: 1 });
ends("a signal", { code: null, waits: false, signal: true });
ends("cannot be started", { error: "spawn ENOENT" });
ends("the limit of time", { waits: true });
ends("the limit of time and an error text", { waits: true, stderr: [["busy"]] });
ends("the limit of time and a good output", { ...GOOD, waits: true });
const FILL = 1024 * 1024 - JSON.stringify({ ok: true, value: META }).length;
ends("output at its limit", { stdout: [[JSON.stringify({ ok: true, value: META })], [" ", FILL]] });
ends("output above its limit, a whole text first", { stdout: [[JSON.stringify({ ok: true, value: META })], [" ", FILL + 1]] });
ends("output above its limit in one piece", { stdout: [["x", 1024 * 1024 + 1]] });
ends("an error text above the output's limit", { code: 1, stderr: [["x", 1024 * 1024 + 1]] });

// The hash.
const hash = (name, value) => CASES.push({ kind: "hash", case: name, value });
hash("a text", "abc");
hash("an empty text", "");
hash("a text beyond ASCII", "\u00e9\u{10400}");
hash("a text that looks like JSON", "{\"b\":1,\"a\":2}");
hash("null", null);
hash("true", true);
hash("a number", 12);
hash("numbers", [0, -0, 1.5, 1e21, 1e-7, 100000000000000000000, -3, 0.1]);
hash("an empty list", []);
hash("an empty object", {});
hash("keys sorted", { b: 1, a: { d: [], c: null } });
hash("keys of digits", { 10: "a", 9: "b", 1: "c", a: "d" });
hash("capitals and signs", { b: 1, B: 2, _: 3, "": 4, "a b": 5, a: 6 });
hash("keys by UTF-16 units", { "\uffee": 1, "\u{10400}": 2, "\u00e9": 3, z: 4 });
hash("texts escaped", { "a\"\\\n": "\u0001\t\u2028/\u007f" });
hash("objects in a list", [{ b: 1, a: 2 }, [3, [4]], "x"]);
const U = "(undefined)";
const absent = (name, value) => CASES.push({ kind: "undefined", case: name, value });
absent("the runtime's own form with a phase", { prompt: "p", phase: "a", opts: {} });
absent("the runtime's own form without a phase", { prompt: "p", phase: U, opts: {} });
absent("a member", { b: 1, a: U });
absent("the only member", { a: U });
absent("an item", [1, U, 2]);
absent("the only item", [U]);
absent("the last item", [1, U]);
absent("a member within a member", { a: { c: U, b: 1 } });
absent("an item within a list", [[U], [U, U]]);
absent("a member within a list", [{ a: U }]);
absent("an item within a member", { a: [U, null] });
absent("at the top", U);

const real = (value) => {
  if (value === U) return undefined;
  if (Array.isArray(value)) return value.map(real);
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, real(item)]));
};
const ROWS = [];
for (const row of CASES) {
  if (only.length && !only.includes(row.case)) continue;
  if (ROWS.some((other) => other.kind === row.kind && other.case === row.case)) throw new Error(`twice: ${row.case}`);
  if (row.kind !== "read") {
    hashed = undefined;
    let answer;
    try {
      answer = stableHash(row.kind === "hash" ? row.value : real(row.value));
    } catch (error) {
      answer = { throws: { name: error.name, message: error.message } };
    }
    ROWS.push({ ...row, text: hashed ?? null, answer });
    continue;
  }
  const { kind, case: name, path, script, child, truncated = false, fails } = row;
  log = [];
  plan = child;
  globalThis.setTimeout = (run, ms) => {
    log.push({ limit: ms });
    if (plan.waits) realTimeout(run, 20);
    return undefined;
  };
  const fileSystemPort = {
    async readTextFile({ trace, ...request }) {
      log.push({ read: request, trace: trace === TRACE });
      if (fails) throw new Error(fails);
      return { content: script, truncated };
    },
  };
  let answer;
  try {
    const { content, ...document } = await readWorkflowScriptDocument({ fileSystemPort, scriptPath: path, traceContext: TRACE });
    answer = { ...document, sameContent: content === script };
  } catch (error) {
    answer = { throws: { name: error.name, message: error.message } };
  }
  globalThis.setTimeout = realTimeout;
  ROWS.push({ kind, case: name, path, script, truncated, ...(fails ? { fails } : {}), child, log, answer });
  // The double has taken hold: a script with a whole literal reaches it once, with the limit and the input.
  if (name === "plain" && (log.filter((it) => it.spawn).length !== 1 || !log.some((it) => it.stdin) || !log.some((it) => it.limit))) {
    throw new Error("the double was not asked");
  }
}
if (started) ROWS.unshift({ kind: "evaluator", case: "evaluator", node: process.versions.node, ...started });
// An error text of the row above the output's limit is a mebibyte of one letter: its length stands for it.
for (const { answer } of ROWS) {
  const text = answer?.throws?.message;
  if (text?.length > 100_000) answer.throws.message = { letter: text[0], times: text.length };
}
const json = (value) => JSON.stringify(value);
const text = ROWS.map((row) => `${json(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`).join("");
if (/1TB|home/i.test(text)) throw new Error("a fact of this machine");
if (only.length) {
  for (const { kind, log: told, answer, text: said } of ROWS) {
    if (kind !== "evaluator") console.log(json({ kind, told, said, answer }).slice(0, 700));
  }
} else {
  fs.writeFileSync(OUT, text);
  const asked = ROWS.filter((row) => row.log?.some((it) => it.spawn)).length;
  console.log(`${ROWS.length} rows, the double asked in ${asked}, longest row ${Math.max(...text.split("\n").map((line) => line.length))}`);
}
