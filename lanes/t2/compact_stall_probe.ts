// Lane t2, seventeenth brief part 3 (R-T3-NET-1): the original's compaction when the summary
// request's STREAM STALLS and `modelStream.idleTimeoutMs` is 1000 (a project file). Real bootstrap
// (createRegistryBackedTestApp without a model executor: the app's own model adapter, runner,
// idle timeout and openai-compatible provider) against a capture server on 127.0.0.1 (port 0).
// Per case: two turns (answered at once), then `/compact`. The compaction's streamed request is
// answered by the case's stream mode, its non-streamed fallback by the case's fallback mode:
//   stall      SSE headers + one role delta, then nothing (the connection stays open)
//   hang       no response at all (no headers)
//   tool-stall SSE headers + role delta + one complete tool call (Read), then nothing
//   reason-stall SSE headers + role delta + one reasoning_content delta + one content delta,
//              then nothing
//   ok         the summary;   500   HTTP 500 {"error":{"message":"summary endpoint down"}}
//   hang       (fallback) no response for 5000 ms, then the handler throws (bun answers 500)
// Printed: every request (kind, streamed, arrival ms since `/compact`), the compaction's warn/error
// logs (event, errorMessage), the `/compact` result or what it threw, and the parts written by
// the compaction (text parts cut). The retry count comes from ZCODE_MODEL_RETRY_MAX_RETRIES in
// the app's env (0, and 1 in the last case). The working directory is moved under
// lanes/t2/scratch. Refuses to run unless HOME and os.homedir() are under lanes/t2/scratch and
// no environment value (PATH excepted) names the real home directory.
// Run (repository root): env -u XDG_CONFIG_DIRS HOME=$PWD/lanes/t2/scratch/compact-stall-home \
//   ./x js --preload ./lanes/t3/sea_stub.ts lanes/t2/compact_stall_probe.ts [case ...]
import { Database } from "bun:sqlite";
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";

const scratch = `${import.meta.dir}/scratch/`;
const home = process.env.HOME ?? "";
const uid = String(process.getuid?.() ?? -1);
const realHome =
  readFileSync("/etc/passwd", "utf8")
    .split("\n")
    .map((line) => line.split(":"))
    .find((fields) => fields[2] === uid)?.[5] ?? "";
const leaks = Object.entries(process.env)
  .filter(([key, value]) => key !== "PATH" && key !== "_" && value !== undefined)
  .filter(([, value]) => realHome.length > 1 && (value as string).includes(realHome))
  .map(([key]) => key);
if (realHome.length < 2 || !home.startsWith(scratch) || homedir() !== home || leaks.length > 0) {
  console.log(`REFUSED: HOME under ${scratch}: ${home.startsWith(scratch)}, homedir: ${homedir() === home}, leaks: ${leaks.join(",") || "none"}`);
  process.exit(2);
}
mkdirSync(home, { recursive: true });
mkdirSync(`${scratch}compact-stall-cwd`, { recursive: true });
process.chdir(`${scratch}compact-stall-cwd`);

const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createApiKeyProviderConfig } = await import(`${R}/bootstrap/tests/provider-config-fixtures.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const PR = await import(`${R}/bootstrap/node_modules/@zcode/provider/src/index.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}compact-stall/${stamp}`;
mkdirSync(`${root}/.git`, { recursive: true });
mkdirSync(`${root}/db`, { recursive: true });
const outDir = `${scratch}compact-stall-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
writeFileSync(outFile, "");
let port = 0;
const mask = (s: string) => s.split(`127.0.0.1:${port}`).join("127.0.0.1:PORT").split(root).join("<root>");
let lines = 0;
const out = (tag: string, value: unknown) => {
  const text = mask(`${tag}\t${typeof value === "string" ? value : JSON.stringify(value)}`);
  lines += 1;
  console.log(text);
  appendFileSync(outFile, `${text}\n`);
};

// ---------- the capture server ----------
const SUMMARY = "<analysis>a</analysis>\n<summary>The summary.</summary>";
type StreamMode = "stall" | "hang" | "tool-stall" | "reason-stall";
type FallbackMode = "ok" | "500" | "hang";
// A hanging fallback is ended by closing the server's connections after this long.
const FALLBACK_HANG_MS = 5000;
let hangs: Array<() => void> = [];
let streamMode: StreamMode = "stall";
let fallbackMode: FallbackMode = "ok";
let caseName = "";
let t0 = Date.now();
let seen = 0;
const enc = new TextEncoder();
const chunk = (delta: unknown, finish: string | null, usage?: unknown) =>
  `data: ${JSON.stringify({ id: "c1", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }], ...(usage ? { usage } : {}) })}\n\n`;
const usage = { prompt_tokens: 100, completion_tokens: 5, total_tokens: 105 };
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  idleTimeout: 0,
  async fetch(req) {
    seen += 1;
    const text = await req.text();
    let body: Record<string, unknown> = {};
    try {
      body = JSON.parse(text);
    } catch {
      out(`${caseName}.req${seen}.unparsed`, text.slice(0, 200));
    }
    const messages = (body.messages ?? []) as Array<{ role: string; content: unknown }>;
    const last = messages[messages.length - 1];
    const lastText = typeof last?.content === "string" ? last.content : JSON.stringify(last?.content ?? null);
    const compaction = lastText.includes("summary");
    const streamed = body.stream === true;
    const at = Date.now() - t0;
    let answer = "answered";
    let response: Response | Promise<Response>;
    if (compaction && streamed && streamMode === "hang") {
      answer = "hang (no headers)";
      response = new Promise<Response>(() => undefined);
    } else if (compaction && streamed) {
      answer = {
        stall: "role delta, then nothing",
        "tool-stall": "role delta + tool call Read, then nothing",
        "reason-stall": "role delta + reasoning_content + content, then nothing",
      }[streamMode as "stall" | "tool-stall" | "reason-stall"];
      const stream = new ReadableStream({
        start(controller) {
          controller.enqueue(enc.encode(chunk({ role: "assistant", content: "" }, null)));
          if (streamMode === "tool-stall") {
            controller.enqueue(
              enc.encode(chunk({ tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name: "Read", arguments: '{"file_path":"/x"}' } }] }, null)),
            );
          }
          if (streamMode === "reason-stall") {
            controller.enqueue(enc.encode(chunk({ reasoning_content: "think" }, null)));
            controller.enqueue(enc.encode(chunk({ content: "partial" }, null)));
          }
        },
      });
      response = new Response(stream, { headers: { "content-type": "text/event-stream", "cache-control": "no-cache" } });
    } else if (compaction && fallbackMode === "hang") {
      answer = `hang (no headers) for ${FALLBACK_HANG_MS} ms, then the handler throws (bun answers 500)`;
      response = new Promise<Response>((_resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("probe closes the hanging fallback")), FALLBACK_HANG_MS);
        hangs.push(() => clearTimeout(timer));
      });
    } else if (compaction && fallbackMode === "500") {
      answer = "HTTP 500";
      response = new Response(JSON.stringify({ error: { message: "summary endpoint down" } }), { status: 500, headers: { "content-type": "application/json" } });
    } else if (streamed) {
      const content = compaction ? SUMMARY : "Hi.";
      const sse = chunk({ role: "assistant", content }, null) + chunk({}, "stop", usage) + "data: [DONE]\n\n";
      response = new Response(sse, { headers: { "content-type": "text/event-stream" } });
    } else {
      const content = compaction ? SUMMARY : "Hi.";
      response = Response.json({ id: "c1", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content }, finish_reason: "stop" }], usage });
    }
    out(`${caseName}.req${seen}`, { kind: compaction ? "compaction" : "turn", streamed, atMs: at, answer });
    return response;
  },
});
port = server.port;

const providerRegistry = new PR.ProviderRegistry([
  {
    providerId: "local",
    config: createApiKeyProviderConfig({
      apiFormat: "openai-chat-completions",
      apiKey: "k-probe",
      baseURL: `http://127.0.0.1:${port}/v1`,
      models: ["m1"],
    }),
    models: [
      {
        modelId: "m1",
        config: new PR.ModelConfig({
          enabled: true,
          visibility: "visible",
          properties: new PR.ModelPropertiesConfig({
            requiresMfjsToolSchema: false,
            contextWindow: 131072,
            inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
            outputFormat: { supportsText: true },
            supportsToolCall: true,
            supportsJsonSchemaOutput: false,
            supportsNativeWebSearch: false,
            supportsMidConversationSystem: false,
          }),
          // As lanes/t2/compact_configured_probe.ts (the registry requires option specs).
          optionSpecs: new PR.ModelOptionSpecsConfig({
            reasoningLevel: { values: ["off", "low", "high"], map: '{"reasoning_effort":reasoningLevel}' },
            maxOutputTokens: { max: 4096, map: '{"max_completion_tokens":maxOutputTokens}' },
          }),
        }),
      },
    ],
  },
]);

// ---------- logs: the compaction's warn and error records ----------
const loggerOf = (): unknown =>
  new Proxy({}, {
    get(_t, prop) {
      if (prop === "then" || typeof prop === "symbol") return undefined;
      if (prop === "child") return () => loggerOf();
      return (message: unknown, context: Record<string, unknown> | undefined) => {
        const event = String(context?.event ?? "");
        if ((prop === "warn" || prop === "error") && (event.includes("compact") || String(message).toLowerCase().includes("compact"))) {
          out(`${caseName}.log.${String(prop)}`, { message, event, errorMessage: context?.errorMessage, atMs: Date.now() - t0 });
        }
      };
    },
  });
const loggerFactory = new Proxy({}, {
  get(_t, prop) {
    if (prop === "then" || typeof prop === "symbol") return undefined;
    if (prop === "createLogger") return () => loggerOf();
    return async () => undefined;
  },
});
const permissionBroker = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };

const cases: Array<{ name: string; stream: StreamMode; fallback: FallbackMode; retries: string }> = [
  { name: "stall-ok", stream: "stall", fallback: "ok", retries: "0" },
  { name: "stall-500", stream: "stall", fallback: "500", retries: "0" },
  { name: "hang-ok", stream: "hang", fallback: "ok", retries: "0" },
  { name: "tool-stall", stream: "tool-stall", fallback: "ok", retries: "0" },
  { name: "reason-stall", stream: "reason-stall", fallback: "ok", retries: "0" },
  { name: "stall-hang", stream: "stall", fallback: "hang", retries: "0" },
  { name: "stall-ok-r1", stream: "stall", fallback: "ok", retries: "1" },
];
const wanted = process.argv.slice(2);
out("server", `http://127.0.0.1:${port}/v1`);
for (const c of cases) {
  if (wanted.length > 0 && !wanted.includes(c.name)) continue;
  caseName = c.name;
  streamMode = c.stream;
  fallbackMode = c.fallback;
  const dir = `${root}/${c.name}`;
  mkdirSync(dir, { recursive: true });
  writeFileSync(`${dir}/zcode.json`, `${JSON.stringify({ modelStream: { idleTimeoutMs: 1000 } })}\n`);
  const dbPath = `${root}/db/${c.name}.sqlite`;
  const store = await storage.SqliteSessionStore.openStartup({ dbPath });
  try {
    const app = (await createRegistryBackedTestApp({
      skipUserConfig: true,
      env: { ZCODE_MODEL_RETRY_MAX_RETRIES: c.retries },
      permissionBroker,
      loggerFactory,
      sessionStore: store as never,
      providerRegistry,
      runtimeConfig: {
        workingDirectory: dir,
        titleGeneration: { enabled: false },
        modelSelection: { providerId: "local", modelId: "m1", options: { reasoningLevel: "off" } },
      },
      sessionId: createSessionId(c.name),
    })) as Record<string, (...args: never[]) => Promise<unknown>>;
    const send = async (input: string) => {
      const r = (await app.sendInput(input as never, {} as never)) as { kind?: string; completion?: Promise<unknown> };
      if (r?.kind === "started_turn" && r.completion) await r.completion;
    };
    out(`${c.name}.case`, { stream: c.stream, fallback: c.fallback, retries: c.retries, idleTimeoutMs: 1000 });
    await send("Say hi");
    await send("Say hi again");
    const db = new Database(dbPath, { readonly: true });
    const mark = (db.query("select coalesce(max(rowid), 0) as n from part").get() as { n: number }).n;
    t0 = Date.now();
    try {
      const result = (await app.submitPrompt("/compact" as never)) as Record<string, unknown>;
      const inner = (result?.result ?? result) as Record<string, unknown>;
      out(`${c.name}.compact.result`, { atMs: Date.now() - t0, kind: result?.kind, response: inner?.response });
    } catch (error) {
      const e = error as Record<string, unknown>;
      out(`${c.name}.compact.thrown`, { atMs: Date.now() - t0, message: e?.message, type: e?.type, name: e?.name });
    }
    const parts = db.query("select data from part where rowid > ? order by rowid").all(mark) as Array<{ data: string }>;
    for (const [i, p] of parts.entries()) {
      const part = JSON.parse(p.data) as Record<string, unknown>;
      const { id: _id, sessionID: _s, messageID: _m, ...rest } = part;
      if (typeof rest.text === "string") rest.text = (rest.text as string).slice(0, 120);
      out(`${c.name}.part${i}`, JSON.stringify(rest).slice(0, 700));
    }
    db.close();
  } catch (error) {
    out(`${c.name}.ERROR`, String((error as Error)?.stack ?? error).slice(0, 2000));
  }
}
hangs.forEach((clear) => clear());
hangs = [];
server.stop(true);
out("summary", { requests: seen, lines: lines + 1, file: outFile });
process.exit(0);
