// Lane t2, sixteenth brief part 1: the original's compaction summary request for a CONFIGURED model
// (an OpenAI-compatible provider with declared headers, a key and option maps), pinned on the real
// bootstrap (createRegistryBackedTestApp without a model executor: the app builds its own model
// adapter, so the request goes through the original's AiSdkModelExecution, option-map fetch and
// openai-compatible provider) against a capture server on 127.0.0.1 (port 0). Two turns, then
// `/compact`; every request the server receives is printed (method, path, sorted headers, body
// fields besides messages and tools, message and tool counts, the head of the last message).
// Model m1 declares maxOutputTokens.max 4096 (level high), m2 64000 (level low); the third case
// (m1, level off) answers the compaction's streamed request with an empty stream (only [DONE]),
// so the original sends its non-streamed fallback summary request.
// Refuses to run unless HOME and os.homedir() are under lanes/t2/scratch and no environment value
// (PATH excepted) names the real home directory. The port is masked in the printout.
// Run: HOME=$PWD/lanes/t2/scratch/compact-cfg-home ./x js --preload ./lanes/t3/sea_stub.ts \
//        lanes/t2/compact_configured_probe.ts
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";

const scratch = `${process.cwd()}/lanes/t2/scratch/`;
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

const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createApiKeyProviderConfig } = await import(`${R}/bootstrap/tests/provider-config-fixtures.ts`);
const storage = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const PR = await import(`${R}/bootstrap/node_modules/@zcode/provider/src/index.ts`);

const stamp = `${Date.now()}`;
const root = `${scratch}compact-cfg/${stamp}`;
const dir = `${root}/project`;
mkdirSync(dir, { recursive: true });
mkdirSync(`${root}/db`, { recursive: true });
const outDir = `${scratch}compact-cfg-out`;
mkdirSync(outDir, { recursive: true });
const outFile = `${outDir}/${stamp}.txt`;
writeFileSync(outFile, "");
let port = 0;
const mask = (s: string) => s.split(`127.0.0.1:${port}`).join("127.0.0.1:PORT").split(dir).join("<dir>");
let lines = 0;
const out = (tag: string, value: unknown) => {
  const text = mask(`${tag}\t${typeof value === "string" ? value : JSON.stringify(value)}`);
  lines += 1;
  console.log(text);
  appendFileSync(outFile, `${text}\n`);
};

// ---------- the capture server ----------
const SUMMARY = "<analysis>a</analysis>\n<summary>The summary.</summary>";
let seen = 0;
let breakCompactionStream = false;
const chunk = (delta: unknown, finish: string | null, usage?: unknown) =>
  `data: ${JSON.stringify({ id: "c1", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }], ...(usage ? { usage } : {}) })}\n\n`;
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    seen += 1;
    const url = new URL(req.url);
    const headers: string[] = [];
    req.headers.forEach((value, key) => headers.push(`${key}: ${value}`));
    headers.sort();
    const text = await req.text();
    let body: Record<string, unknown> = {};
    try {
      body = JSON.parse(text);
    } catch {
      out(`req${seen}.body.unparsed`, text.slice(0, 200));
    }
    const messages = (body.messages ?? []) as Array<{ role: string; content: unknown }>;
    const last = messages[messages.length - 1];
    const lastText = typeof last?.content === "string" ? last.content : JSON.stringify(last?.content ?? null);
    const compaction = lastText.includes("summary");
    out(`req${seen}.line`, `${req.method} ${url.pathname}${url.search}`);
    out(`req${seen}.headers`, headers);
    out(`req${seen}.keys`, Object.keys(body));
    out(`req${seen}.fields`, Object.fromEntries(Object.entries(body).filter(([k]) => k !== "messages" && k !== "tools")));
    out(`req${seen}.counts`, { messages: messages.length, roles: messages.map((m) => m.role), tools: Array.isArray(body.tools) ? body.tools.length : null });
    out(`req${seen}.last`, lastText.slice(0, 80));
    out(`req${seen}.kind`, compaction ? "compaction" : "turn");
    const answer = compaction ? SUMMARY : "Hi.";
    const usage = { prompt_tokens: 100, completion_tokens: 5, total_tokens: 105 };
    if (body.stream === true && compaction && breakCompactionStream) {
      out(`req${seen}.answer`, "empty stream (only [DONE])");
      return new Response("data: [DONE]\n\n", { headers: { "content-type": "text/event-stream" } });
    }
    if (body.stream === true) {
      const sse = chunk({ role: "assistant", content: answer }, null) + chunk({}, "stop", usage) + "data: [DONE]\n\n";
      return new Response(sse, { headers: { "content-type": "text/event-stream" } });
    }
    return Response.json({ id: "c1", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content: answer }, finish_reason: "stop" }], usage });
  },
});
port = server.port;

// ---------- the configured provider ----------
const LEVEL_MAP = '{"reasoning_effort":reasoningLevel}';
const MAX_MAP = '{"max_completion_tokens":maxOutputTokens}';
const modelConfig = (max: number) =>
  new PR.ModelConfig({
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
    optionSpecs: new PR.ModelOptionSpecsConfig({
      reasoningLevel: { values: ["off", "low", "high"], map: LEVEL_MAP },
      maxOutputTokens: { max, map: MAX_MAP },
    }),
  });
const providerRegistry = new PR.ProviderRegistry([
  {
    providerId: "local",
    config: createApiKeyProviderConfig({
      apiFormat: "openai-chat-completions",
      apiKey: "k-probe",
      baseURL: `http://127.0.0.1:${port}/v1`,
      headers: { "X-Probe-One": "1", "x-probe-two": "two" },
      models: ["m1", "m2"],
    }),
    models: [
      { modelId: "m1", config: modelConfig(4096) },
      { modelId: "m2", config: modelConfig(64000) },
    ],
  },
]);
out("server", `http://127.0.0.1:${port}/v1`);

const loggerOf = (): unknown =>
  new Proxy({}, {
    get(_t, prop) {
      if (prop === "then" || typeof prop === "symbol") return undefined;
      if (prop === "child") return () => loggerOf();
      return () => undefined;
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

const runCase = async (name: string, modelId: string, level: string) => {
  const store = await storage.SqliteSessionStore.openStartup({ dbPath: `${root}/db/${name}.sqlite` });
  const app = (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    permissionBroker,
    loggerFactory,
    sessionStore: store as never,
    providerRegistry,
    runtimeConfig: {
      workingDirectory: dir,
      titleGeneration: { enabled: false },
      modelSelection: { providerId: "local", modelId, options: { reasoningLevel: level } },
    },
    sessionId: createSessionId(name),
  })) as Record<string, (...args: never[]) => Promise<unknown>>;
  const send = async (input: string) => {
    const r = (await app.sendInput(input as never, {} as never)) as { kind?: string; completion?: Promise<unknown> };
    if (r?.kind === "started_turn" && r.completion) await r.completion;
  };
  out(`case`, `${name} ${modelId} level=${level}`);
  await send("Say hi");
  await send("Say hi again");
  const result = (await app.submitPrompt("/compact" as never)) as Record<string, unknown>;
  out(`${name}.compact.response`, String(result?.response ?? (result?.result as Record<string, unknown>)?.response ?? ""));
};
try {
  await runCase("cfg-m1", "m1", "high");
  await runCase("cfg-m2", "m2", "low");
  breakCompactionStream = true;
  await runCase("cfg-m1-fallback", "m1", "off");
} catch (error) {
  out("ERROR", String((error as Error)?.stack ?? error).slice(0, 2000));
}
server.stop(true);
out("summary", { requests: seen, lines: lines + 1, file: outFile });
