// Lane t23 run 66: the ORIGINAL's bootstrap/src/app/script-workflow-tool-port.ts (its compiled copy), whole, with its own
// script-workflow-meta.js and script-workflow-utils.js. Doubles stand in the place of the runtime of script workflows, of
// the file system, of the store, of the logger, of the home, of the clock, of the random source and of `spawn` (the meta's
// child): no script runs and no program starts.
// One JSON object per line: {case, input, calls, answers}
//   input:   {files: {path: text}, kinds: {path: kind}, errors: {"method path": {code, message} | {plain}}, runs, store,
//            logger, ops}. store "none" is a store without script workflows. An op is one of
//            {start: the request's own members, workingDirectory, abort: "before" | n (inside the n-th call of the file system)}
//            {getTask: id} | {wait: id, abort: "before" | true}   {abort: true}: aborts the last wait, with `reason` or without
//            {end: n, result | throws | throwsText}: ends the n-th run     {clock: ms}     {runs: {id: record}}: the store changes
//   calls:   [who, its argument, ...] in order. A signal is told as none, open or aborted.
//   answers: one for each start, getTask and wait: {value} | {none: true} | {throws: {name, message, type}} | {open: true}
// The home is /user, the directory of the process /process, the project /work/project, the storage root /store.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_tool_port_probe.mjs CASE ...   (a small run)
//      HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_tool_port_probe.mjs            (the record)
import childProcess from "node:child_process";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import os from "node:os";
import { fileURLToPath } from "node:url";

// The word `again` takes the record anew (done once, for three rows more that the coordinator asked for).
const again = process.argv[2] === "again";
const only = again ? [] : process.argv.slice(2);
const OUT =fileURLToPath(new URL("./script_workflow_tool_port_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && !again && fs.existsSync(OUT)) throw new Error("the record exists");

let now;
const copy = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));
const told = (...entry) => { now.calls.push(copy(entry)); };
const settle = async () => { for (let i = 0; i < 20; i += 1) await new Promise((done) => setImmediate(done)); };
const signalState = (options) => (options?.signal === undefined ? "none" : options.signal.aborted ? "aborted" : "open");

os.homedir = () => "/user";
childProcess.spawn = () => {
  const child = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stderr = new EventEmitter();
  child.kill = () => {};
  child.stdin = {
    end(text) {
      const { expression } = JSON.parse(text);
      told("meta", expression);
      let answer;
      try {
        answer = { ok: true, value: JSON.parse(expression) };
      } catch {
        answer = { ok: false, error: "the meta is refused" };
      }
      setImmediate(() => { child.stdout.emit("data", Buffer.from(JSON.stringify(answer))); child.emit("close", 0); });
    },
  };
  return child;
};
syncBuiltinESMExports();
Object.defineProperty(globalThis.crypto, "randomUUID", {
  value: () => { told("randomUUID"); return `00000000-0000-4000-8000-${String((now.uuid += 1)).padStart(12, "0")}`; },
});
await import("./node_ts_hooks.mjs");
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createScriptWorkflowToolPort } = await import(`${PACKAGES}/bootstrap/dist/app/script-workflow-tool-port.js`);
const { createFileSystemError } = await import(`${PACKAGES}/contracts/dist/interfaces/file-system.port.js`);
process.cwd = () => "/process";
const SystemDate = Date;
globalThis.Date = class extends SystemDate {
  constructor(...given) { super(...(given.length ? given : [now.clock])); }
};

const SCRIPT = 'export const meta = {"name":"Demo","description":"A demo"};\nreturn 1;';
const RESULT = { response: "Workflow done.", runId: "wf_result", status: "completed", traceId: "trace_run" };

function makeFileSystem(input, files) {
  const call = async (method, request, options, answer) => {
    const { trace, ...more } = request;
    told(method, more, { trace: trace?.traceId, signal: signalState(options) });
    now.fileCalls += 1;
    if (now.abortIn === now.fileCalls) now.controller.abort();
    const error = input.errors?.[`${method} ${request.path}`];
    if (error?.plain) throw new Error(error.plain);
    if (error) throw createFileSystemError({ ...error, path: request.path });
    return answer();
  };
  const missing = (path) => createFileSystemError({ code: "not_found", message: `File not found: ${path}`, path });
  return {
    stat: (request, options) => call("stat", request, options, () => {
      if (input.kinds?.[request.path]) return { kind: input.kinds[request.path], path: request.path, sizeBytes: 0 };
      if (files[request.path] === undefined) throw missing(request.path);
      return { kind: "file", path: request.path, sizeBytes: files[request.path].length };
    }),
    readTextFile: (request, options) => call("readTextFile", request, options, () => {
      if (files[request.path] === undefined) throw missing(request.path);
      return { content: files[request.path], path: request.path, truncated: input.truncated === true };
    }),
    writeTextFile: (request, options) => call("writeTextFile", request, options, () => {
      files[request.path] = request.content;
      return { bytesWritten: request.content.length, path: request.path };
    }),
  };
}

function makeStore(input) {
  const store = {
    async getScriptWorkflowRun(id) {
      told("getScriptWorkflowRun", id);
      if (input.store === "fails") throw new Error("disk");
      return copy(now.runs[id]);
    },
  };
  if (input.store !== "none") {
    store.createScriptWorkflowRun = () => { throw new Error("not this file's"); };
    store.createScriptWorkflowActivity = store.createScriptWorkflowRun;
  }
  return store;
}

const heard = (error) => (error instanceof Error
  ? { name: error.name, message: error.message, type: error.type }
  : { value: String(error) });

async function play(name, input) {
  now = { calls: [], clock: 1000, uuid: 0, fileCalls: 0, runs: copy(input.runs ?? {}), held: [], controller: undefined };
  const answers = [];
  const runtime = {};
  for (const method of ["run", "resume"]) {
    runtime[method] = (request, options) => {
      told(method, request, { members: Object.keys(request).filter((key) => request[key] !== undefined).sort(), options: Object.keys(options), signal: signalState({ signal: options.abortSignal }) });
      now.signals = [...(now.signals ?? []), options.abortSignal];
      return new Promise((resolve, reject) => now.held.push({ resolve, reject }));
    };
  }
  const deps = {
    fileSystemPort: makeFileSystem(input, copy(input.files ?? {})),
    getRuntime: () => { told("getRuntime"); return runtime; },
    logger: input.logger === "none" ? undefined : { error(message, error, fields) { told("log", message, { name: error.name, message: error.message }, fields); } },
    sessionId: "sess_deps", sessionStore: makeStore(input), storageRoot: "/store",
    traceContext: { traceId: "trace_deps" }, workingDirectory: "/work/project",
  };
  const port = createScriptWorkflowToolPort(deps);
  const ask = (promise) => {
    const at = answers.push({ open: true }) - 1;
    promise.then(
      (value) => { answers[at] = value === undefined ? { none: true } : { value: copy(value) }; },
      (error) => { answers[at] = { throws: heard(error) }; },
    );
  };
  for (const op of input.ops) {
    if (op.start || op.getTask !== undefined || op.wait !== undefined) {
      now.controller = new AbortController();
      if (op.abort === "before") now.controller.abort();
    }
    if (op.start) {
      now.fileCalls = 0;
      now.abortIn = typeof op.abort === "number" ? op.abort : undefined;
      const request = {
        parentToolCallId: "call_1", sessionId: "sess_request", trace: { traceId: "trace_request" },
        workingDirectory: op.workingDirectory ?? "/work/project/sub", workspaceRoot: "/work/project", ...op.start,
      };
      ask(port.start(request, op.abort === undefined ? undefined : { signal: now.controller.signal }));
    } else if (op.getTask !== undefined) ask(port.getTask(op.getTask));
    else if (op.wait !== undefined) ask(port.waitForTask(op.wait, op.abort === undefined ? undefined : { signal: now.controller.signal }));
    else if (op.abort) now.controller.abort(op.reason === undefined ? undefined : new Error(op.reason));
    else if (op.end !== undefined) {
      const held = now.held[op.end];
      if (op.result) held.resolve({ ...RESULT, ...op.result });
      else held.reject(op.throwsText ?? new Error(op.throws));
    } else if (op.clock) now.clock = op.clock;
    else if (op.runs) now.runs = copy(op.runs);
    else throw new Error("an unknown op");
    await settle();
  }
  const signals = (now.signals ?? []).map((signal) => (signal.aborted ? "aborted" : "open"));
  return { case: name, input, calls: now.calls, answers, signalsOfTheRuns: signals };
}

const at = (path, text = SCRIPT) => ({ [path]: text });
const PROJECT = "/work/project/.zcode/workflows";
const USER = "/user/.zcodium/workflows";
const run = (id, more = {}) => ({
  createdAt: 100, cwd: "/work/project", id, name: "Stored", scriptPath: "/old/stored.workflow.js", startedAt: 200, status: "running", updatedAt: 300, ...more,
});
const started = (start, more = {}) => ({ files: at("/work/project/sub/a.js"), ops: [{ start }], ...more });
const byPath = { scriptPath: "a.js" };
const ID = "wf_00000000-0000-4000-8000-000000000001";
const status = (state, more) => ({ runs: { wf_stored: run("wf_stored", { status: state, ...more }) }, ops: [{ getTask: "wf_stored" }, { wait: "wf_stored" }] });

const CASES = {
  "a path in the working directory": started(byPath),
  "a path with arguments": started({ ...byPath, args: { b: 1, a: [null, "x"] } }),
  "a path with arguments null": started({ ...byPath, args: null }),
  "a path out of the project by dots": { files: at("/other/b.txt"), ops: [{ start: { scriptPath: "../../../other/b.txt" } }] },
  "an absolute path out of the project": { files: at("/etc-like/c"), ops: [{ start: { scriptPath: "/etc-like/c" } }] },
  "a path that is not there": started({ scriptPath: "gone.js" }),
  "a path to a text that is no workflow": { files: at("/work/project/sub/a.js", "a secret text"), ops: [{ start: byPath }] },
  "a path to a script whose meta is refused": { files: at("/work/project/sub/a.js", "export const meta = { name: call() };\n"), ops: [{ start: byPath }] },
  "a path to a script whose meta lacks a member": { files: at("/work/project/sub/a.js", 'export const meta = {"name":"Demo"};\n'), ops: [{ start: byPath }] },
  "a path to a script that is too large": started(byPath, { truncated: true }),
  "a path that may not be read": started(byPath, { errors: { "readTextFile /work/project/sub/a.js": { code: "permission_denied", message: "denied" } } }),
  "a copy that is not written": started(byPath, { errors: { "writeTextFile /store/cli/sessions/sess_deps/workflows/call_1.workflow.js": { plain: "disk" } } }),
  "a path wins over the others": started({ ...byPath, script: "x", name: "review", resumeFromRunId: "wf_earlier" }),
  "a path with a bad name": started({ ...byPath, name: "../x" }),
  "an empty path and a script": started({ scriptPath: "", script: SCRIPT }),
  "a script": { ops: [{ start: { script: SCRIPT } }] },
  "a script wins over a name": { ops: [{ start: { script: SCRIPT, name: "review" } }] },
  "a script that is no workflow": { ops: [{ start: { script: "return 1;" } }] },
  "a tool call id with other characters": { ops: [{ start: { script: SCRIPT, parentToolCallId: "../a b/c:d.e-f_g\u00e9" } }] },
  "an empty tool call id": { ops: [{ start: { script: SCRIPT, parentToolCallId: "" } }] },
  "a tool call id of a letter outside the first plane": { ops: [{ start: { script: SCRIPT, parentToolCallId: "a\ud835\udc00b" } }] },
  "a name in the project": { files: { ...at(`${PROJECT}/review.workflow.js`), ...at(`${USER}/review.workflow.js`) }, ops: [{ start: { name: "review" } }] },
  "a name of the user": { files: at(`${USER}/review.workflow.js`), ops: [{ start: { name: "review" } }] },
  "a name with its suffix": { files: at(`${PROJECT}/review.workflow.js`), ops: [{ start: { name: "review.workflow.js" } }] },
  "a name that is a directory in the project": { files: at(`${USER}/review.workflow.js`), kinds: { [`${PROJECT}/review.workflow.js`]: "directory" }, ops: [{ start: { name: "review" } }] },
  "a name whose first place may not be read": { files: at(`${USER}/review.workflow.js`), errors: { [`stat ${PROJECT}/review.workflow.js`]: { code: "permission_denied", message: "denied" } }, ops: [{ start: { name: "review" } }] },
  "a name whose first place fails with a plain error": { errors: { [`stat ${PROJECT}/review.workflow.js`]: { plain: "disk" } }, ops: [{ start: { name: "review" } }] },
  "a name that is nowhere": { ops: [{ start: { name: "review" } }] },
  "a name with a slash": { ops: [{ start: { name: "../review" } }] },
  "a name with a blank": { ops: [{ start: { name: "a b" } }] },
  "a name with a line's end": { ops: [{ start: { name: "review\n" } }] },
  "a name with a letter outside ASCII": { ops: [{ start: { name: "caf\u00e9" } }] },
  "a name of two dots": { ops: [{ start: { name: ".." } }] },
  "a name of two dots that is there": { files: at(`${PROJECT}/...workflow.js`), ops: [{ start: { name: ".." } }] },
  "a tool call id of two dots": { ops: [{ start: { script: SCRIPT, parentToolCallId: ".." } }] },
  "a tool call id with a slash": { ops: [{ start: { script: SCRIPT, parentToolCallId: "a/b" } }] },
  "a name with a run to resume": { files: at(`${PROJECT}/review.workflow.js`), ops: [{ start: { name: "review", resumeFromRunId: "wf_earlier" } }] },
  "a run to resume": { runs: { wf_earlier: run("wf_earlier") }, ops: [{ start: { resumeFromRunId: "wf_earlier" } }] },
  "a run to resume with arguments": { runs: { wf_earlier: run("wf_earlier") }, ops: [{ start: { resumeFromRunId: "wf_earlier", args: 2 } }] },
  "a run to resume that is not there": { ops: [{ start: { resumeFromRunId: "wf_earlier" } }] },
  "a run to resume without a path": { runs: { wf_earlier: run("wf_earlier", { scriptPath: undefined }) }, ops: [{ start: { resumeFromRunId: "wf_earlier" } }] },
  "a run to resume and no store": { store: "none", ops: [{ start: { resumeFromRunId: "wf_earlier" } }] },
  "a run to resume and a store that fails": { store: "fails", ops: [{ start: { resumeFromRunId: "wf_earlier" } }] },
  "a run to resume with a bad id, by the store": { runs: { "WF bad": run("WF bad") }, ops: [{ start: { resumeFromRunId: "WF bad" } }] },
  "a script with a bad id to resume": { ops: [{ start: { script: SCRIPT, resumeFromRunId: "wf_x" } }] },
  "nothing to start": { ops: [{ start: {} }] },
  "all members empty": { ops: [{ start: { scriptPath: "", script: "", name: "", resumeFromRunId: "" } }] },
  "cancelled before the start": started(byPath, { ops: [{ start: byPath, abort: "before" }] }),
  "a start with a token that stays open": started(byPath, { ops: [{ start: byPath, abort: 99 }, { abort: true }] }),
  "cancelled in the first read": started(byPath, { ops: [{ start: byPath, abort: 1 }] }),
  "cancelled in the copy's read": started(byPath, { ops: [{ start: byPath, abort: 2 }] }),
  "cancelled in the copy's write": started(byPath, { ops: [{ start: byPath, abort: 3 }] }),
  "cancelled in the look for a name": { files: at(`${PROJECT}/review.workflow.js`), ops: [{ start: { name: "review" }, abort: 1 }] },
  "cancelled in the look for a name that is nowhere": { ops: [{ start: { name: "review" }, abort: 2 }] },
  "a run that ends well": started(byPath, { ops: [{ start: byPath }, { getTask: ID }, { wait: ID }, { clock: 5000 }, { end: 0, result: {} }, { getTask: ID }, { wait: ID }] }),
  "a run by name that ends well": { files: at(`${USER}/review.workflow.js`), ops: [{ start: { name: "review" } }, { getTask: ID }, { clock: 5000 }, { end: 0, result: {} }, { getTask: ID }] },
  "a run that ends failed": started(byPath, { ops: [{ start: byPath }, { end: 0, result: { status: "failed" } }, { getTask: ID }] }),
  "a run that ends cancelled": started(byPath, { ops: [{ start: byPath }, { end: 0, result: { status: "cancelled" } }, { getTask: ID }] }),
  "a run that ends paused": started(byPath, { ops: [{ start: byPath }, { end: 0, result: { status: "paused" } }, { getTask: ID }, { wait: ID }] }),
  "a run that throws": started(byPath, { ops: [{ start: byPath }, { wait: ID }, { clock: 5000 }, { end: 0, throws: "it broke" }, { getTask: ID }] }),
  "a run that throws a text": started(byPath, { ops: [{ start: byPath }, { end: 0, throwsText: "a text" }, { getTask: ID }] }),
  "a run that throws and no logger": started(byPath, { logger: "none", ops: [{ start: byPath }, { end: 0, throws: "it broke" }, { getTask: ID }] }),
  "a run by name that throws": { files: at(`${USER}/review.workflow.js`), ops: [{ start: { name: "review" } }, { end: 0, throws: "it broke" }, { getTask: ID }] },
  "the store knows more than the launch": started(byPath, { ops: [{ start: byPath }, { runs: { [ID]: run(ID, { status: "completed", completedAt: 900 }) } }, { getTask: ID }, { wait: ID }] }),
  "the store says running and the run is open": started(byPath, { ops: [{ start: byPath }, { runs: { [ID]: run(ID) } }, { getTask: ID }, { wait: ID }, { end: 0, result: {} }, { getTask: ID }, { wait: ID }] }),
  "a wait that is cancelled": started(byPath, { ops: [{ start: byPath }, { wait: ID, abort: true }, { abort: true }, { end: 0, result: {} }] }),
  "a wait that is cancelled with a reason": started(byPath, { ops: [{ start: byPath }, { wait: ID, abort: true }, { abort: true, reason: "enough" }] }),
  "a wait that was cancelled before": started(byPath, { ops: [{ start: byPath }, { wait: ID, abort: "before" }] }),
  "a wait with an open token": started(byPath, { ops: [{ start: byPath }, { wait: ID, abort: true }, { end: 0, result: {} }] }),
  "a wait that was cancelled before, for a run that ended": started(byPath, { ops: [{ start: byPath }, { end: 0, result: {} }, { wait: ID, abort: "before" }] }),
  "a wait for no run": { ops: [{ getTask: "wf_nobody" }, { wait: "wf_nobody" }] },
  "a task and no store": started(byPath, { store: "none", ops: [{ start: byPath }, { getTask: ID }, { getTask: "wf_nobody" }] }),
  "a task and a store that fails": { store: "fails", ops: [{ getTask: "wf_stored" }, { wait: "wf_stored" }] },
  "one id twice, the first ends first": {
    runs: { wf_earlier: run("wf_earlier") },
    ops: [{ start: { resumeFromRunId: "wf_earlier" } }, { start: { resumeFromRunId: "wf_earlier" } }, { end: 0, result: { response: "first" } }, { wait: "wf_earlier" }, { end: 1, result: { response: "second" } }, { runs: {} }, { getTask: "wf_earlier" }],
  },
  "one name twice": { files: at(`${PROJECT}/review.workflow.js`), ops: [{ start: { name: "review" } }, { start: { name: "review" } }] },
  "stored pending": status("pending", { startedAt: undefined }),
  "stored running": status("running"),
  "stored paused": status("paused"),
  "stored completed": status("completed", { completedAt: 900 }),
  "stored completed at zero": status("completed", { completedAt: 0, startedAt: 0 }),
  "stored cancelled without a path": status("cancelled", { scriptPath: undefined }),
  "stored with a status that nobody knows": status("asleep"),
};
for (const [name, failure] of Object.entries({
  "an object": { name: "Error", message: "it broke", stack: "at a place" }, "an object with a number as message": { message: 5 },
  "an object without a message": { a: 1 }, "a text": "a text", "an empty text": "", "a number": 5.5, "zero": 0, "true": true, "false": false,
  "null": null, "a list": [1, [2, null], "x"], "an empty list": [],
})) CASES[`stored failed with ${name}`] = status("failed", { failure });

const ROWS = [];
for (const [name, input] of Object.entries(CASES)) {
  if (only.length && !only.includes(name)) continue;
  ROWS.push(await play(name, copy(input)));
}
if (!only.length) {
  const plain = ROWS.find((row) => row.case === "a path in the working directory");
  const reached = ["readTextFile", "meta", "writeTextFile", "getRuntime", "run"];
  if (!reached.every((who) => plain.calls.some(([called]) => called === who))) throw new Error("a double was not reached");
}
const text = ROWS.map((row) => `${JSON.stringify(row).replace(/[^\x00-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`).join("");
if (/1TB|home/i.test(text)) throw new Error("a fact of this machine");
if (only.length) {
  for (const row of ROWS) console.log(JSON.stringify({ calls: row.calls.map(([who]) => who), answers: row.answers, runs: row.signalsOfTheRuns }).slice(0, 1200));
} else {
  fs.writeFileSync(OUT, text);
  console.log(`${ROWS.length} rows, ${ROWS.reduce((sum, row) => sum + row.calls.length, 0)} calls`);
}
