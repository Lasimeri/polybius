// Lane t2, seventh brief, part 1: which tables of the original's session database the command line
// program writes and reads, and when. The real bootstrap app (createZCodeApp through the registry
// backed test helper), a scripted model, a REAL FILE DATABASE in a fresh scratch directory, title
// generation on (as the TUI: TUI_TITLE_GENERATION_CONFIG = {}). Every store call is logged by phase
// (a proxy around the SqliteSessionStore), and the row counts of every table after each phase.
// Ids, the scratch path and times are masked in the printout; tables are counted and sampled.
// Run: HOME=$PWD/lanes/t2/scratch/inventory-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t2/db_inventory_probe.ts [phase-filter]
import { appendFileSync, mkdirSync, writeFileSync, existsSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const home = process.env.HOME ?? "";
if (!home.includes("/lanes/t2/scratch/") || !homedir().includes("/lanes/t2/scratch/")) {
  throw new Error("HOME must be a scratch directory under lanes/t2/scratch");
}
mkdirSync(home, { recursive: true });
const stamp = `${Date.now()}`;
const root = `${process.cwd()}/lanes/t2/scratch/inventory/${stamp}`;
const dir = `${root}/project`;
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/notes.txt`, "alpha\nbeta\n");
const dbPath = `${root}/db/db.sqlite`;
mkdirSync(`${root}/db`, { recursive: true });
const homeDbExisted = existsSync(`${home}/.zcodium/cli/db/db.sqlite`);

// ---------- masking ----------
const sessMap = new Map<string, string>();
const mask = (s: string): string => {
  s = s.split(root).join("<ROOT>").split(home).join("<HOME>");
  s = s.replace(/sess_[A-Za-z0-9_-]{8,}/g, (m) => {
    if (!sessMap.has(m)) sessMap.set(m, `<S${sessMap.size + 1}>`);
    return sessMap.get(m)!;
  });
  s = s.replace(/\b(msg|part)_[0-9a-z]{8}_[0-9a-f-]{36}\b/g, "<$1>");
  s = s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
  s = s.replace(/\b[a-z]{2,10}_(?=[A-Za-z0-9-]*\d)[A-Za-z0-9-]{12,}\b/g, "<id>");
  s = s.replace(/\b(pending_turn|target|ckpt|checkpoint|rewind|input|turn)_[A-Za-z0-9_<>-]+/g, "<$1-id>");
  s = s.replace(/\b[0-9a-f]{32}\b/g, "<hex32>").replace(/\b[0-9a-f]{16}\b/g, "<hex16>");
  s = s.replace(/\b1[6-9]\d{11}\b/g, "<ts>");
  return s;
};
// The printout goes to a file under the scratch directory (the shell here allows no redirection).
const outDir = `${process.cwd()}/lanes/t2/scratch/inventory-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
console.log(`printout\t${outFile}`);
const out = (label: string, value: unknown, max = 400) => {
  const s = mask(typeof value === "string" ? value : JSON.stringify(value) ?? "undefined");
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};

// ---------- the store, with a call log ----------
const real = await storage.SqliteSessionStore.openStartup({ dbPath });
let calls: string[] = [];
const store = new Proxy(real, {
  get(target, prop, receiver) {
    const v = Reflect.get(target, prop, receiver);
    if (typeof v !== "function" || typeof prop !== "string") return v;
    return (...args: unknown[]) => {
      let tag = prop;
      const a0 = args[0] as Record<string, unknown> | undefined;
      if (prop === "saveSessionEntry" && a0) tag += `(${a0.type})`;
      if (prop === "saveMessage" && a0) tag += `(${a0.role})`;
      if (prop === "savePart" && a0) tag += `(${a0.type}${a0.type === "tool" ? `:${(a0.state as { status?: string })?.status}` : ""})`;
      if (prop === "updateSession" && a0) tag += `(${Object.keys(a0).filter((k) => k !== "id").join(",")})`;
      if (prop === "upsertToolUsage" && a0) tag += `(${a0.status ?? ""})`;
      if ((prop === "saveSessionInput" || prop === "settleSessionInput" || prop === "updateSessionInputs") && a0)
        tag += `(${a0.kind ?? a0.status ?? ""})`;
      if (prop === "recordInputHistory" && a0) tag += `(${a0.kind})`;
      calls.push(tag);
      return v.apply(target, args);
    };
  },
});
const db = new Database(dbPath, { readonly: true });
const tables = (db.query("select name from sqlite_master where type='table' order by name").all() as { name: string }[]).map((r) => r.name);
out("schema.tables", `${tables.length}: ${tables.join(" ")}`, 2000);
const counts = () => Object.fromEntries(tables.map((t) => [t, (db.query(`select count(*) as n from "${t}"`).get() as { n: number }).n]));
let last = counts();
out("counts.afterOpen", Object.entries(last).filter(([, n]) => n > 0), 2000);
const rle = (xs: string[]) => {
  const r: string[] = [];
  for (const x of xs) {
    const m = r.length ? /^(.*?)(?:#(\d+))?$/.exec(r[r.length - 1]!)! : null;
    if (m && m[1] === x) r[r.length - 1] = `${x}#${Number(m[2] ?? 1) + 1}`;
    else r.push(x);
  }
  return r.join(" ");
};
const endPhase = (name: string) => {
  const now = counts();
  const delta = tables.filter((t) => now[t] !== last[t]).map((t) => `${t}${now[t]! - last[t]! >= 0 ? "+" : ""}${now[t]! - last[t]!}`);
  out(`${name}.calls`, rle(calls), 3000);
  out(`${name}.delta`, delta.join(" "), 1000);
  calls = [];
  last = now;
};

// ---------- scripted model ----------
type Msg = { role: string; content: unknown };
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16, reasoningTokens: 2, cachedInputTokens: 3 };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const call = (id: string, name: string, input: unknown) => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id, name, input }], usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
let script: Array<(req: { messages: Msg[]; abortSignal?: AbortSignal }) => Promise<unknown> | unknown> = [];
const titleRequests: string[] = [];
let modelCalls = 0;
const generate = async (request: { messages: Msg[]; abortSignal?: AbortSignal }) => {
  modelCalls++;
  const sys = request.messages.filter((m) => m.role === "system").map(text).join("\n");
  if (sys.startsWith("Generate a concise title") || sys.includes("Generate a concise title")) {
    titleRequests.push(JSON.stringify(request.messages.map((m) => ({ role: m.role, content: text(m).slice(0, 120) }))));
    return answer("Probe generated title");
  }
  if (sys.includes("You are an agent for ZCode CLI")) return answer("child result");
  const step = script.shift();
  if (!step) return answer("(script empty)");
  return await step(request);
};
// The first permission question is answered "always allow in this project" (the broker returns the
// request's suggested updates, as the TUI's project option does); every later one "allow once".
let permissionAsks = 0;
const permissionBroker = {
  requestPermission: async (req: { toolName?: string; ruleId?: string; suggestedPermissionUpdates?: unknown[] }) => {
    permissionAsks++;
    out(`permission.ask.${permissionAsks}`, { tool: req.toolName, rule: req.ruleId, suggested: req.suggestedPermissionUpdates });
    return permissionAsks === 1
      ? { decision: "allow", resolvedAt: new Date(), permissionUpdates: req.suggestedPermissionUpdates ?? [{ type: "addRules", behavior: "allow", rules: [{ toolName: req.toolName }] }] }
      : { decision: "allow", resolvedAt: new Date() };
  },
};
// The TUI's input path (cli/src/tui-prompt-handler.ts): app.sendInput(input, options); a started
// turn is awaited through its completion, a queued one returns at once.
const send = async (a: { sendInput: (...args: never[]) => Promise<unknown> }, input: string, options: Record<string, unknown> = {}) => {
  const r = (await a.sendInput(input as never, options as never)) as { kind?: string; completion?: Promise<unknown> };
  if (r?.kind === "started_turn" && r.completion) return { kind: r.kind, result: await r.completion };
  return r;
};
const apps: unknown[] = [];
async function makeApp(sessionName: string) {
  const a = await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir, titleGeneration: {} },
    sessionId: createSessionId(sessionName),
  });
  apps.push(a);
  return a as Record<string, (...args: never[]) => Promise<unknown>> & { sessionId: string; runtime: Record<string, unknown> };
}
const phase = async (name: string, body: () => Promise<void>) => {
  try {
    await body();
  } catch (error) {
    out(`${name}.error`, error instanceof Error ? `${error.message}` : String(error));
  }
  await sleep(150);
  endPhase(name);
};
const settle = async (ms = 400) => sleep(ms);

// ---------- phases ----------
const A = await makeApp("inventory-a");
const aId = A.sessionId;
out("A.session", aId);
endPhase("P0.createApp");

await phase("P1.turn.todo+read+write", async () => {
  script = [
    () => call("call_todo", "TodoWrite", { todos: [{ content: "Look at notes", status: "in_progress", priority: "high" }] }),
    () => ({ finishReason: "tool-calls", text: "", toolCalls: [{ id: "call_read", name: "Read", input: { file_path: `${dir}/notes.txt` } }, { id: "call_write", name: "Write", input: { file_path: `${dir}/out.txt`, content: "x\n" } }], usage }),
    () => call("call_bash_w", "Bash", { command: "touch made-by-bash.txt", description: "Make a file" }),
    () => answer("Done with the first turn."),
  ];
  const r = (await send(A as never, "Please look at the notes file and write a summary of it")) as { kind?: string };
  out("P1.result", r?.kind, 200);
  await settle(600);
});
out("P1.titleRequests", titleRequests.length ? titleRequests[0] : "none", 600);

await phase("P2.mode.plan.turn", async () => {
  await A.setMode("plan" as never);
  script = [() => answer("A plan.")];
  await send(A as never, "Plan something small");
  await A.setMode("build" as never);
});

await phase("P3.background.bash", async () => {
  script = [
    () => call("call_bg", "Bash", { command: "sleep 0.3; echo bg-done", description: "Wait a bit", run_in_background: true }),
    () => answer("Started it."),
    () => answer("Noticed the end."),
  ];
  await send(A as never, "Run a background command");
  const before = modelCalls;
  for (let i = 0; i < 60 && modelCalls === before; i++) await sleep(50);
  await settle(800);
});

await phase("P4.subagent", async () => {
  script = [
    () => call("call_agent", "Agent", { description: "Look around", prompt: "Look.", subagent_type: "general-purpose" }),
    () => answer("The child answered."),
  ];
  await send(A as never, "Ask a subagent");
  await settle();
});

await phase("P5.escape.mid-tool", async () => {
  const ac = new AbortController();
  script = [
    () => call("call_sleep", "Bash", { command: "sleep 3", description: "Sleep" }),
    () => answer("never"),
  ];
  setTimeout(() => ac.abort(), 600);
  const r = (await send(A as never, "Run a slow command", { abortSignal: ac.signal }).catch((e) => ({ kind: `threw ${String(e).slice(0, 120)}` }))) as { kind?: string; result?: { status?: string } };
  out("P5.result", { kind: r?.kind, status: r?.result?.status }, 300);
  await settle();
});

await phase("P6.steer+queue", async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  script = [
    async () => {
      await gate;
      return answer("First answer.");
    },
    () => answer("Answer after the steer."),
    () => answer("Answer to the queued input."),
  ];
  const running = send(A as never, "A turn to steer");
  await sleep(200);
  try {
    out("P6.steer", await A.steerTurn("steer this way" as never));
  } catch (error) {
    out("P6.steer.error", String(error));
  }
  try {
    out("P6.queue", await send(A as never, "queued later"));
  } catch (error) {
    out("P6.queue.error", String(error));
  }
  release();
  await running;
  await settle(1000);
});

await phase("P7.input-history", async () => {
  await A.recordInputHistory("/mode plan" as never, "slash_command" as never);
  for (let skip = 0; skip < 3; skip++) {
    const e = (await A.recallPreviousInputHistory(skip as never)) as Record<string, unknown> | null;
    out(`P7.recall.${skip}`, e ? { kind: e.kind, text: e.text, keys: Object.keys(e).sort() } : null);
  }
});

await phase("P8.goal", async () => {
  const g = (await A.setTarget({ objective: "Make the probe pass" } as never)) as Record<string, unknown>;
  out("P8.setTarget", g ? Object.keys(g).sort() : g);
  await settle(300);
  await A.updateTargetStatus("paused" as never);
  out("P8.read", await A.readTarget());
  out("P8.session_target.rows", counts().session_target);
  out("P8.clear", await A.clearTarget());
});

await phase("P9.custom-title", async () => {
  await A.setCustomSessionTitle({ title: "My custom title" } as never);
});

let checkpoints: Array<Record<string, unknown>> = [];
await phase("P10.rewind", async () => {
  checkpoints = ((await A.listCheckpoints({ limit: 50 } as never)) ?? []) as Array<Record<string, unknown>>;
  out("P10.checkpoints", checkpoints.map((c) => Object.fromEntries(Object.entries(c).filter(([k]) => !/time|at$/i.test(k)))), 900);
  const target = checkpoints[1] ?? checkpoints[0];
  if (target) {
    const r = await A.submitPrompt(`/rewind ${String(target.id ?? target.checkpointId ?? "")}` as never);
    out("P10.result", r, 600);
  }
});

await phase("P11.fork", async () => {
  const r = (await A.forkFromCheckpoint({} as never)) as Record<string, unknown>;
  out("P11.result", r, 600);
});

let bId = "";
await phase("P12.new-session", async () => {
  const B = await makeApp("inventory-b");
  bId = B.sessionId;
  script = [() => answer("New session answer.")];
  await send(B as never, "Hi from the new session");
  await settle(500);
});

await phase("P13.resume-A", async () => {
  const A2 = await makeApp("inventory-a");
  const r = await A2.resume();
  out("P13.result", Object.fromEntries(Object.entries(r as Record<string, unknown>).filter(([k]) => /Count|status|directory/.test(k))), 600);
  script = [() => answer("Resumed answer.")];
  await send(A2 as never, "After resume");
  await settle(500);
});

await phase("P14.soft-delete-B", async () => {
  await (store as unknown as { softDeleteSession(id: string): Promise<void> }).softDeleteSession(bId);
  out("P14.getSession", await (store as unknown as { getSession(id: string): Promise<unknown> }).getSession(bId));
  const list = (await (store as unknown as { listSessions(i: unknown): Promise<Array<{ id: string }>> }).listSessions({ directory: dir, roots: true, limit: 50 })) ?? [];
  out("P14.list", list.map((s) => s.id));
});

for (const a of apps) await (a as { close?: () => Promise<void> }).close?.().catch(() => undefined);
await sleep(300);
endPhase("P15.close");

// ---------- final dump: counts, columns, one masked sample per table ----------
const final = counts();
for (const t of tables) {
  const cols = (db.query(`pragma table_info("${t}")`).all() as { name: string }[]).map((c) => c.name);
  out(`table.${t}`, `rows=${final[t]} cols=${cols.join(",")}`, 900);
}
out("homeDb", { existedBefore: homeDbExisted, existsAfter: existsSync(`${home}/.zcodium/cli/db/db.sqlite`) });
console.log(`done\tsessions=${sessMap.size}`);
process.exit(0);
