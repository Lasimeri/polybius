// Lane t18 run 17 item 3: the model line of the original for an endpoint that is only a base
// address and a model (the screen's `--base-url URL --model m`). The original has no such option;
// an endpoint becomes a provider of the personal provider file. Cases:
//   NAMED     the file holds the endpoint under the id the screen registers it with, `polybius`
//   PATH-B-10 the same under `personal:polybius` (path B's id until run 10)
//   UNNAMED   the file is empty and the original's own configuration service creates the provider
//             (createPersonalProvider without a template, then addPersonalModel): the id is its own
// Real registry, real application object, a scripted server on 127.0.0.1.
// Record: lanes/t18/endpoint_model_line_probe.out, one JSON object per case.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/endpoint_model_line_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const top = `${process.cwd().replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/endpoint-model-line`;
type Any = any;
const bodies: Any[] = [];
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  async fetch(req) {
    if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
    const body = (await req.json()) as Any;
    bodies.push(body);
    return Response.json({ id: "c", object: "chat.completion", created: 1, model: body.model, choices: [{ index: 0, message: { role: "assistant", content: "Answer." }, finish_reason: "stop" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } });
  },
});
const base = `http://127.0.0.1:${server.port}/v1`;
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { createApiKeyProviderConfig } = await import(`${R}/bootstrap/tests/provider-config-fixtures.ts`);
const { ApiKeyAccessConfig, ModelConfig, ProviderConfig } = await import(`${R}/bootstrap/node_modules/@zcode/provider/src/index.ts`);
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const within = async <T>(what: string, work: Promise<T>): Promise<T> =>
  Promise.race([work, new Promise<never>((_, no) => setTimeout(() => no(new Error(`${what}: no end in 15 s`)), 15000))]);
const LOG: string[] = [];
for (const kase of ["NAMED", "PATH-B-10", "UNNAMED"]) {
  const dir = `${top}/${kase}`;
  for (const d of [`${dir}/project`, `${dir}/home`]) mkdirSync(d, { recursive: true });
  let providerId = kase === "NAMED" ? "polybius" : "personal:polybius";
  const rules = kase === "UNNAMED" ? [] : [{ providerId, config: {
    group: "standard-personal", access: { type: "api-key", apiKey: "k-test" },
    api: { type: "openai-chat-completions", baseUrl: base }, personalModelIds: ["m"], modelOrder: ["m"],
  } }];
  writeFileSync(`${dir}/personal.json`, JSON.stringify({ schemaVersion: 1, config: {
    providerConfigRules: { providerRules: rules },
    modelConfigRules: { providerModelRules: [], manualProviderModelRules: [] },
  } }));
  const env: Record<string, string> = {
    HOME: `${dir}/home`, PATH: process.env.PATH ?? "", ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
    ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
    ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
    ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  };
  const before = bodies.length;
  const row: Any = { case: kase };
  let registry: Any;
  try {
    registry = await within("registry", startProcessProviderRegistryRuntime(env, { standalone: { legacyCliUserConfigFilePath: `${dir}/none.json` } } as never));
    if (kase === "UNNAMED") {
      const config = registry.runtime.configService;
      const api = (createApiKeyProviderConfig({ baseUrl: base, baseURL: base } as never) as Any).api;
      const made = await within("create", config.createPersonalProvider({ initialConfig: new ProviderConfig({
        access: new ApiKeyAccessConfig({ apiKey: "k-test" }), api: new api.constructor({ type: "openai-chat-completions", baseUrl: base }),
      }) }));
      providerId = (made as Any).providerId;
      await within("model", config.addPersonalModel(providerId, "m", new ModelConfig({})));
      await new Promise((r) => setTimeout(r, 300));
    }
    row.providerId = providerId;
    const app: Any = await within("app", createZCodeApp({
      modelSelectionMode: "cli-default", env,
      providerRegistry: registry.runtime.registryService,
      configuredDefaultModelSelection: { providerId, modelId: "m", options: { reasoningLevel: "disabled" } },
      eventStore: createInMemorySessionEventStore(),
      permissionBroker: allow,
      runtimeConfig: { workingDirectory: `${dir}/project` },
      sessionId: createSessionId(`endpoint-line-${kase}`),
      skipUserConfig: true,
    } as never));
    await within("prompt", app.submitPrompt("Say one.", allow));
    await app.close?.();
  } catch (error) {
    row.error = String(error).replaceAll(top, "SCRATCH").replaceAll(String(server.port), "<port>").slice(0, 300);
  }
  const body = bodies.slice(before).find((b) => Array.isArray(b.tools) && b.tools.length > 0);
  const text = (body?.messages ?? []).map((m: Any) => (typeof m.content === "string" ? m.content : "")).join("\n");
  row.line = /You are powered by [^\n]*/.exec(text)?.[0] ?? null;
  LOG.push(JSON.stringify(row));
  registry?.dispose?.();
}
server.stop(true);
writeFileSync(`${process.cwd()}/lanes/t18/endpoint_model_line_probe.out`, `${LOG.join("\n")}\n`);
console.log(`endpoint_model_line_probe: ${LOG.length} lines`);
process.exit(0);
