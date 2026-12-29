// Lane t23 run 60: the ORIGINAL's bootstrap/src/app/script-workflow-utils.ts, whole.
// One JSON object per line, {kind, case, ...the arguments, answer}:
//   prompt      buildAgentPrompt(input)
//   structured  parseStructuredResponse(response): {value} or {error, the message alone}
//   record      isRecord(value)
//   error       serializeError(thrown): the answer without its stack, `stack` says what type that is
//   scope       inferScriptWorkflowScope(path, directory); the home is written as /u
//   stats       collectScriptWorkflowSessionStats over a store double that answers `messages`
//   signal      mergedSignal(signal, timeout): the same signal, none, or a new one, and what aborts it
//   limiter     WorkflowLimiter: `limit`, the order in which `ends` lets the tasks end, the order in which
//               they began and the most that ran at one time
//   difference  the gap of the original's limiter: a call between a release and the woken waiter
// Every text is invented; characters above U+007E are written as escapes. No text of an engine is in a row.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/script_workflow_utils_probe.ts scout
//      HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/script_workflow_utils_probe.ts record
import fs from "node:fs";
import { homedir } from "node:os";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const original = await import(`${SRC}/app/script-workflow-utils.ts`);
const { emptyScriptWorkflowStats } = await import(`${SRC}/app/script-workflow-format.ts`);

const rows: Record<string, unknown>[] = [];

const prompt = (name: string, input: object) =>
  rows.push({ kind: "prompt", case: name, input, answer: original.buildAgentPrompt(input) });
prompt("the prompt alone", { prompt: "Read it" });
prompt("empty options", { prompt: "Read it", opts: {} });
prompt("instructions", { prompt: "Read it", opts: { instructions: "Be short" } });
prompt("empty instructions", { prompt: "Read it", opts: { instructions: "" } });
prompt("one skill", { prompt: "Read it", opts: { skills: ["review"] } });
prompt("two skills", { prompt: "Read it", opts: { skills: ["review", "judge"] } });
prompt("no skill in the list", { prompt: "Read it", opts: { skills: [] } });
prompt("an empty schema", { prompt: "Read it", opts: { schema: {} } });
prompt("a schema with keys in the order of numbers", {
  prompt: "Read it", opts: { schema: { type: "object", "10": 1, "2": [null, "\u00e9\n"] } },
});
prompt("all of it", {
  prompt: "Read it\n", opts: { instructions: "Be short", skills: ["a", "b"], schema: { type: "array" } },
});

const RESPONSES: [string, string][] = [
  ["bare object", '{"a":1}'],
  ["bare array", "[1,2]"],
  ["bare scalar", "7"],
  ["bare text in quotes", '"yes"'],
  ["empty", ""],
  ["blanks", " \n\t "],
  ["blanks around, outside ASCII too", '\u00a0\ufeff {"a":1}\u2028'],
  ["prose alone", "I have no answer"],
  ["prose around an object", 'Here: {"a":1} done'],
  ["prose around an array", "Here: [1, {}] done"],
  ["an array before an object", 'x [1] {"a":1}'],
  ["an object before an array", 'x {"a":[1]} [2]'],
  ["fenced json", 'Here:\n```json\n{"a":1}\n```\nend'],
  ["fenced JSON in capitals", '```JSON\n{"a":1}\n```'],
  ["fenced bare", '```\n[1]\n```'],
  ["fenced with blanks after the word", '```json  \t\n{"a":1}```'],
  ["fenced with empty lines", '```json\n\n\n{"a":1}\n\n```'],
  ["fenced as another language", '```js\n{"a":1}\n```'],
  ["fenced on one line", '```json {"a":1}```'],
  ["fenced and empty", "```json\n```"],
  ["fenced and empty, then a value", '```json\n``` {"a":1}'],
  ["fenced and blank", "```json\n  \n \n```"],
  ["fenced, prose inside", 'x\n```json\nsee {"a":1}\n```'],
  ["fenced and never closed", '```json\n{"a":1}'],
  ["two fences", '```json\n{"a":1}\n```\n```json\n{"a":2}\n```'],
  ["another language first, then json", '```js\nx\n```\n```json\n{"a":2}\n```'],
  ["a brace in a text", 'x {"a":"}"} y'],
  ["an escaped quote in a text", 'x {"a":"\\"}"} y'],
  ["a backslash at the end of a text", 'x {"a":"\\\\"} y'],
  ["a text in single quotes", "x {'a':1} y"],
  ["a quote between the value and prose", `it's {"a":1} isn't`],
  ["an apostrophe inside the value", `x {"a":"it's"} y`],
  ["a text that never ends", 'x {"a":"b} y'],
  ["a wrong closer", 'x {"a":[1}] y'],
  ["never closed", 'x {"a":1'],
  ["a comma too many", '{"a":1,}'],
  ["two values", '{"a":1}{"b":2}'],
  ["a brace in prose first", 'use {x} then {"a":1}'],
  ["units outside the first plane", 'x {"a":"\ud801\udc00"} \ud801\udc00'],
  ["an escape of a text", 'x {"a":"\\u00e9"} y'],
];
for (const [name, response] of RESPONSES) {
  let answer: object;
  try {
    answer = { value: original.parseStructuredResponse(response) };
  } catch (error) {
    answer = { error: (error as Error).message };
  }
  rows.push({ kind: "structured", case: name, response, answer });
}

const VALUES: unknown[] = [null, true, false, 0, 1, "", "x", [], [1], {}, { a: 1 }];
for (const value of VALUES) {
  rows.push({ kind: "record", case: JSON.stringify(value), value, answer: original.isRecord(value) });
}

class Named extends Error {
  override name = "StoreError";
}
class Unnamed extends Error {}
const THROWN: [string, unknown][] = [
  ["an error", new Error("it broke")],
  ["an error without a text", new Error("")],
  ["a type error", new TypeError("it broke")],
  ["a syntax error", new SyntaxError("it broke")],
  ["a range error", new RangeError("it broke")],
  ["a class with a name of its own", new Named("it broke")],
  ["a class without a name of its own", new Unnamed("it broke")],
  ["an abort", new DOMException("it broke", "AbortError")],
  ["a timeout", new DOMException("it broke", "TimeoutError")],
  ["a text", "it broke"],
];
for (const [name, thrown] of THROWN) {
  const { stack, ...answer } = original.serializeError(thrown);
  rows.push({ kind: "error", case: name, stack: typeof stack, answer });
}

const U = homedir();
const SCOPES: [string, string, string][] = [
  ["in the project", "/work/.zcode/workflows/a.js", "/work"],
  ["deeper in the project", "/work/.zcode/workflows/x/y/a.js", "/work"],
  ["the project's folder itself", "/work/.zcode/workflows", "/work"],
  ["beside the project's folder", "/work/.zcode/workflows-old/a.js", "/work"],
  ["above the project's folder", "/work/.zcode/a.js", "/work"],
  ["out of the project's folder by dots", "/work/.zcode/workflows/../a.js", "/work"],
  ["into the project's folder by dots", "/work/x/../.zcode/workflows/a.js", "/work"],
  ["a name that begins with two dots", "/work/.zcode/workflows/..a.js", "/work"],
  ["the directory with a slash at its end", "/work/.zcode/workflows/a.js", "/work/"],
  ["another project", "/other/.zcode/workflows/a.js", "/work"],
  ["the user's", `${U}/.zcodium/workflows/a.js`, "/work"],
  ["the user's folder itself", `${U}/.zcodium/workflows`, "/work"],
  ["above the user's folder", `${U}/.zcodium/a.js`, "/work"],
  ["the user's name in the project", "/work/.zcodium/workflows/a.js", "/work"],
  ["the project's name in the user's directory", `${U}/.zcode/workflows/a.js`, "/work"],
  ["anywhere", "/tools/a.js", "/work"],
  ["a project below the user's directory", `${U}/work/.zcode/workflows/a.js`, `${U}/work`],
  ["the user's, from a project below", `${U}/.zcodium/workflows/a.js`, `${U}/work`],
  ["a relative path", ".zcode/workflows/a.js", "/work"],
  ["a relative path from a relative directory", ".zcode/workflows/a.js", "."],
  ["the user's, from the user's directory", `${U}/.zcodium/workflows/a.js`, U],
];
for (const [name, path, directory] of SCOPES) {
  rows.push({
    kind: "scope", case: name, path, directory, answer: original.inferScriptWorkflowScope(path, directory),
  });
}

// The port has ONE folder name where the original has two: there this script is the user's.
rows.push({
  kind: "difference", case: "a script of the project in the user's directory",
  path: `${U}/.zcode/workflows/a.js`, directory: U,
  answer: original.inferScriptWorkflowScope(`${U}/.zcode/workflows/a.js`, U),
});

const tool = (id: string, messageID: string) => ({
  id, sessionID: "ses_1", messageID, type: "tool", callID: id, tool: "Read",
  state: { status: "pending", input: {}, raw: "" },
});
const text = (id: string, messageID: string) => ({
  id, sessionID: "ses_1", messageID, type: "text", text: "hi", time: { start: 5 },
});
const user = (id: string, parts: object[] = []) => ({
  info: { id, sessionID: "ses_1", role: "user", time: { created: 5 }, agent: "build" }, parts,
});
const assistant = (id: string, tokens: object, parts: object[] = []) => ({
  info: {
    id, sessionID: "ses_1", role: "assistant", time: { created: 6, completed: 7 }, parentID: "msg_0",
    mode: "build", agent: "build", path: { cwd: "/work", root: "/work" }, cost: 0.5, tokens,
  },
  parts,
});
const tokens = (from: number, more: object = {}) => ({
  ...more, input: from, output: from + 1, reasoning: from + 2, cache: { read: from + 3, write: from + 4 },
});
const stats = async (name: string, messages: object[]) => {
  const asked: unknown[] = [];
  const store = { messages: async (input: unknown) => (asked.push(input), messages) };
  const answer = await original.collectScriptWorkflowSessionStats(store, "ses_1", emptyScriptWorkflowStats);
  rows.push({ kind: "stats", case: name, messages, asked, answer });
};
await stats("no message", []);
await stats("a user's message alone", [user("msg_0", [text("prt_1", "msg_0")])]);
await stats("a tool part of the user counts", [user("msg_0", [tool("prt_1", "msg_0")])]);
await stats("a total of its own", [user("msg_0"), assistant("msg_1", tokens(10, { total: 999 }))]);
await stats("no total", [user("msg_0"), assistant("msg_1", tokens(10))]);
await stats("a total of 0", [user("msg_0"), assistant("msg_1", tokens(10, { total: 0 }))]);
await stats("two answers with tools", [
  user("msg_0"),
  assistant("msg_1", tokens(10), [text("prt_1", "msg_1"), tool("prt_2", "msg_1"), tool("prt_3", "msg_1")]),
  assistant("msg_2", tokens(100, { total: 7 }), [tool("prt_4", "msg_2")]),
]);

const settled = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
for (const [given, timeout] of [
  [true, undefined], [true, 0], [true, 60_000], [false, undefined], [false, 0], [false, 60_000],
] as [boolean, number | undefined][]) {
  const controller = new AbortController();
  const signal = given ? controller.signal : undefined;
  const merged = original.mergedSignal(signal, timeout) as AbortSignal | undefined;
  const is = merged === undefined ? "none" : merged === signal ? "the same" : "a new one";
  controller.abort(new Named("stop"));
  rows.push({
    kind: "signal", case: `signal ${given}, timeout ${timeout}`, given, timeout: timeout ?? null,
    answer: { is, abortedByTheSignal: merged?.aborted ?? null, reason: merged?.aborted ? merged.reason.name : null },
  });
}
for (const given of [true, false]) {
  const signal = given ? new AbortController().signal : undefined;
  const merged = original.mergedSignal(signal, 1) as AbortSignal;
  if (!merged.aborted) await new Promise((resolve) => merged.addEventListener("abort", resolve, { once: true }));
  rows.push({
    kind: "signal passes its time", case: `signal ${given}`, given,
    answer: { reason: merged.reason.name, theSignalItself: signal?.aborted ?? null },
  });
}

for (const given of [true, false]) {
  let thrown: string | null = null;
  try {
    original.mergedSignal(given ? new AbortController().signal : undefined, -1);
  } catch (error) {
    // The name alone: the text is the engine's (bun here; node is not measured).
    thrown = (error as Error).name;
  }
  rows.push({ kind: "signal below 0", case: `signal ${given}`, given, timeout: -1, answer: { thrown } });
}

/** Begins `ends.length` tasks at once and lets them end in the order of `ends`; a negative one fails. */
const limited = async (name: string, limit: number, ends: number[]) => {
  const limiter = new original.WorkflowLimiter(limit);
  const began: number[] = [];
  const gates = new Map<number, { end: () => void; fail: () => void }>();
  let running = 0;
  let most = 0;
  const calls = ends.map((_, index) =>
    limiter.run(() => new Promise<void>((resolve, reject) => {
      began.push(index);
      running += 1;
      most = Math.max(most, running);
      gates.set(index, {
        end: () => { running -= 1; resolve(); },
        fail: () => { running -= 1; reject(new Error("it broke")); },
      });
    })).catch(() => undefined));
  await settled();
  const atFirst = began.length;
  for (const end of ends) {
    const gate = gates.get(Math.abs(end))!;
    if (Object.is(end, -0) || end < 0) gate.fail();
    else gate.end();
    await settled();
  }
  await Promise.all(calls);
  rows.push({ kind: "limiter", case: name, limit, ends, answer: { atFirst, began, most } });
};
await limited("one at a time", 1, [0, 1, 2, 3]);
await limited("two at a time, the second ends first", 2, [1, 0, 2, 4, 3]);
await limited("more places than tasks", 9, [2, 1, 0]);
await limited("a task that fails frees its place", 1, [0, -1, 2]);

{
  const limiter = new original.WorkflowLimiter(1);
  const began: string[] = [];
  let running = 0;
  let most = 0;
  let open = () => {};
  const gate = new Promise<void>((resolve) => { open = resolve; });
  let endAll = () => {};
  const last = new Promise<void>((resolve) => { endAll = resolve; });
  const task = (name: string, until: Promise<void>) => () => {
    began.push(name);
    running += 1;
    most = Math.max(most, running);
    return until.then(() => { running -= 1; });
  };
  // The first task answers the gate itself, so that the limiter's own continuation hangs directly on it,
  // and the late call hangs on the same gate behind it: release, late call, woken waiter.
  const first = limiter.run(() => { began.push("first"); return gate; });
  await settled();
  const waiter = limiter.run(task("waiter", last));
  let late: Promise<void> = Promise.resolve();
  void gate.then(() => { late = limiter.run(task("late", last)); });
  await settled();
  open();
  await settled();
  const mostAtOnce = most;
  endAll();
  await Promise.all([first, waiter, late]);
  rows.push({
    kind: "difference", case: "a call between a release and the woken waiter", limit: 1,
    answer: { began, most: mostAtOnce },
  });
}

const masked = (row: object) => JSON.stringify(row).replaceAll(U, "/u");
const ascii = (line: string) =>
  line.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map((row) => ascii(masked(row)));
const facts = lines.filter((line) => /1TB-NVMe|home/i.test(line)).length;
const kinds = [...new Set(rows.map((row) => row.kind as string))];
const counts = kinds.map((kind) => `${kind} ${rows.filter((row) => row.kind === kind).length}`).join(", ");
if (process.argv.includes("scout")) {
  console.log(counts);
  console.log(`rows with a fact of the machine: ${facts}`);
  console.log(JSON.stringify(rows.filter((row) => row.kind === "difference").map((row) => row.answer)));
  console.log(JSON.stringify(rows.filter((row) => row.kind === "limiter").map((row) => row.answer)));
} else if (process.argv.includes("record")) {
  if (facts > 0) throw new Error("a row holds a fact of the machine");
  fs.writeFileSync(`${process.cwd()}/lanes/t23/script_workflow_utils_probe.out`, `${lines.join("\n")}\n`);
  console.log(`rows ${lines.length}: ${counts}`);
}
process.exit(0);
