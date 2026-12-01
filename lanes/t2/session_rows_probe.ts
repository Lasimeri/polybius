// What the original saves for a session, and when: the rows of its SQLite session store after
// a real AgentRuntime ran two turns against a scripted model (streaming, as the screen does):
// turn 1 = reasoning + text + TodoWrite + Read, then a text answer; turn 2 = text only. Then
// listSessions, resumeFromStore on a new runtime, and the request the resumed runtime sends.
// Also where the database lives: getDefaultSessionDbPath and getSessionDbPath over the env.
// Ids are printed by shape only (prefix + length), long strings by length and head.
// Run (HOME is a scratch directory, so no real data root is ever touched):
//   HOME=$PWD/lanes/t2/scratch/sessions-probe/home ./x js lanes/t2/session_rows_probe.ts
const B = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const fs = await import("node:fs");
const os = await import("node:os");
const path = await import("node:path");
const SCRATCH = path.resolve("lanes/t2/scratch/sessions-probe");
if (!process.env.HOME || !path.resolve(process.env.HOME).startsWith(SCRATCH)) {
  console.log("REFUSED: HOME must be inside", SCRATCH);
  process.exit(2);
}
fs.mkdirSync(path.join(SCRATCH, "work"), { recursive: true });
fs.writeFileSync(path.join(SCRATCH, "work", "note.txt"), "first line\nsecond line\n");

const { getDefaultSessionDbPath, createSqliteSessionStore } = await import(
  `${B}/adapters/src/storage/session-store/sqlite-session-store.ts`
);
const { createConfig } = await import(`${B}/adapters/src/config/config-factory.ts`);
const { getSessionDbPath } = await import(`${B}/bootstrap/src/app/session-store.ts`);
const { createTestAgentRuntime } = await import(`${B}/core/tests/test-agent-runtime.ts`);
const { createTestModelFactory } = await import(`${B}/core/tests/test-runtime-model.ts`);
const { createTestSessionEventStore } = await import(`${B}/core/tests/test-event-store.ts`);
const { createSessionId } = await import(`${B}/contracts/src/interfaces/shared.ts`);
const { createNodeFileSystemAdapter } = await import(`${B}/adapters/src/fs/index.ts`);

const U = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const mask = (s: string) =>
  s
    .replace(new RegExp(`sess_${U}`, "g"), "sess_<uuid>")
    .replace(new RegExp(`(msg|part)_[0-9a-z]{8}_${U}`, "g"), "$1_<t36>_<uuid>")
    .replace(new RegExp(`turn_${U}`, "g"), "turn_<uuid>")
    .split(path.resolve("lanes/t2/scratch/sessions-probe/work")).join("<work>");
const shape = (v: unknown, k = ""): unknown => {
  if (typeof v === "string") {
    v = mask(v);
    if (typeof v !== "string") return v;
    if (new RegExp(`^${U}$`).test(v)) return `<uuid ${v.length}>`;
    if (k === "span_id") return `<span ${v.length}>`;
    if (v.length > 90) return `<str ${v.length}: ${JSON.stringify(v.slice(0, 50))}...>`;
    return v;
  }
  if (typeof v === "number" && v > 1.6e12 && v < 2.2e12) return "<ms time>";
  if (Array.isArray(v)) return v.map((x) => shape(x, k));
  if (v && typeof v === "object") {
    if (k === "tools") return `<tools ${Object.keys(v).join(",")}>`;
    return Object.fromEntries(Object.entries(v).map(([kk, x]) => [kk, shape(x, kk)]));
  }
  return v;
};
const out = (label: string, v: unknown) => console.log(`${label} ${JSON.stringify(shape(v))}`);

// 1. The data root.
out("home", os.homedir().startsWith(SCRATCH));
out("default.path", getDefaultSessionDbPath().slice(os.homedir().length));
for (const env of [
  {},
  { ZCODE_SESSION_DB_PATH: "~/alt/a.sqlite" },
  { ZCODE_SESSION_DB: "rel/b.sqlite" },
  { ZCODE_SESSION_DB_PATH: "/abs/c.sqlite", ZCODE_SESSION_DB: "rel/d.sqlite" },
]) {
  const cfg = createConfig({ env, skipUserConfig: true });
  const plain = getSessionDbPath(cfg).replace(os.homedir(), "~").replace(process.cwd(), "<cwd>");
  const withCwd = getSessionDbPath(cfg, "/w").replace(os.homedir(), "~");
  out(`dbpath ${JSON.stringify(env)}`, [plain, withCwd]);
}

// 2. Two turns of a real runtime on an in-memory store.
const store = await createSqliteSessionStore({ dbPath: ":memory:" });
const db = (store as unknown as { db: { prepare(s: string): { all(...a: unknown[]): unknown[] } } }).db;
const work = path.join(SCRATCH, "work");
const sessionId = createSessionId();
const requests: unknown[] = [];
let step = 0;
let turn = 1;
const factory = createTestModelFactory({
  async *streamText(request: { messages: unknown[] }) {
    requests.push(request);
    step += 1;
    if (turn === 2 && step <= 10) {
      yield { type: "tool_call", toolCall: { id: `call_r${step}`, name: "Read", input: { file_path: path.join(work, "note.txt") } } };
      yield { type: "finish", finishReason: "tool-calls", usage: { inputTokens: 1, outputTokens: 1 } };
      return;
    }
    if (turn === 1 && step === 1) {
      yield { type: "reasoning_start", id: "r1" };
      yield { type: "reasoning_delta", id: "r1", text: "Plan the work." };
      yield { type: "reasoning_end", id: "r1" };
      yield { type: "text_start", id: "t1" };
      yield { type: "text_delta", id: "t1", text: "Checking." };
      yield { type: "text_end", id: "t1" };
      yield {
        type: "tool_call",
        toolCall: {
          id: "call_todo",
          name: "TodoWrite",
          input: { todos: [{ content: "Read the note", status: "in_progress", priority: "high" }] },
        },
      };
      yield { type: "tool_call", toolCall: { id: "call_read", name: "Read", input: { file_path: path.join(work, "note.txt") } } };
      yield { type: "finish", finishReason: "tool-calls", usage: { inputTokens: 100, outputTokens: 20 } };
      return;
    }
    yield { type: "text_start", id: "t2" };
    yield { type: "text_delta", id: "t2", text: turn === 1 ? "Done." : "Again." };
    yield { type: "text_end", id: "t2" };
    yield { type: "finish", finishReason: "stop", usage: { inputTokens: 120, outputTokens: 5 } };
  },
});
const config = {
  mode: "build",
  modelStreaming: "on",
  workingDirectory: work,
  workspacePath: work,
  titleGeneration: { enabled: false },
  memory: { enabled: false },
  compact: { enabled: false },
  appVersion: "9.9.9-probe",
};
const runtime = createTestAgentRuntime(sessionId, config, {
  sessionStore: store,
  fileSystemPort: createNodeFileSystemAdapter(),
  eventStore: createTestSessionEventStore(),
  modelFactory: factory,
});
const dump = (label: string) => {
  const tables = db.prepare("select name from sqlite_master where type='table' order by name").all() as { name: string }[];
  const counts = tables.map((t) => [t.name, (db.prepare(`select count(*) as n from "${t.name}"`).all()[0] as { n: number }).n]);
  out(`${label}.counts`, Object.fromEntries(counts.filter(([, n]) => (n as number) > 0)));
  for (const [name, n] of counts) {
    if (n === 0 || name === "schema_migration") continue;
    for (const row of db.prepare(`select * from "${name}"`).all() as Record<string, unknown>[]) {
      const r = { ...row };
      if (typeof r.data === "string") r.data = JSON.parse(r.data as string);
      out(`${label}.row ${name}`, r);
    }
  }
};
dump("before");
// Every write call in order (turn 1 only): method, then what it wrote, briefly.
const calls: string[] = [];
let logging = true;
for (const method of Object.getOwnPropertyNames(Object.getPrototypeOf(store))) {
  const original = (store as Record<string, unknown>)[method];
  if (typeof original !== "function" || method === "constructor") continue;
  if (!/^(create|save|update|set|remove|soft|commit|promote|settle|mark|clear|record|upsert|append|insert|put|delete|claim|account|finish|start|heartbeat|transition)/.test(method)) continue;
  (store as Record<string, unknown>)[method] = function (this: unknown, ...args: unknown[]) {
    if (logging) {
      const a = args[0] as Record<string, unknown> | undefined;
      const st = (a?.state as { status?: string } | undefined)?.status;
      const t = a?.time as { completed?: unknown; end?: unknown } | undefined;
      const brief = [a?.role, a?.type, st, t?.completed !== undefined ? "completed" : "", t?.end !== undefined ? "end" : "", typeof a?.text === "string" ? `text=${JSON.stringify(a.text).slice(0, 24)}` : "", a?.finish ? `finish=${a.finish}` : "", a?.title ? `title=${a.title}` : ""].filter(Boolean).join(" ");
      calls.push(`${method}(${brief})`);
      if (/^(updateSession|createSession|updateTodos)$/.test(method)) calls.push(`  args ${JSON.stringify(shape(args))}`);
    }
    return (original as (...x: unknown[]) => unknown).apply(store, args);
  };
}
await runtime.executeTurn("  Read   the note\n and plan  ");
logging = false;
calls.forEach((c, i) => console.log(`turn1.call ${i} ${mask(c)}`));
dump("turn1");
const before2 = (db.prepare("select count(*) as n from part").all()[0] as { n: number }).n;
turn = 2;
step = 0;
await runtime.executeTurn("Second prompt");
for (const row of db.prepare("select data from message").all() as { data: string }[]) {
  const data = JSON.parse(row.data);
  if (row.data.includes("todo_reminder")) {
    out("turn2.reminder.message", data);
  }
}
for (const row of db.prepare("select data from part").all() as { data: string }[]) {
  const data = JSON.parse(row.data);
  if (data.synthetic && data.metadata?.source !== "agent_listing_delta") out("turn2.reminder.part", data);
}
turn = 3;
step = 0;
out("turn2.new_parts", (db.prepare("select count(*) as n from part").all()[0] as { n: number }).n - before2);
out("turn2.session", db.prepare("select title, time_created < time_updated as moved from session").all());
out("turn2.todo_rows", db.prepare("select * from todo").all());
out("store.messages.roles", (await store.messages({ sessionID: sessionId })).map((m: { info: { role: string }; parts: { type: string }[] }) => [m.info.role, m.parts.map((p) => p.type)]));
out("list", await store.listSessions({ directory: work, limit: 50, roots: true }));
out("list.other_dir", await store.listSessions({ directory: work + "/x", limit: 50, roots: true }));
await runtime.closeBrowserSession?.();

// 3. Reopen: a new runtime on the same id, resumeFromStore, one more turn.
const resumed = createTestAgentRuntime(sessionId, config, {
  sessionStore: store,
  fileSystemPort: createNodeFileSystemAdapter(),
  eventStore: createTestSessionEventStore(),
  modelFactory: factory,
});
out("resume.result", await resumed.resumeFromStore());
const n = requests.length;
await resumed.executeTurn("After resume");
const last = requests[n] as { messages: { role: string; content: unknown }[] };
out(
  "resume.request.roles",
  last.messages.map((m) => [m.role, typeof m.content === "string" ? m.content.slice(0, 40) : (m.content as { type: string }[]).map((c) => c.type)]),
);
// Is the history the resumed runtime sends the one the live runtime sent? Compare the live
// request of turn 3's predecessor (the last request of turn 2) with the resumed request.
const live = (requests[n - 1] as { messages: unknown[] }).messages;
const again = last.messages.slice(0, live.length);
const diffs = live.map((m, i) => (JSON.stringify(m) === JSON.stringify(again[i]) ? -1 : i)).filter((i) => i >= 0);
out("resume.same_history", { liveCount: live.length, resumedCount: last.messages.length, differing: diffs });
for (const i of diffs.slice(0, 3)) {
  out(`resume.diff.${i}.live`, live[i]);
  out(`resume.diff.${i}.resumed`, again[i]);
}
await resumed.closeBrowserSession?.();
store.close();
console.log("END");
