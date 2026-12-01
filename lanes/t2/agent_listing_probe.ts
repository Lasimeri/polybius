// Lane t2 (R-AGENT-2): how the original persists the agent-type listing of a session and what a
// resumed session sends. One in-memory SQLite store, one session id, four runtimes in a row:
// A first turn (built-in types); B resumed, same types; C resumed with one more type (reviewer);
// D resumed without it again. Per phase: the request messages (role and head) and the rows the
// phase added. Also two tool states: V a validate-input failure (TaskOutput with an empty id),
// X a call cancelled before it started (Escape during the first of two sequential calls).
// Run: HOME=$PWD/lanes/t2/scratch/sessions-probe/home ./x js lanes/t2/agent_listing_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const fs = await import("node:fs");
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t2/scratch/sessions-probe");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
fs.mkdirSync(process.env.HOME, { recursive: true });
const work = path.join(SCRATCH, "listing-work");
fs.mkdirSync(work, { recursive: true });

const { createSqliteSessionStore } = await import(`${B}/adapters/src/storage/session-store/sqlite-session-store.ts`);
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { createNodeFileSystemAdapter } = await import(`${B}/adapters/src/fs/index.ts`);
const { createNodeExecutionAdapter } = await import(`${B}/adapters/src/exec/index.ts`);

const U = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const mask = (s: string) =>
  s
    .replace(new RegExp(`sess_${U}`, "g"), "sess_<uuid>")
    .replace(new RegExp(`(msg|part)_[0-9a-z]{8}_${U}`, "g"), "$1_<id>")
    .replace(new RegExp(`turn_${U}`, "g"), "turn_<uuid>")
    .replace(new RegExp(U, "g"), "<uuid>")
    .replace(/\b1[789]\d{11}\b/g, "<ms>")
    .split(work).join("<work>");
const brief = (v: unknown, max = 400) => {
  const s = mask(JSON.stringify(v) ?? "undefined");
  return s.length > max ? `${s.slice(0, max)}...<${s.length}>` : s;
};
type Store = Record<string, unknown> & { db: { prepare(s: string): { all(...a: unknown[]): unknown[] } } };
type Msg = { role: string; content: unknown };
const textOf = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const text = (id: string, t: string) => [
  { type: "text_start", id },
  { type: "text_delta", id, text: t },
  { type: "text_end", id },
];
const finish = (finishReason: string) => ({ type: "finish", finishReason, usage: { inputTokens: 10, outputTokens: 2 } });
const call = (id: string, name: string, input: unknown) => ({ type: "tool_call", toolCall: { id, name, input } });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const base = {
  modelStreaming: "on",
  workingDirectory: work,
  workspacePath: work,
  titleGeneration: { enabled: false },
  memory: { enabled: false },
  compact: { enabled: false },
};

function dumpRows(label: string, store: Store, from: number): number {
  const rows = store.db
    .prepare(
      "select m.data as m, (select json_group_array(json(p.data)) from (select data from part where message_id = m.id order by sequence) p) as parts from message m order by m.sequence",
    )
    .all() as { m: string; parts: string }[];
  const ids = (store.db.prepare("select id from message order by sequence").all() as { id: string }[]).map((r) => r.id);
  rows.forEach((row, i) => {
    if (i < from) return;
    const m = JSON.parse(row.m);
    const ordered = (m.anchor?.orderedMessageIds as string[] | undefined)?.map((id) => ids.indexOf(id));
    const head = { role: m.role, kind: m.semantics?.kind, semantics: m.synthetic ? m.semantics : undefined, source: m.source, synthetic: m.synthetic, visibility: m.visibility, metadata: m.metadata, anchor: m.anchor, parent: m.parentID ? ids.indexOf(m.parentID) : undefined, ordered };
    console.log(`${label}.msg${i} ${brief(Object.fromEntries(Object.entries(head).filter(([, v]) => v !== undefined)), 700)}`);
    for (const p of JSON.parse(row.parts)) {
      const s = p.state ?? {};
      const partHead = { type: p.type, tool: p.tool, status: s.status, input: s.input, error: s.error, output: s.output, smeta: s.metadata, stime: s.time, text: p.text, synthetic: p.synthetic, metadata: p.metadata };
      console.log(`${label}.msg${i}.part ${brief(Object.fromEntries(Object.entries(partHead).filter(([, v]) => v !== undefined)), 1600)}`);
      if (p.metadata?.runtimeMessage) {
        console.log(`${label}.msg${i}.partMeta ${brief({ keys: Object.keys(p), time: p.time, metadata: p.metadata }, 4000)}`);
      }
    }
  });
  return rows.length;
}

function runtimeOn(
  store: Store,
  sessionId: string,
  config: Record<string, unknown>,
  script: (step: number, request: { messages: Msg[]; tools?: { name: string }[] }) => AsyncGenerator<unknown>,
) {
  let step = 0;
  const factory = createTestModelFactory({
    streamText(request: { messages: Msg[]; tools?: { name: string }[] }) {
      step += 1;
      return script(step, request);
    },
  });
  return createTestAgentRuntime(
    sessionId,
    { ...base, ...config },
    { sessionStore: store, fileSystemPort: createNodeFileSystemAdapter(), executionPort: createNodeExecutionAdapter(), eventStore: createTestSessionEventStore(), modelFactory: factory },
  ) as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>;
}

const showRequest = (label: string, request: { messages: Msg[]; tools?: { name: string }[] }) => {
  console.log(`${label}.hasAgentTool ${(request.tools ?? []).some((t) => t.name === "Agent")}`);
  request.messages
    .filter((m) => m.role !== "system")
    .forEach((m, i) => console.log(`${label}.req${i} ${m.role}:${brief(textOf(m).slice(0, 110), 200)}`));
  const listing = request.messages.filter((m) => /agent types/.test(textOf(m)));
  listing.forEach((m) => console.log(`${label}.listingText ${brief(textOf(m), 3000)}`));
};

// ---- A, B, C, D: one session ----
{
  const store = (await createSqliteSessionStore({ dbPath: ":memory:" })) as unknown as Store;
  const sessionId = createSessionId();
  const reviewer = {
    name: "reviewer",
    description: "Reviews a diff.",
    systemPrompt: "Review the diff.",
    tools: ["Read"],
    source: "project",
  };
  const phases: Array<[string, Record<string, unknown>, boolean]> = [
    ["A", {}, false],
    ["B", {}, true],
    ["C", { subagents: { profiles: [reviewer] } }, true],
    ["D", {}, true],
  ];
  let seen = 0;
  for (const [label, config, resume] of phases) {
    const runtime = runtimeOn(store, sessionId, config, async function* (_step, request) {
      showRequest(label, request);
      yield* text("t", `${label} answer.`);
      yield finish("stop");
    });
    try {
      if (resume) await runtime.resumeFromStore({});
      await runtime.executeTurn(`${label} prompt`);
    } catch (error) {
      console.log(`${label}.thrown ${String(error).slice(0, 300)}`);
    }
    seen = dumpRows(label, store, seen);
    await (runtime.closeBrowserSession as (() => Promise<void>) | undefined)?.();
  }
}

// ---- V: validate-input failure; X: a call cancelled before it started ----
for (const label of ["V", "X"]) {
  const store = (await createSqliteSessionStore({ dbPath: ":memory:" })) as unknown as Store;
  const controller = new AbortController();
  const runtime = runtimeOn(store, createSessionId(), { mode: "yolo" }, async function* (step) {
    if (step === 1 && label === "V") {
      yield call("call_v", "TaskOutput", { task_id: "", block: false });
      yield finish("tool-calls");
      return;
    }
    if (step === 1 && label === "X") {
      yield call("call_sleep", "Bash", { command: "sleep 3", description: "Wait three seconds" });
      yield call("call_write", "Write", { file_path: path.join(work, "never.txt"), content: "x" });
      yield finish("tool-calls");
      setTimeout(() => controller.abort(), 400);
      return;
    }
    yield* text("t", "after");
    yield finish("stop");
  });
  try {
    await runtime.executeTurn(`${label} prompt`, undefined, { abortSignal: controller.signal });
  } catch (error) {
    console.log(`${label}.thrown ${String(error).slice(0, 300)}`);
  }
  await sleep(100);
  dumpRows(label, store, 0);
  console.log(`${label}.neverWritten ${!fs.existsSync(path.join(work, "never.txt"))}`);
  await (runtime.closeBrowserSession as (() => Promise<void>) | undefined)?.();
}
console.log("END");
