// Lane t23 run 63: the ORIGINAL's bootstrap/src/app/script-workflow-child-runtime.ts (its compiled copy), whole. NO RUNTIME
// OF AN AGENT IS BUILT, no program is started and no address is asked: the constructor of the runtime, the five
// constructors of the adapters and `tmpdir` are replaced by recorders before the original is loaded.
// One JSON object per line:
//   {case, input, config, deps, made, parent, sink, tmpdirAsked}   or   {case, input, throws, made, parent}
//   input:  parentConfig, selection, shell (what the parent answers; not there: it answers undefined), request, overrides,
//           env (not there: the host hands none in), network, features, skills, skillOverrides, pluginSkillRoots,
//           additionalDirectories, given: {deps, options, input: the NAMES of the ports that are handed in},
//           submitSchema, interactionDescription, trace, browser ("answers", "answers none", "has no such function")
//   config: what the constructor got; a member that is undefined is not there.
//   deps:   the same for its ports: "given deps NAME", "given options NAME", "given input NAME", "parent NAME",
//           "child NAME" (from the parent's createChildClientPorts), "made NAME" (a new adapter), or a plain value.
//   made:   [name, options] of each new adapter, in order; an environment that is the process's is "THE PROCESS'S".
//   parent: [method, argument] of each call of the parent's runtime while the child is built, in order.
//   sink:   the parent's calls when the child's event sink gets one event.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_child_runtime_probe.mjs CASE ...   (a small run:
//      the fields named in PROBE_FIELDS, by commas)      the same without a case (the record)
import fs from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_child_runtime_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

let current;
const label = (text) => ({ toJSON: () => text });
const adapter = (name) => (options) => {
  const seen = { ...options };
  for (const key of ["env", "processEnv"]) if (seen[key] === process.env) seen[key] = "THE PROCESS'S";
  current.made.push(options === undefined ? [name] : [name, seen]);
  return label(`made ${name}`);
};
globalThis.probe = {
  adapter,
  AgentRuntime: class {
    constructor(...args) {
      if (args.length !== 3) throw new Error("another constructor than the one that is known");
      current.built = args;
    }
  },
  tmpdir: () => { current.tmpdirAsked += 1; return "/work/tmp"; },
};
const DOUBLES = {
  "node:os": "export const tmpdir = globalThis.probe.tmpdir;",
  "@zcode/core": "export const AgentRuntime = globalThis.probe.AgentRuntime;",
  "@zcode/adapters/context": "export const createNodeContextSourceAdapter = globalThis.probe.adapter('context');",
  "@zcode/adapters/exec": "export const createNodeExecutionAdapter = globalThis.probe.adapter('exec');",
  "@zcode/adapters/fs": "export const createNodeFileSystemAdapter = globalThis.probe.adapter('fs');",
  "@zcode/adapters/http": "export const createNodeWebFetchHttpClientAdapter = globalThis.probe.adapter('http');",
  "@zcode/adapters/skills": "export const createNodeSkillAdapter = globalThis.probe.adapter('skills');",
};
await import("./node_ts_hooks.mjs");
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith("/app/script-workflow-child-runtime.js") && Object.hasOwn(DOUBLES, specifier)) {
      return { url: `double:${specifier}`, shortCircuit: true };
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (url.startsWith("double:")) return { format: "module", source: DOUBLES[url.slice(7)], shortCircuit: true };
    return next(url, context);
  },
});
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const { createScriptWorkflowAgentRuntime } = await import(`${DIST}/app/script-workflow-child-runtime.js`);

const shell = (name) => ({ dialect: "posix", source: "auto-detected", display: { name } });
const PARENT = {
  mode: "build", systemPrompt: "the parent's prompt", agentName: "zcode-agent", maxTurns: 30,
  toolAllowlist: ["Read", "Bash"], toolDisallowlist: ["Write"], subagents: { enabled: true, autoBackgroundMs: 5 },
  taskType: "interactive", parentSessionId: "sess_grandparent", dynamicWorkflowEnabled: true,
  dynamicWorkflowToolsOnDemand: true, modelSelection: { providerId: "old", modelId: "old-model" },
  bashShellSelection: shell("old"), workingDirectory: "/work/old", language: "en",
  additionalDirectories: ["/work/more"], workspacePath: "/work/ws",
};
const BASE = {
  parentConfig: PARENT,
  selection: { providerId: "parent", modelId: "parent-model", options: { reasoningLevel: "high" } },
  shell: shell("zsh"),
  request: { prompt: "do it" },
  env: { A: "1" },
  network: { timeout: 1000 },
  features: { skill: true },
  skills: { enabled: true, roots: [] },
  pluginSkillRoots: [],
  given: { deps: [], options: [], input: [] },
  trace: { traceId: "trace_1", turnId: "turn_1" },
};
const ALL_DEPS = ["agentTelemetry", "artifactStore", "contextSourcePort", "httpClientPort", "pdfDocumentPort", "mcpPort"];
const ALL_OPTIONS = ["contextSourcePort", "executionPort", "fileSystemPort", "httpClientPort", "skillPort",
  "onToolExecResource", "resolveEffectiveModelSelection", "providerRuntimeHeadersPort", "permissionBroker"];
const ALL_INPUT = ["workflowSubmitPort", "workflowEscalatePort", "modelRequestAdmission"];
const request = (opts) => ({ request: { prompt: "do it", opts } });
const given = (more) => ({ given: { deps: [], options: [], input: [], ...more } });
const without = (...names) => Object.fromEntries(Object.entries(PARENT).filter(([name]) => !names.includes(name)));

const CASES = [
  ["plain", {}],
  ["empty options", request({})],
  ["a request with everything", request({ agentType: "reviewer", label: "Review it", maxTurns: 7, model: "p/m", systemPrompt: "the request's prompt", tools: ["Grep"] })],
  ["a request without tools clears the allow list", request({ agentType: "reviewer" })],
  ["a request with an empty list of tools", request({ tools: [] })],
  ["a request with an empty prompt", request({ systemPrompt: "" })],
  ["a request with an empty agent type", request({ agentType: "" })],
  ["a request with an empty label", request({ label: "", agentType: "reviewer" })],
  ["a parent with nothing", { parentConfig: {}, selection: undefined, shell: undefined }],
  ["a parent without a prompt", { parentConfig: without("systemPrompt") }],
  ["a parent without a prompt, a request with one", { parentConfig: without("systemPrompt"), ...request({ systemPrompt: "the request's prompt" }) }],
  ["a model with a level in its name", request({ model: "p/m/high" })],
  ["a model with blanks", request({ model: " p/m " })],
  ["a model without a provider", request({ model: "m" })],
  ["a model with an empty provider", request({ model: "/m" })],
  ["a provider without a model", request({ model: "p/" })],
  ["an empty model", request({ model: "" })],
  ["an override of the mode", { overrides: { mode: "guarded" } }],
  ["an override of the deny list", { overrides: { toolDisallowlist: ["CreateWorkflow", "Agent"] } }],
  ["an override of the allow list over the request's", { overrides: { toolAllowlist: ["Bash"] }, ...request({ tools: ["Grep"] }) }],
  ["an override of every fixed member", {
    overrides: {
      agentName: "other", maxTurns: 1, mode: "edit", modelSelection: { providerId: "o", modelId: "om" },
      bashShellSelection: shell("fish"), parentSessionId: "sess_other", subagents: { enabled: true },
      taskType: "subagent_child", dynamicWorkflowToolsOnDemand: true, toolAllowlist: ["Edit"], workingDirectory: "/work/other",
    },
    ...request({ agentType: "reviewer", maxTurns: 7, model: "p/m", tools: ["Grep"] }),
  }],
  ["an override of an inherited member", { overrides: { language: "de", dynamicWorkflowEnabled: false, additionalDirectories: [] } }],
  ["an override of the prompt", { overrides: { systemPrompt: "the override's" }, ...request({ systemPrompt: "the request's prompt" }) }],
  ["a workflow actor", { overrides: { workflowActor: { name: "critic", persona: "You check." } } }],
  ["a workflow actor, a request with a prompt", { overrides: { workflowActor: { name: "critic" } }, ...request({ systemPrompt: "the request's prompt" }) }],
  ["a workflow actor and an override of the prompt", { overrides: { workflowActor: {}, systemPrompt: "the override's" } }],
  ["a description of its own", { interactionDescription: "critic (s1@1)", ...request({ label: "Review it", agentType: "reviewer" }) }],
  ["a label", request({ label: "Review it" })],
  ["an agent type and no label", request({ agentType: "reviewer" })],
  ["no turn", { trace: { traceId: "trace_1" } }],
  ["every port of the dependencies", given({ deps: ALL_DEPS })],
  ["every port of the options", given({ options: ALL_OPTIONS })],
  ["every port of both", given({ deps: ALL_DEPS, options: ALL_OPTIONS })],
  ["every port of the call", { ...given({ input: ALL_INPUT }), submitSchema: { type: "object" } }],
  ["a schema without its port", { submitSchema: { type: "object" } }],
  ["a submit port without a schema", given({ input: ["workflowSubmitPort"] })],
  ["a browser that derives a port", { browser: "answers" }],
  ["a browser that derives none", { browser: "answers none" }],
  ["a browser without the function", { browser: "has no such function" }],
  ["no environment", { env: undefined }],
  ["an empty environment", { env: {} }],
  ["a network", { network: { httpProxy: "http://127.0.0.1:1", noProxy: "localhost", caCertFile: "/work/ca.pem", timeout: 7 } }],
  ["the feature of skills off", { features: { skill: false }, ...given({ options: ["skillPort"] }) }],
  ["skills off", { skills: { enabled: false, roots: [] }, ...given({ options: ["skillPort"] }) }],
  ["roots and disabled paths of skills", {
    additionalDirectories: ["/work/more", "/work/most"], skills: { enabled: true, roots: ["/work/skills", "relative"] },
    pluginSkillRoots: [{ path: "/work/plugin/skills", scope: "user", source: "plugin", priority: 5, pluginId: "browser-use@store" }],
    skillOverrides: { "/work/a/SKILL.md": { enable: false }, "/work/b/SKILL.md": { enable: true }, "/work/c/SKILL.md": {} },
  }],
];

const names = (kind, list) => Object.fromEntries(list.map((name) => [name, label(`given ${kind} ${name}`)]));
async function run([name, more]) {
  const input = { ...BASE, ...more };
  current = { made: [], parent: [], tmpdirAsked: 0 };
  const asked = (method, answer) => (argument) => {
    current.parent.push(argument === undefined ? [method] : [method, argument]);
    return answer;
  };
  const deps = {
    ...names("deps", input.given.deps),
    ...names("deps", ["fileSystemPort", "imageProcessorPort", "logger", "modelFactory", "permissionService", "sessionStore"]),
    appOptions: {
      ...names("options", input.given.options),
      additionalDirectories: input.additionalDirectories, env: input.env,
    },
    appVersion: "1.2.3",
    configResult: { config: { network: input.network, features: input.features, skills: input.skills, skillOverrides: input.skillOverrides } },
    pluginSkillRoots: input.pluginSkillRoots,
    runtime: {
      getSessionModelSelection: asked("getSessionModelSelection", input.selection),
      getSessionShellSelection: asked("getSessionShellSelection", input.shell),
      getSessionEventStore: asked("getSessionEventStore", label("parent eventStore")),
      createChildClientPorts: asked("createChildClientPorts", {
        permissionBroker: label("child permissionBroker"), providerRuntimeHeadersPort: label("child providerRuntimeHeadersPort"),
      }),
      notifyExternalChildSessionEvent: asked("notifyExternalChildSessionEvent", Promise.resolve()),
    },
    runtimeConfig: input.parentConfig,
    sessionId: "sess_parent",
    storageRoot: "/work/storage",
    workingDirectory: "/work/project",
  };
  if (deps.agentTelemetry) deps.agentTelemetry.captureCausation = () => "the causation";
  const browser = input.browser && label("given input browserControlPort");
  if (input.browser === "answers") browser.forChildSession = (argument) => { current.parent.push(["forChildSession", argument]); return label("child browserControlPort"); };
  if (input.browser === "answers none") browser.forChildSession = (argument) => { current.parent.push(["forChildSession", argument]); return undefined; };
  const row = { case: name, input };
  try {
    createScriptWorkflowAgentRuntime({
      childSessionId: "sess_child", deps, request: input.request, traceContext: input.trace,
      configOverrides: input.overrides, interactionDescription: input.interactionDescription,
      workflowSubmitSchema: input.submitSchema, browserControlPort: browser, ...names("input", input.given.input),
    });
  } catch (error) {
    return { ...row, throws: { name: error.name, message: error.message }, made: current.made, parent: current.parent };
  }
  const [session, config, ports] = current.built;
  if (session !== "sess_child") throw new Error(`${name}: another session`);
  const { eventSink, ...others } = ports;
  if (Object.keys(eventSink).join() !== "onSessionEvent") throw new Error(`${name}: another event sink`);
  const parent = current.parent;
  current.parent = [];
  await eventSink.onSessionEvent({ type: "an event" });
  return { ...row, config, deps: others, made: current.made, parent, sink: current.parent, tmpdirAsked: current.tmpdirAsked };
}

const ascii = (text) => text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const rows = [];
for (const one of CASES) if (!only.length || only.includes(one[0])) rows.push(await run(one));
if (only.length) {
  const fields = (process.env.PROBE_FIELDS ?? "case").split(",");
  for (const row of rows) console.log(ascii(JSON.stringify(Object.fromEntries(fields.map((field) => [field, row[field]])))));
} else {
  const plain = rows.find((row) => row.case === "plain");
  if (plain.config?.mode !== "yolo" || plain.made.map(([name]) => name).join() !== "context,exec,fs,http,skills") {
    throw new Error("the plain case did not reach the recorders");
  }
  if (new Set(rows.map((row) => row.case)).size !== CASES.length) throw new Error("two cases with one name");
  const text = rows.map((row) => ascii(JSON.stringify(row)) + "\n").join("");
  if (/\/media\/|\/home/.test(text)) throw new Error("a fact of the machine in the record");
  fs.writeFileSync(OUT, text);
  console.log(`${rows.length} rows, ${text.length} bytes`);
}
