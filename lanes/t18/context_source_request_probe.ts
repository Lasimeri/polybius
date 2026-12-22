// Lane t18 run 17 item 1: what the original's real application object puts into the system prompt
// (the environment block) and the meta context message of the first request, through its
// NodeContextSourceAdapter, for a project with a `.git` entry, an instruction file and a package
// file. Cases:
//   FILES    the files are there before the app is made; SHELL is /usr/bin/zsh
//   NOSHELL  the same without SHELL
//   LATE     AGENTS.md is rewritten after the app is made, before the first prompt
//   CHANGED  AGENTS.md is rewritten between the first and the second prompt (second request)
//   ABOVE    the app starts in <project>/a/b; the .git entry, AGENTS.md and package.json are above
// Real registry (user file provider `local`) against a scripted server on 127.0.0.1.
// Record: lanes/t18/context_source_request_probe.out, one JSON array per line: [case, request
// number, environment block, context message]; SCRATCH is the case's directory, HOST the system
// version, DATE today's date.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/context_source_request_probe.ts
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, release } from "node:os";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
// One directory per case, reused by every run. The ceiling keeps the original's git calls out of
// any repository above it.
const cases = `${process.cwd()}/../target/t18/probe-scratch/context-request`.replace("/Rust-Port/..", "");
process.env.GIT_CEILING_DIRECTORIES = cases;

const bodies: Record<string, unknown>[] = [];
const sse = (text: string) =>
  [
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta: { role: "assistant", content: text }, finish_reason: null }] },
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta: {}, finish_reason: "stop" }] },
    { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } },
  ].map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n";
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(req) {
    if (req.method === "GET") {
      return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
    }
    const body = (await req.json()) as Record<string, unknown>;
    bodies.push(body);
    if (body.stream !== true) {
      return Response.json({ id: "c", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content: "Answer." }, finish_reason: "stop" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } });
    }
    return new Response(sse("Answer."), { headers: { "content-type": "text/event-stream" } });
  },
});
const base = `http://127.0.0.1:${server.port}/v1`;
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const LOG: string[] = [];
const allow = async () => ({ decision: "allow", resolvedAt: new Date() });
for (const kase of ["FILES", "NOSHELL", "LATE", "CHANGED", "ABOVE"]) {
  const dir = `${cases}/${kase}`;
  const project = `${dir}/project`;
  const start = kase === "ABOVE" ? `${project}/a/b` : project;
  const home = `${dir}/home`;
  for (const d of [`${project}/.git`, start, `${home}/.zcodium`, `${dir}/user`]) mkdirSync(d, { recursive: true });
  writeFileSync(`${project}/AGENTS.md`, "Project rule one.\n");
  writeFileSync(`${home}/.zcodium/AGENTS.md`, "User rule.\n");
  writeFileSync(`${project}/package.json`, JSON.stringify({ name: "x", scripts: { build: "tsc" } }));
  const env: Record<string, string> = {
    HOME: home,
    PATH: process.env.PATH ?? "",
    ...(kase === "NOSHELL" ? {} : { SHELL: "/usr/bin/zsh" }),
    ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
    ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
    ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  };
  const userFile = `${dir}/user/config.json`;
  writeFileSync(userFile, JSON.stringify({
    provider: { local: { kind: "openai-compatible", options: { baseURL: base, apiKey: "k-test" }, models: { m: {} } } },
    model: "local/m",
  }));
  // The original imports the user file into the personal file once, with that run's port: a
  // later run in the same directory sets its own.
  if (existsSync(`${dir}/personal.json`)) {
    writeFileSync(`${dir}/personal.json`, readFileSync(`${dir}/personal.json`, "utf8").replace(/127\.0\.0\.1:\d+/g, `127.0.0.1:${server.port}`));
  }
  const registry: any = await startProcessProviderRegistryRuntime(env, { standalone: { legacyCliUserConfigFilePath: userFile } } as never);
  const before = bodies.length;
  const app: any = await createZCodeApp({
    modelSelectionMode: "cli-default",
    env,
    providerRegistry: registry.runtime.registryService,
    configuredDefaultModelSelection: registry.configuredDefaultModelSelection,
    eventStore: createInMemorySessionEventStore(),
    permissionBroker: { requestPermission: allow },
    runtimeConfig: { workingDirectory: start },
    sessionId: createSessionId(`context-request-${kase}`),
    skipUserConfig: true,
  } as never);
  if (kase === "LATE") writeFileSync(`${project}/AGENTS.md`, "Project rule two.\n");
  await app.submitPrompt("Say one.", { requestPermission: allow });
  if (kase === "CHANGED") {
    writeFileSync(`${project}/AGENTS.md`, "Project rule two.\n");
    await app.submitPrompt("Say two.", { requestPermission: allow });
  }
  await new Promise((r) => setTimeout(r, 300));
  await app.close?.();
  const now = new Date();
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  const neutral = (text: string) => text.split(dir).join("SCRATCH").split(release()).join("HOST").split(today).join("DATE");
  const text = (m: any): string => (typeof m.content === "string" ? m.content : m.content.map((p: any) => p.text).join(""));
  bodies.slice(before).filter((b) => /Say (one|two)\./.test(JSON.stringify(b)) && Array.isArray(b.tools)).forEach((body, i) => {
    const messages = body.messages as any[];
    const system = text(messages[0]);
    const from = system.indexOf("# Environment");
    const block = system.slice(from, system.indexOf("\n\n", from));
    const context = messages.find((m) => m.role === "user" && text(m).includes("# agentsMd"));
    LOG.push(JSON.stringify([kase, i + 1, neutral(block), context ? neutral(text(context)) : null]));
  });
  registry.dispose?.();
}
server.stop(true);
writeFileSync(`${process.cwd()}/lanes/t18/context_source_request_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows written`);
process.exit(0);
