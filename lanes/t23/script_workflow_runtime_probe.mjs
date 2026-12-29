// Lane t23 run 65: the ORIGINAL's bootstrap/src/app/script-workflow-runtime.ts (its compiled copy), whole. NO PROGRAM IS
// STARTED, no runtime of an agent is built, no model and no address is asked: the reading of the script, the child's run, the
// builder of an agent's runtime and the default concurrency are replaced by doubles before the original is loaded; the
// store, the parent's runtime and the boundary are doubles that are handed in. Schemas, prepare, format and utils are the original's.
// One JSON object per line: {case, input, results, calls, late}
//   input:   concurrency; store ("none": a store without workflows); seed {runs, activities, cached}; fails [[method, nth call]];
//            agents: how the agents behave, by their prompt: {response, throws, persistThrows, buildThrows, selection, messages,
//            events, waits (for the step "release"), untilCancelled}; ops: [{method, argument, options, script, steps, ends}]
//            steps of the child: {event}, {request}, {together: [requests]}, {open: request} (not awaited), {release: true},
//            {cancel: true} (the caller's signal; the child's run ends there); ends: {value} or {error}
//   results: for each op {answer} or {throws: {name, message}}, and "replies": what each request was answered, by its step
//   calls:   every call of a double until the last op ended, in order; "late": those after it, until all is still.
// A stack is the text STACK. The clock stands at 5000. A UUID is a count.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_runtime_probe.mjs CASE ...   (a small run: the
//      fields named in PROBE_FIELDS, by commas)      the same without a case (the record)
import fs from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_runtime_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

let now;
const copy = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));
const told = (...entry) => { now.calls.push(copy(entry)); };
const settle = async () => { for (let i = 0; i < 20; i += 1) await new Promise((done) => setImmediate(done)); };

Date.now = () => 5000;
Object.defineProperty(globalThis.crypto, "randomUUID", {
  value: () => `00000000-0000-4000-8000-${String((now.uuid += 1)).padStart(12, "0")}`,
});

async function runChild(input) {
  told("child", { args: input.args, budgetTotal: input.budgetTotal, script: input.document.path, signal: input.signal !== undefined, workingDirectory: input.workingDirectory });
  const { op, replies } = now;
  const ask = async (request) => {
    const at = replies.push(null) - 1;
    try {
      const value = await input.handleRequest({ id: `r${at}`, ...request });
      replies[at] = value === undefined ? {} : { value: copy(value) };
    } catch (error) {
      replies[at] = { error: error.message };
    }
  };
  for (const step of op.steps ?? []) {
    if (step.event) await input.handleEvent(step.event);
    else if (step.request) await ask(step.request);
    else if (step.together) await Promise.all(step.together.map(ask));
    else if (step.open) { ask(step.open); await settle(); }
    else if (step.release) { for (const free of now.waiting.splice(0)) free(); await settle(); }
    else if (step.cancel) { now.controller.abort(); throw input.signal.reason; }
    else throw new Error("an unknown step");
  }
  if (op.ends?.error !== undefined) throw new Error(op.ends.error);
  return { stderr: "", value: op.ends?.value };
}

function buildAgent(input) {
  const { childSessionId, deps, request, traceContext, ...more } = input;
  const how = now.input.agents?.[request.prompt] ?? {};
  told("build", { childSessionId, deps: deps === now.deps ? "THIS FILE'S OWN" : "OTHERS", request, more: Object.keys(more), trace: trace(traceContext) });
  if (how.buildThrows) throw new Error(how.buildThrows);
  let sink;
  return {
    async ensureSessionPersistedForExternalActivity(prompt, options) {
      told("persist", { childSessionId, prompt, options: Object.keys(options), trace: trace(options.traceContext) });
      if (how.persistThrows) throw new Error(how.persistThrows);
    },
    subscribeEvents(sinks) {
      told("subscribe", { childSessionId, sinks: Object.keys(sinks) });
      sink = sinks.onSessionEvent;
      return () => { told("unsubscribe", { childSessionId }); };
    },
    async executeTurn(prompt, attachments, { abortSignal, traceContext: turnTrace, ...options }) {
      told("turn", { childSessionId, prompt, attachments: attachments !== undefined, options, signal: abortSignal === undefined ? "none" : abortSignal.aborted ? "aborted" : "open", trace: trace(turnTrace) });
      for (let i = 0; i < (how.events ?? 0); i += 1) sink?.({ probe: i });
      if (how.waits) await new Promise((free) => now.waiting.push(free));
      abortSignal?.throwIfAborted();
      if (how.untilCancelled) await new Promise((_, stop) => abortSignal.addEventListener("abort", () => stop(abortSignal.reason)));
      if (how.throws) throw new Error(how.throws);
      return { response: how.response ?? "done", traceId: "trace_turn", turnId: "turn_1" };
    },
    getSessionModelSelection() { told("selection", { childSessionId }); return how.selection; },
  };
}
const trace = (context) => ({ traceId: context.traceId, sessionId: context.sessionId, attributes: context.attributes });

function makeStore(input) {
  const seed = copy(input.seed ?? {});
  const runs = new Map((seed.runs ?? []).map((run) => [run.id, run]));
  const activities = new Map((seed.activities ?? []).map((activity) => [activity.id, activity]));
  const count = {};
  const bare = (value) => {
    const seen = copy(value);
    for (const error of [seen?.failure, seen?.error, seen?.payload, seen?.payload?.error]) if (error?.stack) error.stack = "STACK";
    return seen;
  };
  const method = (name, work) => async (argument) => {
    told(name, bare(argument));
    count[name] = (count[name] ?? 0) + 1;
    if ((input.fails ?? []).some(([failing, nth]) => failing === name && nth === count[name])) throw new Error("the store is down");
    return copy(work(argument));
  };
  const lay = (map) => ({ id, ...more }) => { const old = map.get(id); if (old) for (const [key, value] of Object.entries(more)) if (value !== undefined) old[key] = value; return old; };
  const store = {
    messages: method("messages", ({ sessionID }) => now.input.messages ?? []),
    listScriptWorkflowRuns: method("listScriptWorkflowRuns", ({ limit }) => [...runs.values()].slice(0, limit)),
    getScriptWorkflowRun: method("getScriptWorkflowRun", (id) => runs.get(id)),
    listScriptWorkflowActivities: method("listScriptWorkflowActivities", ({ runId }) => [...activities.values()].filter((one) => one.runId === runId)),
    upsertScriptWorkflowDefinition: method("upsertScriptWorkflowDefinition", (one) => one),
    updateScriptWorkflowRun: method("updateScriptWorkflowRun", lay(runs)),
    updateScriptWorkflowActivity: method("updateScriptWorkflowActivity", lay(activities)),
    appendScriptWorkflowEvent: method("appendScriptWorkflowEvent", (one) => one),
    findCachedScriptWorkflowActivity: method("findCachedScriptWorkflowActivity", ({ callPath }) => seed.cached?.[callPath]),
    createSessionTaskLink: method("createSessionTaskLink", (one) => one),
  };
  if (input.store === "none") return store;
  store.createScriptWorkflowRun = method("createScriptWorkflowRun", (one) => {
    const run = { budgetSpent: 0, createdAt: 5000, kind: "script", status: "queued", updatedAt: 5000, ...copy(one) };
    runs.set(run.id, run);
    return run;
  });
  store.createScriptWorkflowActivity = method("createScriptWorkflowActivity", (one) => {
    const activity = { attempt: 1, createdAt: 5000, status: "queued", updatedAt: 5000, ...copy(one) };
    activities.set(activity.id, activity);
    return activity;
  });
  return store;
}

globalThis.probe = {
  runChild,
  buildAgent,
  concurrency: () => { told("concurrency"); return now.input.concurrency ?? 4; },
  async readDocument(stableHash, { fileSystemPort, scriptPath, traceContext }) {
    told("read", { fileSystemPort, scriptPath, trace: traceContext.traceId });
    if (now.op.script?.throws) throw new Error(now.op.script.throws);
    const content = CONTENT;
    return { body: "\nreturn 1;", content, hash: stableHash(content), meta: { name: "Demo", description: "A demo", phases: [] }, path: scriptPath };
  },
};
const CONTENT = 'export const meta = {"name":"Demo","description":"A demo"};\nreturn 1;';
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const DOUBLES = {
  "./script-workflow-meta.js": `import { stableHash } from ${JSON.stringify(`file://${DIST}/app/script-workflow-meta.js`)};
export { stableHash };
export const readWorkflowScriptDocument = (input) => globalThis.probe.readDocument(stableHash, input);`,
  "./script-workflow-process.js": "export const runScriptWorkflowChild = globalThis.probe.runChild;",
  "./script-workflow-child-runtime.js": "export const createScriptWorkflowAgentRuntime = globalThis.probe.buildAgent;",
  "./workflow-default-concurrency.js": "export const resolveWorkflowDefaultConcurrency = globalThis.probe.concurrency;",
};
await import("./node_ts_hooks.mjs");
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith("/app/script-workflow-runtime.js") && Object.hasOwn(DOUBLES, specifier)) {
      return { url: `double:${specifier}`, shortCircuit: true };
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (url.startsWith("double:")) return { format: "module", source: DOUBLES[url.slice(7)], shortCircuit: true };
    return next(url, context);
  },
});
const { ScriptWorkflowRuntime } = await import(`${DIST}/app/script-workflow-runtime.js`);

async function play(name, input) {
  now = { input, calls: [], uuid: 0, waiting: [], replies: [], controller: new AbortController() };
  const store = makeStore(input);
  now.deps = {
    fileSystemPort: "THE PARENT'S", sessionId: "sess_parent", sessionStore: store, workingDirectory: "/work/project",
    traceContext: { traceId: "trace_deps", spanId: "0000000000000001", turnId: "turn_deps" },
    prepareUserExecutionBoundary: async (options) => {
      told("boundary", options === undefined ? "no options" : { signal: options.abortSignal !== undefined, trace: options.traceContext?.traceId });
      if (input.boundaryThrows) throw new Error(input.boundaryThrows);
    },
    runtime: {
      async ensureSessionPersistedForExternalActivity(text, options) {
        told("parent persist", { text, options: Object.keys(options), trace: options.traceContext.traceId });
        if (input.parentThrows) throw new Error(input.parentThrows);
      },
    },
  };
  const runtime = new ScriptWorkflowRuntime(now.deps);
  const results = [];
  for (const op of input.ops) {
    now.op = op;
    const options = op.options && {
      ...(op.options.signal ? { abortSignal: now.controller.signal } : {}),
      ...(op.options.trace ? { traceContext: { traceId: op.options.trace, spanId: "0000000000000002" } } : {}),
      ...(op.options.onEvent ? { onEvent: () => { told("sink"); } } : {}),
    };
    if (op.options?.signal === "cancelled") now.controller.abort();
    try {
      const answer = await (op.argument === undefined ? runtime[op.method]() : runtime[op.method](op.argument, options));
      const response = answer.response.replace(/"stack":"(?:[^"\\]|\\.)*"/g, '"stack":"STACK"');
      results.push({ answer: copy({ ...answer, response }) });
    } catch (error) {
      results.push({ throws: { name: error.name, message: error.message } });
    }
  }
  const early = now.calls.length;
  await settle();
  for (const free of now.waiting.splice(0)) free();
  await settle();
  return { case: name, input, results, replies: now.replies, calls: now.calls.slice(0, early), late: now.calls.slice(early) };
}

const { CASES } = await import("./script_workflow_runtime_cases.mjs");
const names = new Set(CASES.map(([name]) => name));
if (names.size !== CASES.length || only.some((name) => !names.has(name))) throw new Error("a case is named twice or not known");
const rows = [];
for (const [name, input] of CASES) if (!only.length || only.includes(name)) rows.push(await play(name, input));
if (only.length) {
  const fields = (process.env.PROBE_FIELDS ?? "case").split(",");
  for (const row of rows) console.log(JSON.stringify(Object.fromEntries(fields.map((field) => [field, field === "methods" ? row.calls.map(([method]) => method) : row[field]]))));
} else {
  const plain = new Set(rows[0].calls.map(([method]) => method));
  for (const method of ["boundary", "read", "parent persist", "child", "build", "persist", "turn", "createSessionTaskLink", "concurrency"]) {
    if (!plain.has(method)) throw new Error(`the plain case did not reach the double "${method}"`);
  }
  const text = rows.map((row) => `${JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`).join("");
  if (/\/media\/|\/home\//.test(text)) throw new Error("a path of this machine stands in the record");
  fs.writeFileSync(OUT, text, { flag: "wx" });
  console.log(`${rows.length} rows, ${text.length} bytes`);
}
