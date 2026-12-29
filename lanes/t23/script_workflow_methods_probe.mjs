// Records what script-workflow-methods.ts does (run 67 of lane t23): when the runtime of script workflows is
// made, what it and the tool port are made of, and what of a call's input and options reaches the runtime.
//
// The compiled original runs whole. Its two neighbours, script-workflow-runtime.js and
// script-workflow-tool-port.js, are replaced by recorders BEFORE it is loaded: no script runs, no program
// starts, no file and no store is touched.
//
// A row: {case, input: {ops}, calls: [[what, value]], results: [{answer} | {throws}]}. An op is one step of a
// caller: a method of the bridge with its argument and options, "port" (the tool port asks for the
// runtime), "getter fails" and "maker fails" (the next question or making throws, once), "change" (a member of the
// deps object is changed in place).
//
// Usage, from the repository, HOME set to the scratch home:
//   /usr/bin/node lanes/t23/script_workflow_methods_probe.mjs            writes the record, once
//   /usr/bin/node lanes/t23/script_workflow_methods_probe.mjs CASE ...   prints PROBE_FIELDS of these cases
import fs from "node:fs";
import { registerHooks } from "node:module";

const OUT = new URL("./script_workflow_methods_probe.out", import.meta.url);
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const only = process.argv.slice(2);
const copy = (value) => JSON.parse(JSON.stringify(value));

let now;
const told = (what, value) => now.calls.push([what, value === undefined ? "none" : copy(value)]);

const signal = new AbortController().signal;
const onEvent = () => told("event reached the caller");
const TRACE = { traceId: "trace_call", spanId: "0000000000000002", turnId: "turn_call" };
const OPTIONS = {
  none: undefined,
  empty: {},
  signal: { abortSignal: signal },
  trace: { traceContext: TRACE },
  event: { onEvent },
  all: { abortSignal: signal, traceContext: TRACE, onEvent, inputId: "input_1", queryId: "query_1", intent: { kind: "x" } },
};

function describeOptions(options) {
  if (options === undefined) return "no options";
  return {
    members: Object.keys(options),
    signal: options.abortSignal === undefined ? "none" : options.abortSignal === signal ? "the caller's" : "another",
    event: options.onEvent === undefined ? "none" : options.onEvent === onEvent ? "the caller's" : "another",
    trace: options.traceContext?.traceId ?? "none",
  };
}

class Runtime {
  constructor(deps) {
    told("runtime made", Object.fromEntries(Object.entries(deps).filter(([, value]) => typeof value !== "function")));
    if (now.makerFails) {
      now.makerFails = false;
      throw new Error("the maker fails");
    }
    now.made += 1;
    this.number = now.made;
  }
  async answer(method, input, options, takesOptions) {
    told(method, { runtime: this.number, input: input === undefined ? "none" : input, ...(takesOptions ? { options: describeOptions(options) } : {}) });
    options?.onEvent?.({ type: "probe" });
    if (now.op.fails) throw new Error(now.op.fails);
    const ran = takesOptions ? { runId: "run_of_the_answer", status: "completed" } : {};
    return now.op.answer ?? { response: `answer of ${method}`, ...ran, traceId: "trace_deps" };
  }
  list(input) { return this.answer("list", input); }
  status(input) { return this.answer("status", input); }
  validate(input) { return this.answer("validate", input); }
  run(input, options) { return this.answer("run", input, options, true); }
  resume(input, options) { return this.answer("resume", input, options, true); }
}

globalThis.probe = {
  Runtime,
  createPort(deps) {
    now.port = deps;
    told("port made", Object.fromEntries(Object.entries(deps).map(([name, value]) => [name, typeof value === "function" ? "a function" : value])));
    return { port: "the tool port" };
  },
};
const DOUBLES = {
  "./script-workflow-runtime.js": "export const ScriptWorkflowRuntime = globalThis.probe.Runtime;",
  "./script-workflow-tool-port.js": "export const createScriptWorkflowToolPort = globalThis.probe.createPort;",
};
await import("./node_ts_hooks.mjs");
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith("/app/script-workflow-methods.js") && Object.hasOwn(DOUBLES, specifier)) {
      return { url: `double:${specifier}`, shortCircuit: true };
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (url.startsWith("double:")) return { format: "module", source: DOUBLES[url.slice(7)], shortCircuit: true };
    return next(url, context);
  },
});
const { createScriptWorkflowBridge } = await import(`${DIST}/app/script-workflow-methods.js`);

const MEMBERS = [
  "agentTelemetry", "appOptions", "appVersion", "artifactStore", "configResult", "contextSourcePort", "fileSystemPort",
  "httpClientPort", "imageProcessorPort", "pdfDocumentPort", "logger", "mcpPort", "modelFactory", "permissionService",
  "pluginSkillRoots", "sessionId", "sessionStore", "storageRoot", "workingDirectory", "prepareUserExecutionBoundary",
];

async function play(name, ops) {
  now = { calls: [], made: 0, asked: 0 };
  const deps = Object.fromEntries(MEMBERS.map((member) => [member, `the ${member}`]));
  deps.traceContext = { traceId: "trace_deps" };
  deps.runtimeConfig = { model: "first" };
  deps.getRuntime = () => {
    now.asked += 1;
    told("getter", now.asked);
    if (now.getterFails) {
      now.getterFails = false;
      throw new Error("the getter fails");
    }
    return `agent runtime ${now.asked}`;
  };
  const bridge = createScriptWorkflowBridge(deps);
  told("bridge", { members: Object.keys(bridge), port: bridge.workflowPort });
  const METHODS = {
    list: "listScriptWorkflows", resume: "resumeWorkflowScript", run: "runWorkflowScript", status: "scriptWorkflowStatus",
    validate: "validateWorkflowScript",
  };
  const results = [];
  for (const op of ops) {
    now.op = op;
    if (op.do === "getter fails") { now.getterFails = true; continue; }
    if (op.do === "maker fails") { now.makerFails = true; continue; }
    if (op.do === "change") {
      deps.runtimeConfig.model = "second";
      deps.sessionId = "another sessionId";
      continue;
    }
    try {
      if (op.do === "port") results.push({ answer: { runtime: now.port.getRuntime().number } });
      else results.push({ answer: copy(await bridge[METHODS[op.do]](op.input, OPTIONS[op.options ?? "none"])) });
    } catch (error) {
      results.push({ throws: { name: error.name, message: error.message } });
    }
  }
  return { case: name, input: { ops }, calls: now.calls, results };
}

const script = { scriptPath: "/work/a.workflow.js" };
const answered = (status) => ({ response: `is ${status}`, runId: "run_9", status, traceId: "trace_deps" });
const STATUSES = ["pending", "running", "paused", "completed", "failed", "cancelled"];
const CASES = [
  ["plain", [
    { do: "list", input: { limit: 5 } }, { do: "run", input: script, options: "all" }, { do: "resume", input: { runId: "run_1" }, options: "all" },
    { do: "status", input: { runId: "run_1" } }, { do: "validate", input: script }, { do: "port" },
  ]],
  ["nothing is asked", []],
  ["list without an input", [{ do: "list" }]],
  ["list without a limit", [{ do: "list", input: {} }]],
  ["list of none", [{ do: "list", input: { limit: 0 } }]],
  ["status without an input", [{ do: "status" }]],
  ["status without an id", [{ do: "status", input: {} }]],
  ["status of an empty id", [{ do: "status", input: { runId: "" } }]],
  ["status that finds no run", [{ do: "status", answer: { response: "No workflow run found.", traceId: "trace_deps" } }]],
  ...["run", "resume"].flatMap((method) => Object.keys(OPTIONS).map((options) => [
    `${method} with options ${options}`, [{ do: method, input: method === "run" ? script : { runId: "run_1" }, options }],
  ])),
  ["run with arguments", [{ do: "run", input: { ...script, args: { a: [1, "two"] } } }]],
  ["run with null arguments", [{ do: "run", input: { ...script, args: null } }]],
  ["run that resumes", [{ do: "run", input: { ...script, resumeFromRunId: "run_1" } }]],
  ...["run", "status"].flatMap((method) => STATUSES.map((status) => [
    `${method} answers ${status}`, [{ do: method, input: method === "run" ? script : { runId: "run_9" }, answer: answered(status) }],
  ])),
  ...["list", "run", "resume", "status", "validate"].map((method) => [
    `${method} fails`, [{ do: method, input: { list: {}, resume: { runId: "run_1" }, status: {} }[method] ?? script, fails: `${method} failed` }, { do: "list", input: {} }],
  ]),
  ["the port asks first", [{ do: "port" }, { do: "list", input: {} }, { do: "port" }]],
  ["the port asks twice", [{ do: "port" }, { do: "port" }]],
  ["the getter fails once", [{ do: "getter fails" }, { do: "list", input: {} }, { do: "list", input: {} }, { do: "port" }]],
  ["the getter fails for the port", [{ do: "getter fails" }, { do: "port" }, { do: "port" }, { do: "list", input: {} }]],
  ["the maker fails once", [{ do: "maker fails" }, { do: "list", input: {} }, { do: "list", input: {} }]],
  ["the deps change before the first use", [{ do: "change" }, { do: "list", input: {} }]],
  ["the deps change after the first use", [{ do: "list", input: {} }, { do: "change" }, { do: "list", input: {} }]],
];

const names = new Set(CASES.map(([name]) => name));
if (names.size !== CASES.length || only.some((name) => !names.has(name))) throw new Error("a case is named twice or not known");
const rows = [];
for (const [name, ops] of CASES) if (!only.length || only.includes(name)) rows.push(await play(name, ops));
if (only.length) {
  const fields = (process.env.PROBE_FIELDS ?? "case").split(",");
  const whats = (row) => row.calls.map(([what]) => what);
  for (const row of rows) console.log(JSON.stringify(Object.fromEntries(fields.map((field) => [field, field === "whats" ? whats(row) : row[field]]))));
} else {
  const plain = new Set(rows[0].calls.map(([what]) => what));
  for (const what of ["port made", "bridge", "getter", "runtime made", "list", "run", "resume", "status", "validate", "event reached the caller"]) {
    if (!plain.has(what)) throw new Error(`the plain case did not reach the recorder "${what}"`);
  }
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (/[^\x00-\x7e]/.test(text)) throw new Error("a character outside ASCII stands in the record");
  if (/\/media\/|\/home\//.test(text)) throw new Error("a path of this machine stands in the record");
  fs.writeFileSync(OUT, text, { flag: "wx" });
  console.log(`${rows.length} rows, ${text.length} bytes`);
}
