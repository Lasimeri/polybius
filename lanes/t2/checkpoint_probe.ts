// Lane t2, ninth brief, part 2: what the original's workspace checkpoints, `/rewind` and `/fork` do,
// pinned on the real bootstrap app (createZCodeApp through the registry backed test helper), a
// scripted model and a REAL FILE DATABASE, in a scratch HOME (the artifact store is
// $HOME/.zcodium/cli/artifacts) and a scratch workspace with a few files the tools change.
// Refuses to run unless HOME, os.homedir() and the workspace are under lanes/t2/scratch.
// Ids, the scratch paths and times are masked in the printout (lanes/t2/scratch/checkpoint-out).
// Run: HOME=$PWD/lanes/t2/scratch/checkpoint-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t2/checkpoint_probe.ts
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { Database } from "bun:sqlite";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
const home = process.env.HOME ?? "";
if (!home.startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be a scratch directory under lanes/t2/scratch");
}
const stamp = `${Date.now()}`;
const root = `${scratch}checkpoint/${stamp}`;
const dir = `${root}/project`;
if (!dir.startsWith(scratch)) throw new Error("the workspace must be under lanes/t2/scratch");
mkdirSync(dir, { recursive: true });
writeFileSync(`${dir}/a.txt`, "alpha\n");
writeFileSync(`${dir}/b.txt`, "beta\n");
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
  s = s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
  s = s.replace(/\b[0-9a-f]{32}\b/g, "<hex32>").replace(/\b[0-9a-f]{16}\b/g, "<hex16>");
  s = s.replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<iso>").replace(/\b1[6-9]\d{11}\b/g, "<ts>");
  return s.replace(/"gitUser":"[^"]*"/g, '"gitUser":"<user>"');
};
const outDir = `${scratch}checkpoint-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
console.log(`printout\t${outFile}`);
const out = (label: string, value: unknown, max = 600) => {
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
      if (prop === "savePart" && a0) tag += `(${a0.type})`;
      if (prop === "createSession" && a0) tag += `(${Object.keys(a0).sort().join(",")})`;
      if (prop === "updateSession" && a0) tag += `(${Object.keys(a0).filter((k) => k !== "id").join(",")})`;
      calls.push(tag);
      return v.apply(target, args);
    };
  },
});
const db = new Database(dbPath, { readonly: true });
const tables = (db.query("select name from sqlite_master where type='table' order by name").all() as { name: string }[]).map((r) => r.name);
const counts = () => Object.fromEntries(tables.map((t) => [t, (db.query(`select count(*) as n from "${t}"`).get() as { n: number }).n]));
let last = counts();
const files = () => Object.fromEntries(readdirSync(dir).sort().map((f) => [f, readFileSync(`${dir}/${f}`, "utf8")]));
const artifacts = () => {
  if (!existsSync(artifactRoot)) return [];
  return readdirSync(artifactRoot).sort().flatMap((s) =>
    readdirSync(`${artifactRoot}/${s}`).sort().map((f) => `${s}/${f} ${statSync(`${artifactRoot}/${s}/${f}`).size}`),
  );
};
const endPhase = (name: string) => {
  const now = counts();
  out(`${name}.calls`, calls.join(" "), 3000);
  out(`${name}.delta`, tables.filter((t) => now[t] !== last[t]).map((t) => `${t}${now[t]! - last[t]! >= 0 ? "+" : ""}${now[t]! - last[t]!}`).join(" "));
  out(`${name}.files`, files());
  out(`${name}.artifacts`, artifacts(), 1500);
  calls = [];
  last = now;
};

// ---------- scripted model ----------
type Msg = { role: string; content: unknown };
const usage = { inputTokens: 11, outputTokens: 5, totalTokens: 16, reasoningTokens: 2, cachedInputTokens: 3 };
const text = (m: Msg) => (typeof m.content === "string" ? m.content : JSON.stringify(m.content));
const calling = (...list: Array<[string, string, unknown]>) => ({ finishReason: "tool-calls", text: "", toolCalls: list.map(([id, name, input]) => ({ id, name, input })), usage });
const answer = (value: string) => ({ finishReason: "stop", text: value, usage });
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
let script: Array<() => unknown> = [];
const requests: Msg[][] = [];
const generate = async (request: { messages: Msg[] }) => {
  const sys = request.messages.filter((m) => m.role === "system").map(text).join("\n");
  if (sys.includes("Generate a concise title")) return answer("Probe title");
  requests.push(request.messages);
  const step = script.shift();
  return step ? await step() : answer("(script empty)");
};
const permissionBroker = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const send = async (a: Record<string, (...args: never[]) => Promise<unknown>>, input: string) => {
  const r = (await a.sendInput(input as never, {} as never)) as { kind?: string; completion?: Promise<unknown> };
  if (r?.kind === "started_turn" && r.completion) return { kind: r.kind, result: await r.completion };
  return r;
};
const makeApp = async (name: string) =>
  (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    sessionStore: store as never,
    modelExecutor: { generateText: generate } as never,
    runtimeConfig: { workingDirectory: dir, titleGeneration: {} },
    sessionId: createSessionId(name),
  })) as Record<string, (...args: never[]) => Promise<unknown>> & { sessionId: string };
const phase = async (name: string, body: () => Promise<void>) => {
  try {
    await body();
  } catch (error) {
    out(`${name}.error`, error instanceof Error ? `${error.message}` : String(error));
  }
  await sleep(200);
  endPhase(name);
};
const entries = (session: string) =>
  db.query("select id, type, data from session_entry where session_id = ? and type like '%workspace%' order by rowid").all(session) as Array<{ id: string; type: string; data: string }>;
const newMessages = (session: string, since: number) =>
  (db.query("select data from message where session_id = ? order by sequence").all(session) as Array<{ data: string }>).slice(since).map((r) => r.data);

// ---------- phases ----------
const A = await makeApp("checkpoint-a");
endPhase("C0.createApp");

await phase("C1.turn.read+edit+write", async () => {
  script = [
    () => calling(["call_read_a", "Read", { file_path: `${dir}/a.txt` }]),
    () => calling(["call_edit_a", "Edit", { file_path: `${dir}/a.txt`, old_string: "alpha", new_string: "ALPHA" }], ["call_write_made", "Write", { file_path: `${dir}/made.txt`, content: "one\n" }]),
    () => answer("Turn one done."),
  ];
  out("C1.result", ((await send(A, "Change the files please")) as { kind?: string }).kind);
});
await phase("C2.turn.overwrite", async () => {
  script = [
    () => calling(["call_read_b", "Read", { file_path: `${dir}/b.txt` }]),
    () => calling(["call_write_b", "Write", { file_path: `${dir}/b.txt`, content: "BETA\n" }]),
    () => answer("Turn two done."),
  ];
  out("C2.result", ((await send(A, "Overwrite b please")) as { kind?: string }).kind);
});
for (const e of entries(A.sessionId)) out("entry", { id: e.id, type: e.type, data: JSON.parse(e.data) }, 900);
const sample = artifacts()[0]?.split(" ")[0];
if (sample) out("artifact.sample", readFileSync(`${artifactRoot}/${sample}`, "utf8"), 1500);

let checkpoints: Array<Record<string, unknown>> = [];
await phase("C3.list", async () => {
  checkpoints = ((await A.listCheckpoints({ limit: 50 } as never)) ?? []) as Array<Record<string, unknown>>;
  for (const c of checkpoints) out("C3.checkpoint", c, 900);
  out("C3.rewind.bare", await A.submitPrompt("/rewind" as never), 900);
});
const byFile = (f: string) => checkpoints.find((c) => String(c.preview ?? "").includes(f) || JSON.stringify(c).includes(f));
out("C3.order", checkpoints.map((c) => String(c.checkpointId)));

let before = (db.query("select count(*) as n from message where session_id = ?").get(A.sessionId) as { n: number }).n;
await phase("C4.rewind.edit", async () => {
  // The Edit of a.txt is the first checkpoint of turn one (oldest last in the list, see C3.order).
  const target = checkpoints[checkpoints.length - 1];
  out("C4.target", target?.checkpointId);
  out("C4.result", await A.submitPrompt(`/rewind ${String(target?.checkpointId)}` as never), 1500);
});
for (const m of newMessages(A.sessionId, before)) out("C4.message", m, 1200);
before = (db.query("select count(*) as n from message where session_id = ?").get(A.sessionId) as { n: number }).n;

await phase("C5.rewind.created.after-user-edit", async () => {
  writeFileSync(`${dir}/made.txt`, "the user changed it\n");
  const target = checkpoints[checkpoints.length - 2];
  out("C5.target", target?.checkpointId);
  out("C5.result", await A.submitPrompt(`/rewind ${String(target?.checkpointId)}` as never), 1500);
});
for (const m of newMessages(A.sessionId, before)) out("C5.message", m, 1200);

await phase("C6.rewind.unknown", async () => {
  out("C6.result", await A.submitPrompt("/rewind checkpoint_nope" as never), 900);
});

await phase("C7.fork", async () => {
  const target = checkpoints[0];
  out("C7.target", target?.checkpointId);
  out("C7.result", await A.forkFromCheckpoint({ targetCheckpointId: target?.checkpointId } as never), 1500);
});
const sessions = db.query("select id, parent_id, title, task_type, title_source, title_message_id, revert, permission, last_outcome from session order by rowid").all() as Array<Record<string, unknown>>;
for (const s of sessions) out("session", s, 900);
const fork = sessions.find((s) => s.parent_id);
if (fork) {
  for (const m of newMessages(String(fork.id), 0)) out("C7.fork.message", m, 900);
  for (const e of db.query("select id, type, data from session_entry where session_id = ? order by rowid").all(String(fork.id)) as Array<{ id: string; type: string; data: string }>) out("C7.fork.entry", { id: e.id, type: e.type, data: JSON.parse(e.data) }, 900);
}
out("byFile.made", byFile("made")?.checkpointId);
console.log(`done\tids=${ids.size}`);
