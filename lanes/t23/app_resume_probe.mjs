// Lane t23 run 53, item 1: lines 448 to 539 of the ORIGINAL's bootstrap/src/app/create-app.ts: the runtime's getter, the
// shell of the session, the saved model, the resume and the boundary before a user's first execution. The compiled file
// is loaded as it is; behind it stands one more export, RANGE, whose body is the range cut from that same file (from
// `const getRuntime` up to `const modelExecutionConfig`), over the module's own imports.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_resume_probe.mjs [case ...]
// With names of cases it prints fields of those rows and writes nothing. The record is taken once, under real node, the
// runtime of the original (node 24.14.0, the original's own, is not measured).
// The runtime is a real AgentRuntime of the original. Its session store and its execution port are recorders, no logger
// is given to it, its model factory throws, and every function that starts a program throws and is told.
// One JSON object per case:
//   { case, node, options, store, steps, log }
//   options: resume, mode (of options.runtimeConfig), platform, env, shell: absent (no resolver), null (it answers
//            nothing), a selection, or { throws: message }.
//            The runtime itself is always made with the mode `build`.
//   store:   entries (the data of the saved choices of a model), entriesFail, execution (the saved mode), valid (the registry's verdict), session (false:
//            none, or members laid over the plain one), messages (texts of the user), messagesFail (once: the first time alone), target, targetFail.
//   steps:   "runtime" (from now on there is one) | { do: "shell" | "model" | "boundary" | "prepare" | "resume", trace,
//            aborted, listen: n, messages: [text] }.
//   log:     { shell: "asked" } | { store: [method, ...arguments] } | { validate } | { warn: [message, context] } |
//            { event: { listener, type, sessionId, traceId } } | { execution } | { started } | { answer } |
//            { throws: { name, message } }, and after each step { after: { bound, shell, mode } } once there is a runtime.
// ASCII. The probe deletes nothing: its scratch folder is made once and used again.
import childProcess from "node:child_process";
import fs from "node:fs";
import { registerHooks, syncBuiltinESMExports } from "node:module";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv.slice(2);
const SCRATCH = `${TEMPORARY}/app-resume`;
const OUT = fileURLToPath(new URL("./app_resume_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");
fs.mkdirSync(`${SCRATCH}/w`, { recursive: true });

let log = [];
const json = (value) => JSON.stringify(value);
const tell = (entry) => void log.push(JSON.parse(json(entry).replaceAll(SCRATCH, "SCRATCH")));
for (const name of ["spawn", "spawnSync", "exec", "execSync", "execFile", "execFileSync", "fork"]) {
  childProcess[name] = () => {
    tell({ started: name });
    throw new Error("no program is started");
  };
}
syncBuiltinESMExports();
globalThis.fetch = () => { throw new Error("no network"); };

await import("./node_ts_hooks.mjs");
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    const first = source.split("        const getRuntime = () => {\n");
    const last = first[1]?.split("        const modelExecutionConfig = ");
    if (first.length !== 2 || last.length !== 2) throw new Error("the range was not found once");
    const range = `const getRuntime = () => {\n${last[0]}`;
    const names = "options, sessionStore, sessionId, logger, traceContext";
    return {
      format: "module", shortCircuit: true,
      source: `${source}\nexport function RANGE({ ${names} }) {\nlet runtime;\n${range}\nreturn { fill: (given) => { runtime = given; }, initializeSessionShellEnvironment, restorePersistedModelSelection, resumeFromStore, prepareResume, prepareUserExecutionBoundary };\n}\n`,
    };
  },
});
const { RANGE } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
const { AgentRuntime } = await import(`${PACKAGES}/core/dist/runtime/agent-runtime.js`);
const { createInMemorySessionEventStore } = await import(`${PACKAGES}/adapters/dist/storage/index.js`);

const zsh = { id: "auto:zsh", path: "/bin/zsh", dialect: "posix", source: "auto-detected", display: { name: "zsh" } };
const m1 = { providerId: "p", modelId: "m1", options: { reasoningLevel: "high" } };
const m2 = { providerId: "p", modelId: "m2" };
const win = { platform: "win32", env: {} };
const step = (name, more = {}) => ({ do: name, ...more });
const goal = {
  sessionID: "sess_a", targetID: "goal-1", objective: "a goal", summaryTitle: null, status: "paused", tokenBudget: null,
  tokensUsed: 0, timeUsedSeconds: 0, time: { created: 1, updated: 2 },
};
const cases = {
  "no-runtime-yet": { options: { ...win, resume: true }, steps: ["shell", "model", "resume", "boundary", "runtime", "boundary"].map((name) => step(name)) },
  "the-default-shell": { options: win, steps: [step("runtime"), step("shell"), step("boundary")] },
  "the-host-answers-nothing": { options: { ...win, shell: null }, steps: [step("runtime"), step("boundary"), step("boundary")] },
  "the-host-has-a-shell": { options: { ...win, shell: zsh }, steps: [step("runtime"), step("boundary"), step("boundary")] },
  "the-host-fails": { options: { ...win, resume: true, shell: { throws: "no shell here" } }, steps: [step("runtime"), step("boundary"), step("boundary"), step("resume", { listen: 1 }), step("prepare")] },
  "a-new-session": { options: win, steps: [step("runtime"), step("prepare"), step("boundary")] },
  "a-resume-once": { options: { ...win, resume: true, shell: zsh }, store: { entries: [m1], messages: ["hello"] }, steps: [step("runtime"), step("boundary", { trace: "trace_b" }), step("boundary"), step("prepare")] },
  "a-resume-by-hand": { options: { ...win, resume: true }, store: { messages: ["hello"] }, steps: [step("runtime"), step("resume"), step("boundary")] },
  "a-resume-by-hand-twice": { options: win, store: { messages: ["hello"] }, steps: [step("runtime"), step("resume", { listen: 1 }), step("resume", { listen: 2, trace: "trace_b" })] },
  "the-messages-are-given": { options: win, steps: [step("runtime"), step("resume", { listen: 1, messages: ["one", "two"] })] },
  "no-choice": { options: win, steps: [step("runtime"), step("model")] },
  "the-last-choice": { options: win, store: { entries: [m2, m1] }, steps: [step("runtime"), step("model"), step("resume")] },
  "a-choice-that-is-refused": { options: win, store: { entries: [m1], valid: false }, steps: [step("runtime"), step("model"), step("resume")] },
  "the-choices-cannot-be-read": { options: win, store: { entriesFail: "the entries are gone" }, steps: [step("runtime"), step("model"), step("resume")] },
  "the-saved-mode": { options: win, store: { execution: { mode: "edit", planEnabled: true } }, steps: [step("runtime"), step("resume")] },
  "the-mode-of-the-caller": { options: { ...win, mode: "yolo" }, store: { execution: { mode: "edit", planEnabled: true } }, steps: [step("runtime"), step("resume")] },
  "no-session": { options: { ...win, resume: true }, store: { session: false }, steps: [step("runtime"), step("resume", { listen: 1 }), step("boundary"), step("boundary")] },
  "a-deleted-session": { options: win, store: { session: { time: { created: 1, updated: 2, deleted: 3 } } }, steps: [step("runtime"), step("resume")] },
  "the-messages-cannot-be-read": { options: { ...win, resume: true }, store: { messagesFail: "the messages are gone" }, steps: [step("runtime"), step("resume", { listen: 1 }), step("resume", { listen: 2 }), step("boundary")] },
  "a-resume-that-fails-before-one-that-ends": { options: { ...win, resume: true }, store: { messagesFail: "the messages are gone", once: true, messages: ["hello"] }, steps: [step("runtime"), step("resume", { listen: 1 }), step("resume", { listen: 2 }), step("boundary")] },
  "a-paused-goal": { options: win, store: { target: goal, messages: ["hello"] }, steps: [step("runtime"), step("resume", { listen: 1 })] },
  "the-goal-cannot-be-read": { options: { ...win, resume: true }, store: { targetFail: "the goal is gone" }, steps: [step("runtime"), step("resume", { listen: 1 }), step("boundary")] },
  "a-signal-that-has-fired": { options: { ...win, resume: true }, store: { messages: ["hello"] }, steps: [step("runtime"), step("boundary", { aborted: true })] },
};

const messagesOf = (texts) => texts.map((text, at) => {
  const id = `msg_${at + 1}`;
  return {
    info: { id, sessionID: "sess_a", role: "user", time: { created: at + 1 }, agent: "build" },
    parts: [{ id: `part_${at + 1}`, sessionID: "sess_a", messageID: id, type: "text", text }],
  };
});
const failing = (message) => { throw new Error(message); };
const ROWS = [];
for (const name of only.length ? only : Object.keys(cases)) {
  const { options: given, store: kept = {}, steps } = cases[name];
  log = [];
  const session = {
    id: "sess_a", projectID: "project", taskType: "interactive", slug: "slug", directory: `${SCRATCH}/w`,
    title: "a title", version: "0.0.0", time: { created: 1, updated: 2 }, ...(kept.session || {}),
  };
  let failed = 0;
  const answers = {
    sessionEntries: ({ type }) => type === "runtime/execution_state" && kept.execution
      ? [{ id: "entry_x", sessionID: "sess_a", type, time: { created: 1, updated: 1 }, data: kept.execution }]
      : type !== "runtime/model_selection" ? [] : kept.entriesFail ?failing(kept.entriesFail) : (kept.entries ?? []).map((data, at) => ({
      id: `entry_${at}`, sessionID: "sess_a", type: "runtime/model_selection", time: { created: at, updated: at }, data,
    })),
    getSession: () => kept.session === false ? undefined : session,
    listSessionInputs: () => [],
    readTodos: () => [],
    messages: () => kept.messagesFail && !(kept.once && failed++) ? failing(kept.messagesFail) : messagesOf(kept.messages ?? []),
    readTarget: () => kept.targetFail ? failing(kept.targetFail) : kept.target,
  };
  const recorder = (what, table) => new Proxy({}, {
    has: () => true,
    get: (_, method) => typeof method !== "string" || method === "then" ? undefined : async (...args) => {
      tell({ [what]: [method, ...args] });
      return table[method] ? table[method](...args) : failing(`this range asks no ${what} for it`);
    },
  });
  const sessionStore = recorder("store", answers);
  const { shell } = given;
  const options = {
    env: given.env, platform: given.platform, resume: given.resume,
    ...(given.mode ? { runtimeConfig: { mode: given.mode } } : {}),
    ...("shell" in given ? { resolveInitialBashShellSelection: async () => {
      tell({ shell: "asked" });
      return shell?.throws ? failing(shell.throws) : shell ?? undefined;
    } } : {}),
    providerRegistry: { validateSelection: (selection) => {
      tell({ validate: selection });
      return kept.valid === false ? { ok: false, code: "model-not-found", ...selection } : { ok: true };
    } },
  };
  const range = RANGE({
    options, sessionStore, sessionId: "sess_a",
    logger: { warn: (message, context) => tell({ warn: [message, context] }) },
    traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" },
  });
  let runtime;
  const DO = {
    runtime: () => {
      runtime = new AgentRuntime("sess_a", { workingDirectory: `${SCRATCH}/w`, mode: "build" }, {
        eventStore: createInMemorySessionEventStore(), sessionStore, executionPort:recorder("execution", {}), modelFactory: () => failing("no model"),
      });
      range.fill(runtime);
    },
    shell: () => range.initializeSessionShellEnvironment(),
    model: () => range.restorePersistedModelSelection(),
    boundary: ({ traceContext, abortSignal }) => range.prepareUserExecutionBoundary({ traceContext, abortSignal }),
    prepare: ({ traceContext, abortSignal }) => range.prepareResume(traceContext, abortSignal),
    resume: ({ traceContext, abortSignal, listen, messages }) => range.resumeFromStore({
      ...(traceContext ? { traceContext } : {}), ...(abortSignal ? { abortSignal } : {}),
      ...(messages ? { persistedMessages: messagesOf(messages) } : {}),
      ...(listen ? { onEvent: ({ type, sessionId, traceId }) => tell({ event: { listener: listen, type, sessionId, traceId } }) } : {}),
    }),
  };
  for (const { do: what, trace, aborted, ...more } of steps) {
    const traceContext = trace && { traceId: trace, spanId: "span_b", sessionId: "sess_a" };
    try {
      const answer = await DO[what]({ ...more, traceContext, abortSignal: aborted && AbortSignal.abort() });
      tell({ answer: answer ?? null });
    } catch (error) {
      tell({ throws: { name: error.name, message: error.message } });
    }
    if (runtime) tell({ after: { bound: runtime.getSessionModelSelection(), shell: runtime.getSessionShellSelection()?.display.name, mode: runtime.getMode() } });
  }
  ROWS.push({ case: name, node: process.versions.node, options: given, store: kept, steps, log });
}
const text = ROWS.map((row) => `${json(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`)}\n`).join("");
if (/1TB|home/i.test(text.replaceAll("homeDirectory", ""))) throw new Error("a fact of this machine");
if (only.length) {
  for (const row of ROWS) for (const entry of row.log) console.log(json(entry).slice(0, 420));
} else {
  fs.writeFileSync(OUT, text);
  console.log(`${ROWS.length} rows, ${ROWS.reduce((sum, row) => sum + row.log.length, 0)} entries, programs started ${text.split("\"started\"").length - 1}, execution port asked ${text.split("\"execution\"").length - 1}`);
}
