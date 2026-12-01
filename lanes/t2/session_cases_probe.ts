// The rows the original writes in the cases the first probe did not cover: Escape mid-stream,
// Escape mid-tool, plan mode on, an output-length continuation, a follow-up (steer "guide"),
// task notices (idle and mid-turn), refused calls (denied Write, invalid TodoWrite input,
// unknown tool). Also D2 (the provider id of a user-defined OpenAI chat-completions provider)
// and D5 (the version the CLI stamps). Each case: a real AgentRuntime on its own in-memory
// store; every store write is logged in order, then the decisive fields of every row.
// Run: HOME=$PWD/lanes/t2/scratch/sessions-probe/home ./x js lanes/t2/session_cases_probe.ts [case]
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const fs = await import("node:fs");
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t2/scratch/sessions-probe");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
const work = path.join(SCRATCH, "work");
fs.mkdirSync(work, { recursive: true });
fs.writeFileSync(path.join(work, "note.txt"), "first line\nsecond line\n");

const { createSqliteSessionStore } = await import(`${B}/adapters/src/storage/session-store/sqlite-session-store.ts`);
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { createNodeFileSystemAdapter } = await import(`${B}/adapters/src/fs/index.ts`);
const { createNodeExecutionAdapter } = await import(`${B}/adapters/src/exec/index.ts`);
const { persistBackgroundTaskNotificationBatch } = await import(`${B}/core/src/runtime/methods/background-notifications.ts`);

const U = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const mask = (s: string) =>
  s
    .replace(new RegExp(`sess_${U}`, "g"), "sess_<uuid>")
    .replace(new RegExp(`(msg|part)_[0-9a-z]{8}_${U}`, "g"), "$1_<id>")
    .replace(new RegExp(`turn_${U}`, "g"), "turn_<uuid>")
    .replace(new RegExp(U, "g"), "<uuid>")
    .replace(/\b1[789]\d{11}\b/g, "<ms>")
    .split(work).join("<work>");
const brief = (v: unknown, max = 160) => {
  const s = mask(JSON.stringify(v) ?? "undefined");
  return s.length > max ? `${s.slice(0, max)}...<${s.length}>` : s;
};

type Store = Record<string, unknown> & { db: { prepare(s: string): { all(...a: unknown[]): unknown[] } } };
const only = process.argv[2];

async function runCase(
  name: string,
  config: Record<string, unknown>,
  script: (step: number, ctl: { abort(): void; runtime: unknown }) => AsyncGenerator<unknown>,
  drive: (runtime: Record<string, (...a: unknown[]) => Promise<unknown>>, signal: AbortSignal) => Promise<unknown>,
) {
  if (only && only !== name) return;
  const store = (await createSqliteSessionStore({ dbPath: ":memory:" })) as unknown as Store;
  const calls: string[] = [];
  for (const method of Object.getOwnPropertyNames(Object.getPrototypeOf(store))) {
    const original = store[method];
    if (typeof original !== "function" || !/^(create|save|update|remove|upsert|record|mark|promote)/.test(method)) continue;
    store[method] = function (...args: unknown[]) {
      const a = args[0] as Record<string, unknown>;
      const st = (a?.state as { status?: string } | undefined)?.status;
      const t = a?.time as { completed?: unknown } | undefined;
      if (!/Usage$/.test(method)) {
        calls.push(`${method}(${[a?.role, a?.type, st, t?.completed !== undefined ? "completed" : "", a?.lastOutcome].filter(Boolean).join(" ")})`);
      }
      return (original as (...x: unknown[]) => unknown).apply(store, args);
    };
  }
  const controller = new AbortController();
  let step = 0;
  let runtime: Record<string, (...a: unknown[]) => Promise<unknown>>;
  const factory = createTestModelFactory({
    streamText(request: unknown) {
      step += 1;
      return script(step, { abort: () => controller.abort(), runtime });
    },
  });
  runtime = createTestAgentRuntime(
    createSessionId(),
    { modelStreaming: "on", workingDirectory: work, workspacePath: work, titleGeneration: { enabled: false }, memory: { enabled: false }, compact: { enabled: false }, ...config },
    { sessionStore: store, fileSystemPort: createNodeFileSystemAdapter(), executionPort: createNodeExecutionAdapter(), eventStore: createTestSessionEventStore(), modelFactory: factory },
  );
  let result: unknown;
  try {
    result = await drive(runtime, controller.signal);
  } catch (error) {
    result = { thrown: String(error).slice(0, 200) };
  }
  console.log(`${name}.result ${brief(result, 300)}`);
  console.log(`${name}.calls ${calls.join(" ")}`);
  const rows = store.db.prepare("select m.data as m, (select json_group_array(json(p.data)) from (select data from part where message_id = m.id order by sequence) p) as parts from message m order by m.time_created, m.id").all() as { m: string; parts: string }[];
  const ids = rows.map((row) => (store.db.prepare("select id from message where data = ?").all(row.m)[0] as { id: string }).id);
  rows.forEach((row, i) => {
    const m = JSON.parse(row.m);
    const head = { role: m.role, parent: m.parentID ? ids.indexOf(m.parentID) : undefined, kind: m.semantics?.kind, origin: m.semantics?.origin, source: m.source ?? m.semantics?.source, synthetic: m.synthetic, visibility: m.visibility, metadata: m.metadata, finish: m.finish, error: m.error, completed: m.time?.completed !== undefined, anchor: m.anchor, tokens: m.role === "assistant" ? m.tokens : undefined };
    console.log(`${name}.msg${i} ${brief(Object.fromEntries(Object.entries(head).filter(([, v]) => v !== undefined)), 400)}`);
    for (const p of JSON.parse(row.parts)) {
      const s = p.state ?? {};
      console.log(`${name}.msg${i}.part ${brief({ type: p.type, tool: p.tool, status: s.status, error: s.error, output: s.output, smeta: s.metadata, text: p.text, synthetic: p.synthetic, metadata: p.metadata, reason: p.reason, time: p.time ?? s.time }, 420)}`);
    }
  });
  console.log(`${name}.session ${brief(store.db.prepare("select title, last_outcome from session").all())}`);
  console.log(`${name}.entries ${brief(store.db.prepare("select type, data from session_entry").all(), 300)}`);
  await (runtime.closeBrowserSession as (() => Promise<void>) | undefined)?.();
}

const text = (id: string, t: string) => [
  { type: "text_start", id },
  { type: "text_delta", id, text: t },
  { type: "text_end", id },
];
const finish = (finishReason: string) => ({ type: "finish", finishReason, usage: { inputTokens: 10, outputTokens: 2 } });
const call = (id: string, name: string, input: unknown) => ({ type: "tool_call", toolCall: { id, name, input } });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

await runCase("escape_stream", { mode: "build" }, async function* (_s, ctl) {
  yield { type: "reasoning_start", id: "r" };
  yield { type: "reasoning_delta", id: "r", text: "Thinking" };
  yield { type: "text_start", id: "t" };
  yield { type: "text_delta", id: "t", text: "Partial" };
  ctl.abort();
  await sleep(50);
  yield { type: "text_delta", id: "t", text: " never" };
  yield { type: "text_end", id: "t" };
  yield finish("stop");
}, (rt, signal) => rt.executeTurn("Stream then stop", undefined, { abortSignal: signal }));

await runCase("escape_tool", { mode: "yolo" }, async function* (step, ctl) {
  if (step === 1) {
    yield call("call_sleep", "Bash", { command: "sleep 3", description: "Wait three seconds" });
    yield finish("tool-calls");
    setTimeout(() => ctl.abort(), 400);
    return;
  }
  yield* text("t", "after");
  yield finish("stop");
}, (rt, signal) => rt.executeTurn("Run then stop", undefined, { abortSignal: signal }));

await runCase("plan", { mode: "build", planEnabled: true }, async function* () {
  yield* text("t", "Plan answer.");
  yield finish("stop");
}, (rt) => rt.executeTurn("Plan something"));

await runCase("continuation", { mode: "build" }, async function* (step) {
  yield* text("t", step === 1 ? "Part one" : "Part two");
  yield finish(step === 1 ? "length" : "stop");
}, (rt) => rt.executeTurn("Long answer please"));

await runCase("follow_up", { mode: "build" }, async function* (step, ctl) {
  if (step === 1) {
    yield call("call_read", "Read", { file_path: path.join(work, "note.txt") });
    yield finish("tool-calls");
    const r = ctl.runtime as Record<string, (...a: unknown[]) => Promise<unknown>>;
    console.log(`follow_up.steer ${brief(await r.steerTurn({ delivery: "guide", input: "  Use the other file  ", source: "user" }))}`);
    return;
  }
  yield* text("t", `Step ${step}.`);
  yield finish("stop");
}, (rt) => rt.executeTurn("Read the note"));

await runCase("task_notice", { mode: "build" }, async function* () {
  yield* text("t", "Ok.");
  yield finish("stop");
}, async (rt) => {
  await rt.executeTurn("Start");
  const idle = await persistBackgroundTaskNotificationBatch.call(rt as never, [
    { id: "1", text: "NOTICE ONE", traceContext: {}, originMeta: { backgroundSource: "bash", title: "sleep 1", workId: "a" } },
    { id: "2", text: "NOTICE TWO", traceContext: {}, originMeta: { backgroundSource: "bash", title: "x", workId: "b" } },
  ] as never);
  const mid = await persistBackgroundTaskNotificationBatch.call(rt as never, [
    { id: "3", text: "NOTICE MID", traceContext: {}, originMeta: { backgroundSource: "bash", title: "y", workId: "c" } },
  ] as never, true);
  return { idle, mid };
});

await runCase("refused", { mode: "build" }, async function* (step) {
  if (step === 1) {
    yield call("call_write", "Write", { file_path: path.join(work, "new.txt"), content: "x" });
    yield call("call_todo", "TodoWrite", { todos: [{ content: "c", status: "pending", activeForm: "doing" }] });
    yield call("call_none", "NoSuchTool", { a: 1 });
    yield finish("tool-calls");
    return;
  }
  yield* text("t", "Done.");
  yield finish("stop");
}, (rt) => rt.executeTurn("Write a file"));

await runCase("model_error", { mode: "build" }, async function* () {
  yield* text("t", "Half");
  throw new Error("boom from the endpoint");
}, (rt) => rt.executeTurn("Fail please"));

// D2: a user-defined OpenAI chat-completions provider of the CLI's config file.
if (!only || only === "d2") {
  try {
    const { importLegacyCliPersonalProviderConfig, importLegacyCliConfiguredDefault } = await import(`${B}/bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts`);
    const input = { model: "my-llama/qwen-local", provider: { "my-llama": { name: "My llama", kind: "openai-compatible", options: { baseURL: "http://127.0.0.1:8080/v1", apiKey: "k" } } } };
    const update = importLegacyCliPersonalProviderConfig({ input });
    console.log(`d2.update ${brief(update, 600)}`);
    console.log(`d2.default ${brief(importLegacyCliConfiguredDefault(input))}`);
  } catch (error) {
    console.log(`d2.error ${String(error).slice(0, 300)}`);
  }
}
// D5: the version the CLI build stamps (__CLI_VERSION__ = readRootPackageVersion of apps/zcode-cli).
if (!only || only === "d5") {
  const pkg = JSON.parse(fs.readFileSync(`${B}/../package.json`, "utf8"));
  console.log(`d5.apps_zcode_cli_package_version ${pkg.version}`);
}
console.log("END");
