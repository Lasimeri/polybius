// Lane t18 run 9 item 4: the output limit of the original's MAIN request (and its title request)
// for a personal provider that speaks chat completions when the user set no limit. The real
// provider registry runtime of the CLI (startProcessProviderRegistryRuntime, standalone, with the
// repository's built-in rule file and a scratch personal file), fed by a legacy user file
// `~/.zcodium/cli/config.json` that declares provider `local` (openai-compatible, model `m`, no
// `limit`) as the screen's user would; the real app (createZCodeApp) with its real model adapter
// against a scripted server on 127.0.0.1. Printed: the model's resolved `optionSpecs.maxOutputTokens`
// and `contextWindow`, then per request the fields other than messages and tools.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/main_request_limit_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const home = process.env.HOME as string;
const dir = `${scratch}main-limit-probe`;
mkdirSync(`${dir}/project/.git`, { recursive: true });
mkdirSync(`${dir}/credentials`, { recursive: true });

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
    const isTitle = JSON.stringify(body.messages ?? "").includes("title-generation task");
    const text = isTitle ? '{"title":"Probe title"}' : "Answer.";
    if (body.stream) {
      return new Response(sse(text), { headers: { "content-type": "text/event-stream" } });
    }
    return Response.json({
      id: "c", object: "chat.completion", created: 1, model: "m",
      choices: [{ index: 0, message: { role: "assistant", content: text }, finish_reason: "stop" }],
      usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 },
    });
  },
});

const userFile = `${home}/.zcodium/cli/config.json`;
mkdirSync(`${home}/.zcodium/cli`, { recursive: true });
writeFileSync(userFile, JSON.stringify({
  provider: { local: { kind: "openai-compatible", options: { baseURL: `http://127.0.0.1:${server.port}/v1`, apiKey: "k-test" }, models: { m: {} } } },
  model: "local/m",
}));
const env: Record<string, string> = {
  HOME: home,
  ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
  ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
  ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
};
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

const registry = await startProcessProviderRegistryRuntime(env, { standalone: { legacyCliUserConfigFilePath: userFile } });
console.log("DEFAULT SELECTION", JSON.stringify(registry.configuredDefaultModelSelection));
const service = registry.runtime.registryService as Record<string, Function>;
for (const name of ["getModel", "resolveModel", "findModel"]) {
  if (typeof service[name] === "function") {
    try {
      const model = await service[name].call(service, { providerId: "local", modelId: "m" });
      const config = (model as { config?: { optionSpecs?: unknown; properties?: { contextWindow?: unknown } } })?.config ?? model;
      console.log(`MODEL via ${name}`, JSON.stringify({
        maxOutputTokens: (config as any)?.optionSpecs?.maxOutputTokens,
        contextWindow: (config as any)?.properties?.contextWindow,
      }));
    } catch (error) {
      console.log(`MODEL via ${name} failed`, String(error).slice(0, 200));
    }
  }
}
const app = await createZCodeApp({
  modelSelectionMode: "cli-default",
  env,
  providerRegistry: registry.runtime.registryService,
  configuredDefaultModelSelection: registry.configuredDefaultModelSelection,
  eventStore: createInMemorySessionEventStore(),
  permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
  runtimeConfig: { workingDirectory: `${dir}/project`, titleGeneration: { enabled: true } },
  sessionId: createSessionId("main-limit-probe"),
  skipUserConfig: true,
} as never);
await (app as any).submitPrompt("Say hi.", { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) });
await new Promise((r) => setTimeout(r, 1500));
for (const [index, body] of bodies.entries()) {
  const isTitle = JSON.stringify(body.messages ?? "").includes("title-generation task");
  const fields = Object.entries(body)
    .filter(([key]) => key !== "messages" && key !== "tools")
    .map(([key, value]) => `${key}=${JSON.stringify(value)}`)
    .sort();
  console.log(`REQUEST ${index + 1} ${isTitle ? "TITLE" : "MAIN"} ${fields.join(" ")}`);
}
await (app as any).close?.();
registry.dispose?.();
server.stop(true);
process.exit(0);
