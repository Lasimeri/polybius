// Lane t23 run 62: the ORIGINAL's bootstrap/src/app/script-workflow-child-source.ts: its one constant, and what that text
// writes and reads. NO PROGRAM IS STARTED: the text runs inside this process, in a vm context of its own, with doubles
// in the place of `process` and of its three streams.
// One JSON object per line:
//   {type: "text", way, utf16, bytes, sha256}
//   {type: "run", case, way, payload, sent, wrote, errors, end}
//     payload: the object that the host would hand in
//     sent:    the lines given to the text's standard input after its payload, in order
//     wrote:   the lines of its standard output, whole, in order; the value of a member `stack` is the word STACK
//     errors:  the first line of each write to its error stream
//     end:     "settled" | "not settled" (within the limit) | {throws: message}
// The error texts are those of the engine that ran the probe; node 24.14.0 is not measured.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node --no-warnings --experimental-vm-modules PROBE CASE ...  (a small run)
//      the same without a case (the record)
import { createHash } from "node:crypto";
import fs from "node:fs";
import { PassThrough, Writable } from "node:stream";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_child_source_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

const ROOT = "/path/to/polybius-dev";
const PLACE = "apps/zcode-cli/packages/bootstrap";
const { SCRIPT_WORKFLOW_CHILD_SOURCE: ORIGINAL } = await import(
  `${ROOT}/ref/ZCodium-build/${PLACE}/dist/app/script-workflow-child-source.js`
);
const typescript = fs.readFileSync(`${ROOT}/Source_Examples/ZCodium/${PLACE}/src/app/script-workflow-child-source.ts`, "utf8");
if (typescript !== "export const SCRIPT_WORKFLOW_CHILD_SOURCE = String.raw`" + ORIGINAL + "`;\n") {
  throw new Error("the compiled constant is not the source's");
}

// Each way: the text, and where its payload is given.
// The port's text is the original's with two changes: the payload is the first line of standard input.
const once = (text, from, to) => {
  if (text.split(from).length !== 2) throw new Error("a change that does not stand once");
  return text.replace(from, () => to);
};
const READER = "const reader = createInterface({ input: nodeProcess.stdin });\n";
const ON_COMMAND_LINE =
  'const payload = JSON.parse(Buffer.from(nodeProcess.argv.at(-1), "base64url").toString("utf8"));\n';
const ON_STANDARD_INPUT =
  'const payload = JSON.parse(Buffer.from(await new Promise((resolve) => reader.once("line", resolve)), "base64url").toString("utf8"));\n';
const PORT = once(once(ORIGINAL, ON_COMMAND_LINE, ""), READER, READER + ON_STANDARD_INPUT);
const WAYS = [
  { name: "original", text: ORIGINAL, onCommandLine: true },
  { name: "port", text: PORT, onCommandLine: false },
];

const ok = (id, value) => JSON.stringify({ kind: "response", id, ok: true, value });
const agentOk = (request, value = "done " + request.payload.prompt, total = 5) =>
  [ok(request.id, { stats: { tokens: { total } }, value })];
const no = (id, error) => [JSON.stringify({ kind: "response", id, ok: false, error })];

// [name, payload, the lines that answer a request (request, every request so far)]
const CASES = [
  ["a value", { args: { a: 1 }, budgetTotal: 9, scriptBody: "return { args, total: budget.total };" }],
  ["no value", { scriptBody: "" }],
  ["no budget", { scriptBody: "return [budget.total, budget.spent(), budget.remaining() === Infinity, args === undefined];" }],
  ["a budget that is spent", { budgetTotal: 9, scriptBody: "const all = []; for (const p of ['a', 'b', 'c']) { await agent(p); all.push([budget.spent(), budget.remaining()]); } return all;" }, (r) => agentOk(r)],
  ["log and phase", { scriptBody: "log('one'); phase('Read'); log({}); phase(7); log(undefined); return null;" }],
  ["an agent", { scriptBody: "return agent('a prompt');" }, (r) => agentOk(r)],
  ["an agent with options in a phase", { scriptBody: "phase('Read'); return [await agent('p', { label: 'l', schema: { type: 'object' } }), await agent('q', { phase: 'Other' })];" }, (r) => agentOk(r)],
  ["an agent whose answer is null", { scriptBody: "return [await agent('p') === undefined, budget.spent()];" }, (r) => [ok(r.id, null)]],
  ["an agent that fails", { scriptBody: "return agent('p');" }, (r) => no(r.id, "it broke")],
  ["an agent that fails without a text", { scriptBody: "return agent('p');" }, (r) => no(r.id, "")],
  ["a workflow", { scriptBody: "return workflow('other', { n: 1 });" }, (r) => [ok(r.id, { b: 1, a: [true] })]],
  ["parallel, answered in the other order", { scriptBody: "return parallel([() => agent('a'), () => agent('b')]);" }, (r, all) => all.length === 2 ? [...agentOk(all[1]), ...agentOk(all[0])] : []],
  ["parallel with one that fails", { scriptBody: "return parallel([() => agent('a'), () => { throw new Error('x'); }, 5]);" }, (r) => agentOk(r)],
  ["parallel without a list", { scriptBody: "return parallel(5);" }],
  ["a pipeline of two stages", { scriptBody: "return pipeline(['x', 'y'], (p, item, index) => agent(p + item + index), (p) => agent(p));" }, (r) => agentOk(r)],
  ["pipeline without a list", { scriptBody: "return pipeline('x');" }],
  ["an error", { scriptBody: "throw new Error('the script');" }],
  ["an error that is no Error", { scriptBody: "throw 'a text';" }],
  ["a body that does not parse", { scriptBody: "return (;" }],
  ["a value that JSON refuses", { scriptBody: "return 1n;" }],
  ["the clock is refused", { scriptBody: "return Date.now();" }],
  ["a date without arguments is refused", { scriptBody: "return new Date();" }],
  ["a random number is refused", { scriptBody: "return Math.random();" }],
  ["the process is hidden", { scriptBody: "return typeof process;" }],
  ["the console", { scriptBody: "console.log('to the user'); console.error('too'); return 1;" }],
  ["lines that are passed over", { scriptBody: "return agent('p');" }, (r) => ["", "  ", "{}", JSON.stringify({ kind: "event", id: r.id }), ok("req_99", 1), "no json", ...agentOk(r)]],
  ["an answer that is given twice", { scriptBody: "return agent('p');" }, (r) => [...agentOk(r, 1), ...agentOk(r, 2)]],
  ["an answer with a raw U+2028", { scriptBody: "return agent('p');" }, (r) => agentOk(r, "a\u2028b")],
  ["an answer with a raw U+2029", { scriptBody: "return agent('p');" }, (r) => agentOk(r, "a\u2029b")],
  ["an answer with an escaped U+2028", { scriptBody: "return agent('p');" }, (r) => agentOk(r, "a\u2028b").map((line) => line.replaceAll("\u2028", "\\u2028"))],
  ["a body with U+2028 and U+2029", { args: "a\u2028b\u2029c", scriptBody: "return [args, '\u2028'.length, '\u2029'.length];" }],
  ["a body of 200000 units", { scriptBody: "/*" + "a".repeat(199978) + "*/ return args;", args: 1 }],
];

async function run(way, payload, answers = () => []) {
  const wrote = [];
  const errors = [];
  const sent = [];
  const requests = [];
  const stdin = new PassThrough();
  const encoded = Buffer.from(JSON.stringify(payload), "utf8").toString("base64url");
  const stdout = {
    write(text) {
      if (!text.endsWith("\n")) throw new Error("a write that is no line");
      const message = JSON.parse(text);
      if (message.stack !== undefined) message.stack = "STACK";
      wrote.push(JSON.stringify(message));
      if (message.kind !== "request") return true;
      requests.push(message);
      // As from another process: never inside the text's own write, where its waiter does not stand yet.
      const lines = answers(message, requests);
      setImmediate(() => {
        for (const line of lines) {
          sent.push(line);
          stdin.write(line + "\n");
        }
      });
      return true;
    },
  };
  const stderr = new Writable({
    write(chunk, _encoding, done) {
      errors.push(chunk.toString("utf8").split("\n")[0]);
      done();
    },
  });
  const argv = ["node", ...(way.onCommandLine ? [encoded] : [])];
  const context = vm.createContext({ Buffer, process: { argv, stderr, stdin, stdout } });
  const module = new vm.SourceTextModule(way.text, { context, identifier: "child" });
  await module.link(async (specifier) => {
    const real = await import(specifier);
    const names = Object.keys(real);
    return new vm.SyntheticModule(names, function () {
      for (const name of names) this.setExport(name, real[name]);
    }, { context });
  });
  if (!way.onCommandLine) stdin.write(encoded + "\n");
  let timer;
  const limit = new Promise((resolve) => { timer = setTimeout(resolve, 1000, "not settled"); });
  const end = await Promise.race([
    module.evaluate().then(() => "settled", (error) => ({ throws: String(error?.message) })),
    limit,
  ]);
  clearTimeout(timer);
  stdin.destroy();
  return { sent, wrote, errors, end };
}

const ROWS = WAYS.map(({ name, text }) => ({
  type: "text", way: name, utf16: text.length, bytes: Buffer.byteLength(text, "utf8"),
  sha256: createHash("sha256").update(text, "utf8").digest("hex"),
}));
for (const [name, payload, answers] of CASES) {
  if (only.length && !only.includes(name)) continue;
  const told = [];
  for (const way of WAYS) {
    const answer = await run(way, payload, answers);
    told.push(JSON.stringify(answer));
    // A long body stands in its row by its length alone.
    const long = payload.scriptBody.length > 1000;
    const shown = long ? { ...payload, scriptBody: `${payload.scriptBody.length} units` } : payload;
    ROWS.push({ type: "run", case: name, way: way.name, payload: shown, ...answer });
  }
  if (told[0] !== told[1]) throw new Error(`the two texts differ: ${name}`);
}
const ascii = (text) => text.replace(/[^\x20-\x7e\n]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
if (only.length) {
  for (const row of ROWS) {
    const { payload, ...told } = row;
    console.log(ascii(JSON.stringify(told)).slice(0, 900));
  }
} else {
  for (const way of WAYS) {
    const plain = ROWS.find((row) => row.case === "an agent" && row.way === way.name);
    if (plain.wrote.length !== 2 || plain.sent.length !== 1) throw new Error("the doubles did not take hold");
  }
  const text = ROWS.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
  if (/1TB-NVMe|home/.test(text)) throw new Error("a fact of the machine in a row");
  fs.writeFileSync(OUT, text);
  console.log(`${ROWS.length} rows, ${ROWS.filter((row) => row.end === "not settled").length} not settled`);
}
