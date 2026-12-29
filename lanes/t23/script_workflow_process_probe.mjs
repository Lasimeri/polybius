// Lane t23 run 62: the ORIGINAL's bootstrap/src/app/script-workflow-process.ts (its compiled copy), whole. NO PROGRAM IS
// STARTED: `spawn` is replaced before the original is loaded, and a script of steps plays the child.
// One JSON object per line:
//   {case, input: {args, budgetTotal, body, path}, steps, start, log, answer}
//   A member of `input` that is undefined is not there. The working directory is always /work/project.
//   steps:  ["out", text] | ["err", text] | ["errHex", hex]    a piece of a stream
//           ["end", code]      both streams end, then the child closes with this code (null: by a signal)
//           ["fail", message]  the child is not started
//           ["abort", what]    "none": abort(); "error": abort(new Error("stop it")); "text": abort("a text")
//           ["settle", id]     the held request, or the held event "event", goes on
//           A text is a string or {of, times}.
//   start:  {inherits: the environment is the host's, args: all but the child's text and the payload, payload: its JSON text}
//   log:    in order: ["started"], ["kill"], ["event", event], ["request", request], ["stdin", line]
//   answer: {result: {stderr, value}} | {throws: {name, message, cause}} | "not settled"
//           A text of more than 200 units is {units, bytes, sha256}.
// What a handler does stands in the payload's `plan`: none: it answers `payload.value`; "fail": it throws an Error with
// `payload.text`; "fail with a text": it throws that text; "hold": it waits for its step. A request without a payload
// is answered "no payload".
// The error texts are those of the engine that ran the probe; node 24.14.0 is not measured.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_process_probe.mjs CASE ...   (a small run)
//      the same without a case (the record)
import childProcess from "node:child_process";
import { createHash } from "node:crypto";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import { PassThrough } from "node:stream";
import { fileURLToPath } from "node:url";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_process_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

let current;
childProcess.spawn = (program, args, options) => {
  if (program !== process.execPath || args.length !== 5) throw new Error("another start than the one that is known");
  if (options.cwd !== "/work/project" || options.stdio.join() !== "pipe,pipe,pipe") throw new Error("other options");
  const child = new EventEmitter();
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  child.stdin = { write: (line) => { current.log.push(["stdin", line]); return true; } };
  child.kill = () => { current.log.push(["kill"]); return true; };
  current.child = child;
  current.log.push(["started"]);
  current.start = {
    inherits: options.env === undefined, args: [args[0], args[1], args[3]],
    payload: Buffer.from(args[4], "base64url").toString("utf8"),
  };
  current.text = args[2];
  return child;
};
syncBuiltinESMExports();
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const { SCRIPT_WORKFLOW_CHILD_SOURCE } = await import(`${DIST}/app/script-workflow-child-source.js`);
const { runScriptWorkflowChild } = await import(`${DIST}/app/script-workflow-process.js`);

const line = (message) => ["out", JSON.stringify(message) + "\n"];
const request = (id, payload, type = "agent") => line({ id, kind: "request", payload, type });
const event = (payload, type = "log") => line({ kind: "event", type, payload });
const done = (value) => line({ kind: "complete", ok: true, value });
const failed = (more) => line({ kind: "complete", ok: false, ...more });
const END = ["end", 0];

const CASES = [
  ["a value", [done({ b: 1, a: [true, null] }), END]],
  ["no value", [done(undefined), END]],
  ["a null", [done(null), END]],
  ["arguments and a budget", [done(1), END], { args: { z: 1, a: "\u00e9\u2028" }, budgetTotal: 1000 }],
  ["arguments null and a budget of 0", [done(1), END], { args: null, budgetTotal: 0 }],
  ["an address with signs", [done(1), END], { path: "/work/a b/100%/#1?x=\u00e9'[1].js" }],
  ["a request", [request("req_1", { value: { answer: 42 } }), done(1), END]],
  ["a request without an answer's value", [request("req_1", {}), done(1), END]],
  ["a request answered null", [request("req_1", { value: null }), done(1), END]],
  ["a request that fails", [request("req_1", { plan: "fail", text: "it broke" }), done(1), END]],
  ["a request that fails with an empty text", [request("req_1", { plan: "fail", text: "" }), done(1), END]],
  ["a request that fails with a text", [request("req_1", { plan: "fail with a text", text: "plain" }), done(1), END]],
  ["an answer with U+2028 and U+2029", [request("req_1", { value: "a\\u2028b" }), ["out", '{"id":"req_2","kind":"request","payload":{"value":"a\\u2028b\\u2029c"},"type":"agent"}\n'], done(1), END]],
  ["two requests, answered in the other order", [request("req_1", { plan: "hold", value: 1 }), request("req_2", { plan: "hold", value: 2 }), ["settle", "req_2"], ["settle", "req_1"], done(1), END]],
  ["a held request holds no line up", [request("req_1", { plan: "hold", value: 1 }), event({ message: "later" }), request("req_2", { value: 2 }), ["settle", "req_1"], done(1), END]],
  ["a held event holds no line up", [event({ plan: "hold" }), request("req_1", { value: 1 }), ["settle", "event"], done(1), END]],
  ["events", [event({ message: "one" }), event({ title: "Read" }, "phase"), done(1), END]],
  ["an event that fails", [event({ plan: "fail", text: "no event" }), ["end", null]]],
  ["an event that fails with a text", [event({ plan: "fail with a text", text: "plain" }), ["end", null]]],
  ["an event that fails, then a completion", [event({ plan: "fail", text: "no event" }), done(5), ["end", 0]]],
  ["a completion, then an event that fails", [done(5), event({ plan: "fail", text: "no event" }), ["end", 0]]],
  ["two completions", [done(1), done(2), END]],
  ["a line that is no JSON", [["out", "hello\n"], ["end", null]]],
  ["a line that is no JSON, then a completion", [["out", "hello\n"], done(5), ["end", null]]],
  ["a line that is null", [["out", "null\n"], ["end", null]]],
  ["a line that is a number", [["out", "5\n"], done(1), END]],
  ["a line that is a list", [["out", "[1]\n"], done(1), END]],
  ["a line of another kind", [["out", '{"kind":"other","id":7}\n'], done(1), END]],
  ["a request without an id", [["out", '{"kind":"request","payload":{"value":1},"type":"agent"}\n'], done(1), END]],
  ["blank lines", [["out", "\n  \n\t\r\n"], done(1), END]],
  ["two lines in one piece", [["out", '{"kind":"event","type":"log","payload":1}\n{"kind":"complete","ok":true,"value":2}\n'], END]],
  ["a line in three pieces", [["out", '{"kind":"comp'], ["out", 'lete","ok":true,"val'], ["out", 'ue":2}\n'], END]],
  ["a last line without an end", [["out", '{"kind":"complete","ok":true,"value":2}'], END]],
  ["a line that ends with CR LF", [["out", '{"kind":"complete","ok":true,"value":2}\r\n'], END]],
  ["a completion with a raw U+2028", [["out", '{"kind":"complete","ok":true,"value":"a\u2028b"}\n'], ["end", null]]],
  ["a request with a raw U+2029", [["out", '{"id":"req_1","kind":"request","payload":{"value":"a\u2029b"},"type":"agent"}\n'], done(1), ["end", null]]],
  ["a script that fails", [failed({ error: "the script", stack: "Error: the script\n    at line" }), END]],
  ["a script that fails without a text", [failed({}), END]],
  ["a script that fails with an empty text", [failed({ error: "", stack: "s" }), END]],
  ["a script that fails with a number", [failed({ error: 5 }), END]],
  ["a completion without ok", [["out", '{"kind":"complete","value":1}\n'], END]],
  ["a script that fails, and the error stream", [["err", "a warning\n"], failed({ error: "the script" }), ["end", 1]]],
  ["a value, and the error stream", [["err", "a warning\n"], done(1), END]],
  ["no completion", [END]],
  ["no completion, a code", [["end", 13]]],
  ["no completion, a signal", [["end", null]]],
  ["no completion, the error stream", [["err", "it "], ["err", "broke\n"], ["end", 1]]],
  ["a value, then a code", [done(1), ["end", 3]]],
  ["a value, then a signal", [done(1), ["end", null]]],
  ["a value, then a code, and the error stream", [["err", "broken"], done(1), ["end", 3]]],
  ["an error stream of 65536 bytes", [["err", { of: "a", times: 65535 }], ["err", "b"], done(1), END]],
  ["an error stream of 65537 bytes", [["err", "b"], ["err", { of: "a", times: 65536 }], done(1), END]],
  ["an error stream of 40000 letters of two bytes", [["err", { of: "\u00e9", times: 40000 }], done(1), END]],
  ["an error stream of 70000 letters of two bytes", [["err", { of: "\u00e9", times: 70000 }], done(1), END]],
  ["a letter cut in the error stream", [["errHex", "61c3"], ["errHex", "a962"], done(1), END]],
  ["not started", [["fail", "spawn PROGRAM ENOENT"]]],
  ["cancelled while it runs", [["abort", "none"], ["end", null]]],
  ["cancelled with an error", [["abort", "error"], ["end", null]]],
  ["cancelled with a text", [["abort", "text"], ["end", null]]],
  ["cancelled behind the completion", [done(1), ["abort", "error"], END]],
  ["cancelled, then a request", [["abort", "error"], request("req_1", { value: 1 }), ["end", null]]],
  ["cancelled with a request open", [request("req_1", { plan: "hold", value: 1 }), ["abort", "error"], ["end", null]]],
  ["cancelled before the start", [done(1), END], { cancelled: true }],
  ["a request open at the end", [request("req_1", { plan: "hold", value: 1 }), done(1), END]],
];

const text = (value) => (typeof value === "string" ? value : value.of.repeat(value.times));
const told = (value) => {
  if (typeof value !== "string" || value.length <= 200) return value;
  return {
    units: value.length, bytes: Buffer.byteLength(value, "utf8"),
    sha256: createHash("sha256").update(value, "utf8").digest("hex"),
  };
};
const tick = async () => { for (let n = 0; n < 8; n += 1) await new Promise((resolve) => setImmediate(resolve)); };

async function play([name, steps, more = {}]) {
  const { cancelled, path = "/work/project/a.js", ...input } = more;
  const held = new Map();
  const log = [];
  current = { log };
  const controller = new AbortController();
  if (cancelled) controller.abort(new Error("stop it"));
  const handler = (kind) => async (message) => {
    log.push([kind, structuredClone(message)]);
    const { plan, text: words, value } = message.payload ?? { value: "no payload" };
    if (plan === "fail") throw new Error(words);
    if (plan === "fail with a text") throw words;
    if (plan === "hold") await new Promise((resolve) => held.set(kind === "event" ? "event" : message.id, resolve));
    return value;
  };
  const running = runScriptWorkflowChild({
    ...input, document: { body: "return 1;", path }, handleEvent: handler("event"), handleRequest: handler("request"),
    signal: controller.signal, workingDirectory: "/work/project",
  }).then(
    ({ stderr, value, ...rest }) => {
      if (Object.keys(rest).length) throw new Error("another member in the result");
      return { result: { stderr: told(stderr), value } };
    },
    (error) => ({ throws: { name: error.name, message: told(error.message), cause: error.cause } }),
  );
  await tick();
  const { child } = current;
  for (const [kind, value] of steps) {
    if (kind === "out") child.stdout.write(text(value));
    else if (kind === "err") child.stderr.write(text(value));
    else if (kind === "errHex") child.stderr.write(Buffer.from(value, "hex"));
    else if (kind === "settle") held.get(value)();
    else if (kind === "fail") child.emit("error", new Error(value));
    else if (kind === "abort") controller.abort(...(value === "none" ? [] : [value === "error" ? new Error("stop it") : "a text"]));
    else if (kind === "end") {
      child.stdout.end();
      child.stderr.end();
      await tick();
      child.emit("close", value);
    } else throw new Error(`an unknown step: ${kind}`);
    await tick();
  }
  let timer;
  const limit = new Promise((resolve) => { timer = setTimeout(resolve, 1000, "not settled"); });
  const answer = await Promise.race([running, limit]);
  clearTimeout(timer);
  if (current.text !== SCRIPT_WORKFLOW_CHILD_SOURCE) throw new Error("another text for the child");
  return { case: name, input: { ...more, body: "return 1;", path }, steps, start: current.start, log, answer };
}

const ROWS = [];
for (const one of CASES) if (!only.length || only.includes(one[0])) ROWS.push(await play(one));
const ascii = (value) => value.replace(/[^\x20-\x7e\n]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
if (only.length) {
  for (const { case: name, start, log, answer } of ROWS) {
    console.log(ascii(JSON.stringify({ name, payload: start.payload, log, answer })).slice(0, 700));
  }
} else {
  const plain = ROWS.find((row) => row.case === "a request");
  const kinds = plain.log.map(([kind]) => kind).join();
  if (kinds !== "started,request,stdin") throw new Error("the double did not take hold");
  const record = ROWS.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
  if (/1TB-NVMe|home/.test(record)) throw new Error("a fact of the machine in a row");
  fs.writeFileSync(OUT, record);
  console.log(`${ROWS.length} rows, ${ROWS.filter((row) => row.answer === "not settled").length} not settled`);
}
