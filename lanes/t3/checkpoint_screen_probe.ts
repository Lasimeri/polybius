// Lane t3, twelfth brief: what the screen's checkpoints, `/rewind` and `/fork` must do, pinned on
// the original's real bootstrap app (createZCodeApp through the registry backed test helper), a
// scripted model and a REAL FILE DATABASE in a scratch HOME (artifacts under
// $HOME/.zcodium/cli/artifacts) and a scratch workspace:
//   P1 whose session a SUBAGENT's Write checkpoint belongs to (and whether the parent lists it),
//   P4 where the rewind notice goes in the next request after `/rewind latest`,
//   P6 what the first request of a forked session (reopened as the TUI's forkApp does) carries.
// Refuses to run unless HOME, os.homedir() and the workspace are under lanes/t3/scratch.
// Ids, the scratch paths and times are masked in the printout (lanes/t3/scratch/checkpoint-out).
// Run: HOME=$PWD/lanes/t3/scratch/checkpoint-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t3/checkpoint_screen_probe.ts
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t3/scratch/`;
const home = process.env.HOME ?? "";
if (!home.startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be a scratch directory under lanes/t3/scratch");
}
const stamp = `${Date.now()}`;
const root = `${scratch}checkpoint/${stamp}`;
const dir = `${root}/project`;
if (!dir.startsWith(scratch)) throw new Error("the workspace must be under lanes/t3/scratch");
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/a.txt`, "alpha\n");
const dbPath = `${root}/db/db.sqlite`;
mkdirSync(`${root}/db`, { recursive: true });
const artifactRoot = `${home}/.zcodium/cli/artifacts`;

// ---------- masking ----------
const ids = new Map<string, string>();
const named = (prefix: string, m: string) => {
  if (!ids.has(m)) ids.set(m, `<${prefix}${[...ids.values()].filter((v) => v.startsWith(`<${prefix}`)).length + 1}>`);
  return ids.get(m)!;
};
const mask = (s: string): string => {
  s = s.split(root).join("<ROOT>").split(home).join("<HOME>");
  s = s.replace(/sess_[A-Za-z0-9_-]{8,}/g, (m) => named("S", m));
  s = s.replace(/checkpoint_[0-9a-f-]{36}/g, (m) => named("C", m));
  s = s.replace(/rewind_[0-9a-f-]{36}/g, (m) => named("R", m));
  s = s.replace(/\b(msg|part)_[0-9a-z]{8}_[0-9a-f-]{36}\b/g, (m) => named(m.slice(0, 1).toUpperCase() + "m", m));
  s = s.replace(/tool-result-[0-9a-f-]{36}/g, (m) => named("A", m));
  s = s.replace(/\bagent[-_][A-Za-z0-9-]{6,}/g, (m) => named("G", m));
  s = s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
  s = s.replace(/\b[0-9a-f]{32}\b/g, "<hex32>").replace(/\b[0-9a-f]{16}\b/g, "<hex16>");
  s = s.replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<iso>").replace(/\b1[6-9]\d{11}\b/g, "<ts>");
  return s.replace(/"gitUser":"[^"]*"/g, '"gitUser":"<user>"');
};
const outDir = `${scratch}checkpoint-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
console.log(`printout\t${outFile}`);
const out = (label: string, value: unknown, max = 900) => {
  const s = mask(typeof value === "string" ? value : JSON.stringify(value) ?? "undefined");
  appendFileSync(outFile, `${label}\t${s.length > max ? `${s.slice(0, max)}...(${s.length})` : s}\n`);
};

const store = await storage.SqliteSessionStore.openStartup({ dbPath });
const db = new Database(dbPath, { readonly: true });
const files = () => Object.fromEntries(readdirSync(dir).sort().map((f) => [f, readFileSync(`${dir}/${f}`, "utf8")]));
const artifacts = () => {
  if (!existsSync(artifactRoot)) return [];
  return readdirSync(artifactRoot).sort().map((s) => `${s}: ${readdirSync(`${artifactRoot}/${s}`).length} file(s)`);
};

// ---------- scripted model (parent and child kept apart by the child's system prompt) ----------
type Msg = { role: string; content: unknown };
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16, reasoningTokens: 2, cachedInputTokens: 3 };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const isChild = (messages: Msg[]) =>
  messages.some((m) => m.role === "system" && text(m).includes("You are an agent for ZCode CLI"));
const calling = (...list: Array<[string, string, unknown]>) => ({ finishReason: "tool-calls", text: "", toolCalls: list.map(([id, name, input]) => ({ id, name, input })), usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
let parentScript: Array<() => unknown> = [];
let childScript: Array<() => unknown> = [];
let parentRequests: Msg[][] = [];
const generate = async (request: { messages: Msg[] }) => {
  const sys = request.messages.filter((m) => m.role === "system").map(text).join("\n");
  if (sys.includes("Generate a concise title")) return answer("Probe title");
  const child = isChild(request.messages);
  if (!child) parentRequests.push(request.messages);
  const step = (child ? childScript : parentScript).shift();
  return step ? await step() : answer("(script empty)");
};
const permissionBroker = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const send = async (a: Record<string, (...args: never[]) => Promise<unknown>>, input: string) => {
  const r = (await a.sendInput(input as never, {} as never)) as { kind?: string; completion?: Promise<unknown> };
  if (r?.kind === "started_turn" && r.completion) return { kind: r.kind, result: await r.completion };
  return r;
};
type App = Record<string, (...args: never[]) => Promise<unknown>> & { sessionId: string };
const makeApp = async (sessionId: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir, titleGeneration: {} },
    sessionId: sessionId as never,
  })) as App;
const phase = async (name: string, body: () => Promise<void>) => {
  try {
    await body();
  } catch (error) {
    out(`${name}.error`, error instanceof Error ? `${error.message}` : String(error));
  }
  await sleep(200);
  out(`${name}.files`, files());
  out(`${name}.artifacts`, artifacts());
};
const sessions = () =>
  db.query("select id, parent_id, task_type from session order by rowid").all() as Array<{ id: string; parent_id: string | null; task_type: string }>;
const checkpointEntries = (session: string) =>
  (db.query("select data from session_entry where session_id = ? and type = 'runtime/workspace_checkpoint' order by rowid").all(session) as Array<{ data: string }>).map((r) => r.data);
const brief = (messages: Msg[]) => messages.filter((m) => m.role !== "system").map((m) => `${m.role}:${mask(text(m)).slice(0, 700)}`);
const sessionMessages = (session: string) =>
  (db.query("select data from message where session_id = ? order by sequence").all(session) as Array<{ data: string }>).map((r) => {
    const d = JSON.parse(r.data) as Record<string, unknown>;
    const meta = (d.metadata ?? {}) as Record<string, unknown>;
    return `${d.role}|${String(meta.source ?? "")}|${String(meta.visibility ?? "")}|fork=${meta.forkOrigin ? "y" : "n"}`;
  });

// ---------- phases ----------
const A = await makeApp(createSessionId("checkpoint-screen-a") as string);

await phase("P1.subagent.write", async () => {
  parentScript = [
    () => calling(["call_agent", "Agent", { description: "Make a file", prompt: "Write child.txt.", subagent_type: "general-purpose" }]),
    () => answer("Parent done."),
  ];
  childScript = [
    () => calling(["child_write", "Write", { file_path: `${dir}/child.txt`, content: "kid\n" }]),
    () => answer("Child wrote it."),
  ];
  out("P1.result", ((await send(A, "Use an agent please")) as { kind?: string }).kind);
});
for (const s of sessions()) {
  out("P1.session", { id: s.id, parent: s.parent_id, task: s.task_type, checkpoints: checkpointEntries(s.id).length });
}
out("P1.parent.list", ((await A.listCheckpoints({ limit: 50 } as never)) ?? []) as unknown[]);
out("P1.parent.status", ((await A.submitPrompt("/rewind" as never)) as { response?: string }).response);

await phase("P2.parent.write", async () => {
  parentScript = [
    () => calling(["call_write_p", "Write", { file_path: `${dir}/p.txt`, content: "p\n" }]),
    () => answer("Wrote p."),
  ];
  out("P2.result", ((await send(A, "Write p please")) as { kind?: string }).kind);
});
const list = ((await A.listCheckpoints({ limit: 50 } as never)) ?? []) as Array<Record<string, unknown>>;
out("P2.parent.list", list.map((c) => ({ id: c.checkpointId, preview: c.preview, fileCount: c.fileCount })));

await phase("P3.rewind.latest", async () => {
  out("P3.result", ((await A.submitPrompt("/rewind latest" as never)) as { response?: string }).response);
});

await phase("P4.after.rewind", async () => {
  parentRequests = [];
  parentScript = [() => answer("Noted.")];
  out("P4.result", ((await send(A, "After the rewind")) as { kind?: string }).kind);
  out("P4.request.count", parentRequests.length);
  for (const line of brief(parentRequests[0] ?? [])) out("P4.request", line, 400);
});

let forkId = "";
await phase("P5.fork", async () => {
  const result = (await A.forkFromCheckpoint({} as never)) as Record<string, unknown>;
  forkId = String(result.forkedSessionId ?? "");
  out("P5.result", { response: result.response, copied: result.copiedMessageCount, restored: result.restoredFileCount, files: result.restoredFiles });
});

await phase("P6.fork.first.request", async () => {
  const B = await makeApp(forkId);
  parentRequests = [];
  parentScript = [() => answer("In the fork.")];
  out("P6.result", ((await send(B, "In the fork")) as { kind?: string }).kind);
  out("P6.request.count", parentRequests.length);
  for (const line of brief(parentRequests[0] ?? [])) out("P6.request", line, 400);
});
for (const line of sessionMessages(forkId)) out("P6.fork.message", line);

// Control: the parent reopened the same way; does its first request carry its history?
await phase("P7.parent.reopened", async () => {
  const C = await makeApp(A.sessionId);
  parentRequests = [];
  parentScript = [() => answer("Back in the parent.")];
  out("P7.result", ((await send(C, "Back in the parent")) as { kind?: string }).kind);
  out("P7.request.count", parentRequests.length);
  for (const line of brief(parentRequests[0] ?? [])) out("P7.request", line, 300);
});
console.log(`done\tids=${ids.size}`);
