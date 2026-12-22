// Lane t23 run 6: the ORIGINAL's cli/src/command-center/create.ts (`createCommandCenter`) with a
// fixed application and fixed dependencies (its own seams). One JSON object per line:
//   { input, absent, set, result | error, calls }
// input: the prompt text, or { text, attachments?, modelSelection? }.
// absent: the members the application (`app.NAME`) or the dependencies (`deps.NAME`) do not have.
// set: the values that differ from DEFAULTS (first line of the record); `fail` names the member
// that throws Error("NAME failed").
// calls: [member, argument] in order; a signal or an event sink in an argument is written true.
// /login and /logout with a login service are not recorded: that service is banned in the port.
// TZ is UTC for the times of `/dwf`. Nothing is read or written but the record.
// Run: ./x js lanes/t23/command_center_probe.ts  (writes lanes/t23/command_center_probe.out)
import { writeFileSync } from "node:fs";
process.env.TZ = "UTC";
const { createCommandCenter } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/command-center/create.ts"
);
type Json = any;
const GOAL = { objective: "ship it", sessionID: "sess-1", status: "active", summaryTitle: null, targetID: "t-1", tokenBudget: null, tokensUsed: 12, timeUsedSeconds: 3, time: { created: 1, updated: 2 } };
const MODELS = [
  { ref: { providerId: "p", modelId: "m/1" }, label: "M One", properties: {}, reasoning: { levels: [{ value: "low", label: "Low" }, { value: "high", label: "High" }], defaultLevel: "high" } },
  { ref: { providerId: "p", modelId: "m$2" }, label: "M Two", providerLabel: "Prov", properties: {}, disabledReason: "no key" },
  { ref: { providerId: "q", modelId: "bare" }, label: "Bare", properties: {} },
  { ref: { providerId: "q", modelId: "nodef" }, label: "NoDef", properties: {}, reasoning: { levels: [{ value: "low", label: "Low" }] } },
];
const plugin = (id: string, extra: Json = {}) => ({
  id, name: id.split("@")[0], marketplace: id.split("@")[1], enabled: true, source: "cache", commandRootCount: 1, skillCount: 2, skillRootCount: 1,
  components: [], dataPath: "/d", declaredMcpServerNames: [], mcpServerNames: [], hookDetails: [], manifestPath: "/m", rootPath: "/r", ...extra,
});
const PLUGINS = [
  plugin("zeta-tool@mk", { version: "1.2.0", description: "Zeta", mcpServerNames: ["a", "b"] }),
  plugin("alpha@mk", { enabled: false }),
  plugin("github-api@other", { version: "0.1.0" }),
];
const RUNS = [
  { runId: "dwfrun_1", label: "First", updatedAt: 1766390400000, status: "running", resumable: false },
  { runId: "dwfrun_2", label: "dwfrun_2", status: "stopped", stopReason: "provider", failureCode: "rate", failureMessage: "slow down", resumable: true },
  { runId: "dwfrun_3", status: "errored", failureMessage: "boom", resumable: false },
  { runId: "dwfrun_4", status: "completed", failureCode: "odd", resumable: false },
];
const DEFAULTS: Record<string, Json> = {
  mode: "build", appMode: "build", locale: null, appLocale: "en-US", model: "p/m/1", theme: "dark", level: "high", levels: ["disabled", "enabled", "Low", "high"],
  models: MODELS, currentModel: MODELS[0], target: GOAL, cleared: true, statusTarget: GOAL, continuation: null,
  plugins: PLUGINS, removed: { id: "alpha@mk", name: "alpha" },
  mcp: { zed: { status: "connected", toolCount: 1, transport: "stdio", updatedAt: "x" }, Abc: { status: "failed", toolCount: 0, transport: "http", updatedAt: "x", error: "refused" } },
  mcpOne: { status: "connected", toolCount: 2, transport: "sse", updatedAt: "x" },
  checkpoints: [
    { checkpointId: "ckpt_0123456789abcdef", messageId: "msg_0123456789abcdef", scope: "turn", createdAt: 1766390400000, fileCount: 1, preview: "Fix it" },
    { checkpointId: "c2", messageId: "msg_0123456789abcdef", scope: "turn", createdAt: "2026-12-22T08:30:00Z", fileCount: 2, coveredByCompact: true, compactBoundaryId: "b-1" },
    { checkpointId: "c3", messageId: "m3", scope: "turn", createdAt: "not a date", coveredByCompact: true },
  ],
  sessions: [
    { id: "sess_0123456789abcdef", directory: "/w", title: "A title", updatedAt: 1766390400000, parentId: "sess_fedcba9876543210" },
    { id: "s2", directory: "/w", title: "", updatedAt: 0 },
  ],
  skills: [
    { name: "one", description: "Does one", path: "/s/one", scope: "user", source: "zcode" },
    { name: "two", qualifiedName: "plug:two", description: "Does two", whenToUse: "When two.", path: "/s/two", scope: "plugin", source: "plugin" },
  ],
  commands: [{ name: "hello", description: "Says hello", argumentHint: "<who>", path: "/c/hello.md", scope: "project", source: "zcode" }],
  commandContent: "Say hello to $ARGUMENTS.",
  expert: { response: "expert text" }, runs: RUNS, resumeRun: { ok: true, runId: "dwfrun_9" }, cancel: { cancelled: true, status: "cancelled", taskId: "x" },
  resumed: { appliedMessageCount: 3, directory: "/w", interruptedToolCount: 1, messageCount: 4, partCount: 9 },
  transcript: [{ content: "hi", role: "user" }], submitted: { response: "answered" },
  localeResult: { locale: "zh-CN", requestedLocale: "zh-CN", configPath: "/cfg" }, setModelResult: { model: "p/m/1" }, setLevelResult: { thoughtLevel: "Low" }, workflowMode: null,
};
const OPTIONAL_DEPS = ["forkApp", "listSessions", "listCustomCommands", "listSkills", "loadCustomCommand", "newApp", "recordInputHistory", "saveDefaultModelSelection", "setLocale", "setMode", "getMode", "getLocale"];

type Case = [input: Json, absent?: string[], set?: Record<string, Json>];
const app = (name: string) => `app.${name}`;
const APP_ONLY_LOCALE = ["deps.setLocale"];
const cases: Case[] = [
  ["hello there"], ["hello there", ["deps.getMode", app("getModel")], { submitted: { response: "r", mode: "plan", model: "x/y", traceId: "t", turnId: "u" } }],
  [{ text: "see", attachments: [{ type: "image", path: "/i.png" }] }], [{ text: "/goal", attachments: [{ type: "image", path: "/i.png" }] }], [{ text: "/goal", attachments: [] }],
  ["hello", [], { fail: "submitPrompt" }],
  // Goal.
  ["/goal"], ["/goal", [], { target: null }], ["/goal", [], { target: { ...GOAL, status: "budget_limited", tokenBudget: 500, tokensUsed: undefined, timeUsedSeconds: undefined } }],
  ["/goal", [], { target: { ...GOAL, tokenBudget: undefined, tokensUsed: undefined, timeUsedSeconds: 0 } }], ["/target"], ["/goal", [app("clearTarget")]], ["/goal", [app("readTarget")]],
  ["/goal pause"], ["/goal PAUSE now", [], { statusTarget: null }], ["/goal resume"], ["/goal resume", [], { statusTarget: null }], ["/goal resume", [], { continuation: { response: "went on", traceId: "t2" } }],
  ["/goal resume", [app("continueActiveTarget")]], ["/goal resume", [], { mode: "plan" }], ["/goal clear"], ["/goal clear", [], { cleared: false }],
  ["/goal write the docs"], ["/goal write the docs", [], { target: null }], ["/goal write the docs", [], { target: null, continuation: { response: "done", mode: "plan" } }], ["/goal  Replace   new   goal "], ["/goal replace"],
  ["/goal replacement parts", [], { target: null }], ["/goal " + "long ".repeat(40), [], { target: { ...GOAL, objective: "old ".repeat(40) } }], ["/goal x", [], { target: null, fail: "setTarget" }],
  // Expert.
  ["/expert"], ["/expert status run-1", [], { expert: { response: "s", traceId: "te" } }], ["/expert", [app("expertWorkflowStatus")]], ["/expert STOP"], ["/expert cancel  run-2 "], ["/expert stop", [app("stopExpertWorkflow")]],
  ["/expert resume run-3"], ["/expert resume", [], { mode: "guarded" }], ["/expert resume", ["deps.setMode"]], ["/expert resume", [app("resumeExpertWorkflow")]], ["/expert Build a thing"], ["/expert Build", [app("runExpertWorkflow")]],
  ["/expert Build", ["deps.getMode"], { appMode: "guarded" }], ["/expert Build", ["deps.getMode", app("getMode")]], ["/expert Build", [], { fail: "runExpertWorkflow" }],
  // Mode, locale.
  ["/mode"], ["/mode", ["deps.getMode"]], ["/mode PLAN"], ["/mode edit"], ["/mode auto"], ["/mode plan", ["deps.setMode"]], ["/mode plan", [], { fail: "setMode" }],
  ["/locale"], ["/locale list", [], { locale: "fa-IR" }], ["/locale status", [app("getLocale")]], ["/locale zh-CN"], ["/locale auto", APP_ONLY_LOCALE, { localeResult: { locale: "en-US", requestedLocale: "auto" } }], ["/locale de"],
  ["/locale zh-CN", ["deps.setLocale", app("setLocale")]], ["/locale zh-CN", [], { fail: "setLocale" }],
  // MCP.
  ["/mcp"], ["/mcp status", [], { mcp: {} }], ["/mcp list", [app("listMcpServers")]], ["/mcp connect"], ["/mcp connect Zed"], ["/mcp connect zed", [app("connectMcpServer")]], ["/mcp connect zed", [], { fail: "connectMcpServer" }],
  ["/mcp disconnect zed"], ["/mcp disconnect zed", [], { mcpOne: null }], ["/mcp disconnect"], ["/mcp disconnect zed", [app("disconnectMcpServer")]], ["/mcp other"], ["/mcp disconnect zed", [], { fail: "disconnectMcpServer" }],
  // Model, effort.
  ["/model"], ["/model list", [app("listThoughtLevels")]], ["/model", [], { models: [], model: "" }], ["/model", [app("setModel")]], ["/model p/m/1"], ["/model p/m$2"], ["/model q/bare"], ["/model q/nodef"], ["/model z/none"], ["/model nonsense"],
  [{ text: "/model x", modelSelection: { providerId: "p", modelId: "m/1", options: { reasoningLevel: "low" } } }], [{ text: "/model x", modelSelection: { providerId: "p", modelId: "m/1", options: { reasoningLevel: "nope" } } }],
  ["/model p/m/1", ["deps.saveDefaultModelSelection"], { setModelResult: { model: "p/m/1", thoughtLevel: "low" } }], ["/model p/m/1", [], { fail: "setModel" }], ["/model p/m/1", [], { fail: "saveDefaultModelSelection" }], ["/model p/m/1", [], { currentModel: null }],
  ["/effort"], ["/variant LIST"], ["/effort low"], ["/effort nothing"], ["/effort high", [], { fail: "setThoughtLevel" }], ["/effort", [], { levels: [] }], ["/effort", [app("listThoughtLevels")]], ["/effort", [app("setThoughtLevel")]],
  ["/effort", [app("getThoughtLevel")]], ["/effort", [], { level: null, appLocale: "zh-CN" }],
  // Plugins.
  ["/plugins"], ["/plugins status", [app("listPlugins")]], ["/plugins", [], { plugins: [], locale: "zh-CN" }], ["/plugins enable alpha@mk"], ["/plugins disable zeta-tool@mk extra"], ["/plugins enable"], ["/plugins disable zeta-tool@mk"],
  ["/plugins enable alpha@mk", [app("setPluginEnabled")]], ["/plugins enable alpha@mk", [], { fail: "setPluginEnabled" }], ["/plugins uninstall alpha@mk"], ["/plugins uninstall alpha@mk --force"], ["/plugins uninstall -f alpha@mk", [], { removed: null }],
  ["/plugins uninstall --force"], ["/plugins uninstall a b -f"], ["/plugins uninstall a a -f"], ["/plugins uninstall alpha@mk -f", [app("uninstallPlugin")]], ["/plugins uninstall alpha@mk -f", [app("listPlugins")]], ["/plugins uninstall x -f", [], { fail: "uninstallPlugin" }], ["/plugins what"],
  // Dynamic workflow runs.
  ["/dwf"], ["/dwf list", [], { runs: [] }], ["/dwf list", [app("listDynamicWorkflowRuns")]], ["/dwf cancel"], ["/dwf cancel", [], { runs: [RUNS[0], { ...RUNS[0], runId: "dwfrun_5", status: "pending", updatedAt: undefined }] }], ["/dwf cancel", [], { runs: [RUNS[2]] }],
  ["/dwf cancel x"], ["/dwf cancel x", [], { cancel: { cancelled: false, status: "completed", taskId: "x" } }], ["/dwf cancel x", [], { cancel: { cancelled: false, status: "completed", reason: "already done", taskId: "x" } }],
  ["/dwf cancel", [app("cancelBackgroundTask")]], ["/dwf cancel", [app("listDynamicWorkflowRuns")]], ["/dwf resume"], ["/dwf resume r1"], ["/dwf resume r1", [app("resumeWorkflowRun")]], ["/dwf resume r1", [], { workflowMode: "disabled" }], ["/dwf cancel x", [], { workflowMode: "disabled" }],
  ...["not_found", "not_resumable", "superseded", "already_running", "script_missing", "script_mismatch", "compile_failed"].map((reason): Case => ["/dwf resume r1", [], { resumeRun: { ok: false, reason, ...(reason === "compile_failed" ? { message: "line 3" } : {}) } }]),
  ["/dwf what"],
  // Sessions and checkpoints.
  ["/rewind"], ["/rewind", [app("listCheckpoints")]], ["/rewind c2"], ["/fork"], ["/fork", [app("listCheckpoints")]], ["/fork latest"], ["/fork c2"], ["/fork c2", ["deps.forkApp"]], ["/fork latest", ["deps.forkApp"]], ["/fork", [], { checkpoints: [] }],
  ["/new"], ["/new x"], ["/new", ["deps.newApp"]], ["/resume"], ["/resume", ["deps.listSessions"]], ["/resume s2"], ["/resume s2", [app("loadSessionTranscript")], { resumed: { appliedMessageCount: 0, directory: "/x", interruptedToolCount: 0, messageCount: 0, partCount: 0, traceId: "tr" } }],
  ["/continue"], ["/resume", [], { sessions: [] }],
  // Prompt commands, skills, help, unknown and custom commands.
  ["/compact"], ["/compact keep names"], ["/init"], ["/init more"], ["/workflow do it"], ["/workflow do it", [], { workflowMode: "disabled" }], ["/workflow", [], { workflowMode: "onDemand" }],
  ["/skill"], ["/skill", ["deps.listSkills"]], ["/skill", [], { skills: [] }], ["/skill", [], { fail: "listSkills" }], ["/skill one do this"], ["/skill one"],
  ["/help"], ["/help goal"], ["/help hello"], ["/help", ["deps.listCustomCommands"], { workflowMode: "disabled" }], ["/help", [], { fail: "listCustomCommands" }],
  ["/hello World"], ["/nothing here", [], { fail: "loadCustomCommand:not found" }], ["/nothing", [], { fail: "loadCustomCommand" }], ["/nothing", ["deps.loadCustomCommand", "deps.listCustomCommands"], { workflowMode: "disabled" }], ["/"],
  ["/goal", ["deps.recordInputHistory"]], ["/goal", [], { fail: "recordInputHistory" }],
];

const plain = (value: Json): Json => {
  if (typeof value === "function" || value instanceof AbortSignal) return true;
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, plain(entry)]));
  return value;
};
const LOG = [JSON.stringify(DEFAULTS)];
for (const [input, absent = [], set = {}] of cases) {
  const values: Record<string, Json> = { ...DEFAULTS, ...set };
  const calls: Json[] = [];
  const method = (name: string, answer: () => Json) => async (...args: Json[]) => {
    calls.push([name, ...plain(args)]);
    const [failing, message = "failed"] = String(values.fail ?? "").split(":");
    if (failing === name) throw new Error(`${name} ${message}`);
    return answer();
  };
  const getter = (key: string) => () => values[key] ?? undefined;
  const theApp: Json = {
    sessionId: "sess-1", traceId: "trace-app", getMode: getter("appMode"), getModel: getter("model"), getCurrentModelOption: getter("currentModel"), getLocale: getter("appLocale"), getTheme: getter("theme"), getThoughtLevel: getter("level"),
  };
  const answers: Record<string, () => Json> = {
    loadSessionTranscript: () => values.transcript, readTarget: () => values.target, setTarget: () => GOAL, updateTargetStatus: () => values.statusTarget, clearTarget: () => values.cleared, continueActiveTarget: () => values.continuation,
    listModels: () => values.models, listThoughtLevels: () => values.levels, listPlugins: () => ({ plugins: values.plugins, commandRoots: [], diagnostics: [], hooks: {}, mcpServers: {}, skillRoots: [] }),
    setPluginEnabled: () => ({ enabled: String(typeof input === "string" ? input : input.text).includes("enable"), path: "/cfg", plugin: values.plugins.find((entry: Json) => String(input).includes(entry.id)) }),
    uninstallPlugin: () => ({ removed: values.removed }), listMcpServers: () => values.mcp, connectMcpServer: () => values.mcpOne, disconnectMcpServer: () => values.mcpOne ?? undefined, listCheckpoints: () => values.checkpoints,
    expertWorkflowStatus: () => values.expert, runExpertWorkflow: () => values.expert, resumeExpertWorkflow: () => values.expert, stopExpertWorkflow: () => values.expert, listDynamicWorkflowRuns: () => values.runs, cancelBackgroundTask: () => values.cancel,
    resumeWorkflowRun: () => values.resumeRun, resume: () => values.resumed, submitPrompt: () => values.submitted, setModel: () => values.setModelResult, setThoughtLevel: () => values.setLevelResult, setLocale: () => values.localeResult,
  };
  for (const [name, answer] of Object.entries(answers)) theApp[name] = method(name, answer);
  const deps: Json = {
    getApp: async () => theApp, resumeApp: async (id?: string) => { calls.push(["resumeApp", id ?? null]); return theApp; },
    getMode: getter("mode"), getLocale: getter("locale"), workflowMode: values.workflowMode ?? undefined,
    forkApp: method("forkApp", () => ({ forkedSessionId: "sess-2", response: "Forked." })), listSessions: method("listSessions", () => values.sessions),
    listCustomCommands: method("listCustomCommands", () => ({ commands: values.commands, diagnostics: [], totalDiscovered: values.commands.length })),
    listSkills: method("listSkills", () => ({ skills: values.skills, totalDiscovered: values.skills.length })),
    loadCustomCommand: method("loadCustomCommand", () => ({ content: values.commandContent, metadata: values.commands[0] })),
    newApp: method("newApp", () => theApp), recordInputHistory: method("recordInputHistory", () => undefined), saveDefaultModelSelection: method("saveDefaultModelSelection", () => undefined),
    setLocale: method("setLocale", () => values.localeResult), setMode: async (mode: string) => { await method("setMode", () => mode)(mode); values.mode = mode; return mode; },
  };
  for (const name of absent) {
    const [owner, member] = name.split(".");
    if (owner === "deps" && !OPTIONAL_DEPS.includes(member)) throw new Error(`not optional: ${name}`);
    delete (owner === "deps" ? deps : theApp)[member];
  }
  let outcome: Json;
  try {
    outcome = { result: await createCommandCenter(deps)(input, { abortSignal: new AbortController().signal, onEvent: () => undefined }) };
  } catch (error) {
    outcome = { error: (error as Error).message };
  }
  // A value that is absent is no key of the record: it is written so that the test can see it.
  const written = JSON.stringify({ input, absent, set, ...outcome, calls }, (_key, value) => (value === undefined ? "<undefined>" : value));
  LOG.push(written.replaceAll('"<undefined>"', '"<absent>"'));
}
// history.ts alone: { history: the arguments of /login, recorded }. The words are placeholders.
const { recordSlashCommandInHistory } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/command-center/history.ts"
);
for (const args of ["", "zai-coding-plan", "zai-coding-plan-api-key", "zai-coding-plan-api-key placeholder", "x bigmodel-coding-plan-api-key\tplaceholder", "zai-coding-plan-api-keys placeholder", "ZAI-coding-plan-api-key placeholder"]) {
  let recorded = false;
  await recordSlashCommandInHistory({ recordInputHistory: () => { recorded = true; } }, `/login ${args}`, { type: "known", name: "login", rawName: "login", args });
  LOG.push(JSON.stringify({ history: args, recorded }));
}
// The record is ASCII: every other character is its JSON escape.
const ascii = LOG.join("\n").replace(/[^\n\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
writeFileSync(`${process.cwd()}/lanes/t23/command_center_probe.out`, ascii + "\n");
console.log(`${cases.length} commands, ${LOG.filter((line) => line.includes('"error":')).length} lines with an error key`);
