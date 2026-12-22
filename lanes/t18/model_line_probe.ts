// Lane t18 run 11 item 3: the model line of the original's system message ("You are powered by
// the model named ...") for a provider the user configured. The real provider registry runtime
// of the CLI (startProcessProviderRegistryRuntime, standalone) fed by a legacy user file
// `~/.zcodium/cli/config.json` that declares provider `local` (the screen's configured provider,
// case CONFIGURED), and the same with no user file but the provider written into the personal
// provider file under the id `personal:polybius` (how path B registers the screen's plain
// endpoint, case PERSONAL-FILE); the real app (createZCodeApp) against a scripted server on
// 127.0.0.1. Printed: the default selection and every line of the first MAIN request's messages
// that names the model.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/model_line_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const home = process.env.HOME as string;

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
    return new Response(sse("Answer."), { headers: { "content-type": "text/event-stream" } });
  },
});
const base = `http://127.0.0.1:${server.port}/v1`;
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);

for (const kase of ["CONFIGURED", "PERSONAL-FILE"]) {
  const dir = `${scratch}model-line-${kase}-${Date.now()}`;
  mkdirSync(`${dir}/project/.git`, { recursive: true });
  const env: Record<string, string> = {
    HOME: home,
    ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
    ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
    ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  };
  let options: Record<string, unknown> = {};
  if (kase === "CONFIGURED") {
    const userFile = `${dir}/user/config.json`;
    mkdirSync(`${dir}/user`, { recursive: true });
    writeFileSync(userFile, JSON.stringify({
      provider: { local: { kind: "openai-compatible", options: { baseURL: base, apiKey: "k-test" }, models: { m: {} } } },
      model: "local/m",
    }));
    options = { standalone: { legacyCliUserConfigFilePath: userFile } };
  } else {
    writeFileSync(`${dir}/personal.json`, JSON.stringify({
      providerRules: [{ providerId: "personal:polybius", providerName: "polybius", config: { group: "standard-personal", access: { type: "api-key", apiKey: "k-test" }, api: { type: "openai-chat-completions", baseUrl: base }, personalModelIds: ["m"] } }],
    }));
    options = { standalone: {} };
  }
  let registry: any;
  try {
    registry = await startProcessProviderRegistryRuntime(env, options as never);
  } catch (error) {
    console.log(`${kase} registry failed`, String(error).slice(0, 300));
    continue;
  }
  const selection = registry.configuredDefaultModelSelection ?? (kase === "PERSONAL-FILE" ? { providerId: "personal:polybius", modelId: "m" } : undefined);
  console.log(`${kase} DEFAULT SELECTION`, JSON.stringify(registry.configuredDefaultModelSelection), "USED", JSON.stringify(selection));
  const before = bodies.length;
  try {
    const app = await createZCodeApp({
      modelSelectionMode: "cli-default",
      env,
      providerRegistry: registry.runtime.registryService,
      configuredDefaultModelSelection: selection,
      eventStore: createInMemorySessionEventStore(),
      permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
      runtimeConfig: { workingDirectory: `${dir}/project` },
      sessionId: createSessionId(`model-line-${kase}`),
      skipUserConfig: true,
    } as never);
    await (app as any).submitPrompt("Say hi.", { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) });
    await new Promise((r) => setTimeout(r, 500));
    await (app as any).close?.();
  } catch (error) {
    console.log(`${kase} app failed`, String(error).slice(0, 300));
  }
  const body = bodies[before];
  const text = JSON.stringify(body?.messages ?? []);
  const lines = text.split("\\n").filter((line) => line.includes("powered by the model"));
  console.log(`${kase} MODEL LINES ${JSON.stringify(lines)}`);
  registry.dispose?.();
}
server.stop(true);
process.exit(0);
