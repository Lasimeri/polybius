// Lane t18 run 17 item 2b: the output limit the original sends for each model of a configured
// provider, before and after a model switch. The user configuration is the one of the scenario
// `a_model_command_after_a_turn_on_both_paths`: provider `local` with m1 (context 32,768,
// output 4,096) and m2 (context 16,384, output 2,048), default local/m1. Real registry, real
// application object, a scripted server on 127.0.0.1.
// Record: lanes/t18/provider_output_limit_probe.out, one JSON object per main request: the model,
// the fields of the wire body whose name holds `max`, and the model line.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/provider_output_limit_probe.ts
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const ROOT = "/path/to/polybius-dev/ref/ZCodium-build";
const R = `${ROOT}/apps/zcode-cli/packages`;
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const dir = `${process.cwd().replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/provider-output-limit`;
for (const d of [`${dir}/project`, `${dir}/home`, `${dir}/user`]) mkdirSync(d, { recursive: true });
type Any = any;
const bodies: Any[] = [];
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  async fetch(req) {
    if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m1", object: "model" }, { id: "m2", object: "model" }] });
    const body = (await req.json()) as Any;
    bodies.push(body);
    return Response.json({ id: "c", object: "chat.completion", created: 1, model: body.model, choices: [{ index: 0, message: { role: "assistant", content: "Answer." }, finish_reason: "stop" }], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } });
  },
});
const { startProcessProviderRegistryRuntime } = await import(`${R}/bootstrap/src/app/process-provider-registry-runtime.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const env: Record<string, string> = {
  HOME: `${dir}/home`,
  PATH: process.env.PATH ?? "",
  ZCODE_CREDENTIAL_SECRET: "probe-placeholder",
  ZCODE_PERSONAL_PROVIDER_CONFIG_FILE: `${dir}/personal.json`,
  ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
  ZCODE_BUILTIN_PROVIDER_CONFIG_FILE: `${ROOT}/config/provider/zcode-builtin.json`,
};
const userFile = `${dir}/user/config.json`;
writeFileSync(userFile, JSON.stringify({
  provider: { local: { kind: "openai-compatible", options: { baseURL: `http://127.0.0.1:${server.port}/v1`, apiKey: "k-test" }, models: {
    m1: { limit: { context: 32768, output: 4096 } },
    m2: { limit: { context: 16384, output: 2048 } },
  } } },
  model: "local/m1",
}));
// The original imports the user file into the personal file once, with that run's port: a later
// run in the same directory sets its own.
if (existsSync(`${dir}/personal.json`)) {
  writeFileSync(`${dir}/personal.json`, readFileSync(`${dir}/personal.json`, "utf8").replace(/127\.0\.0\.1:\d+/g, `127.0.0.1:${server.port}`));
}
const registry: Any = await startProcessProviderRegistryRuntime(env, { standalone: { legacyCliUserConfigFilePath: userFile } } as never);
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const app: Any = await createZCodeApp({
  modelSelectionMode: "cli-default", env,
  providerRegistry: registry.runtime.registryService,
  configuredDefaultModelSelection: registry.configuredDefaultModelSelection,
  eventStore: createInMemorySessionEventStore(),
  permissionBroker: allow,
  runtimeConfig: { workingDirectory: `${dir}/project` },
  sessionId: createSessionId("provider-output-limit"),
  skipUserConfig: true,
} as never);
const LOG: string[] = [];
const notes: string[] = [];
const prompt = async (text: string) => {
  await Promise.race([
    app.submitPrompt(text, allow).catch((error: Error) => notes.push(String(error))),
    new Promise<void>((r) => setTimeout(() => { notes.push(`no end of ${text} in 15 s`); r(); }, 15000)),
  ]);
};
const select = async (modelId: string) => {
  // The level the interface names comes from its menu: the first one the registry accepts.
  const refused: string[] = [];
  for (const reasoningLevel of ["nothink", "none", "disabled", "off", "enabled", "low", "medium", "high", "max"]) {
    const error = await Promise.race([
      Promise.resolve().then(() => app.setModel({ providerId: "local", modelId, options: { reasoningLevel } })).then(() => null, (e: Error) => String(e)),
      new Promise<string>((r) => setTimeout(() => r(`no answer in 5 s at ${reasoningLevel}`), 5000)),
    ]);
    if (error === null) { notes.push(`setModel ${modelId} at ${reasoningLevel}`); return; }
    refused.push(error);
  }
  notes.push(`setModel ${modelId} refused: ${refused[0]}`);
};
await prompt("Say one.");
await select("m2");
await prompt("Say two.");
await select("m1");
await prompt("Say three.");
await new Promise((r) => setTimeout(r, 300));
await app.close?.();
for (const body of bodies.filter((b) => Array.isArray(b.tools) && b.tools.length > 0)) {
  const limits = Object.fromEntries(Object.entries(body).filter(([key]) => key.includes("max")));
  const text = body.messages.map((m: Any) => (typeof m.content === "string" ? m.content : "")).join("\n");
  LOG.push(JSON.stringify({ model: body.model, limits, line: /You are powered by [^\n]*/.exec(text)?.[0] ?? null }));
}
for (const note of notes) LOG.push(JSON.stringify({ note: note.replaceAll(dir, "SCRATCH").slice(0, 300) }));
registry.dispose?.();
server.stop(true);
writeFileSync(`${process.cwd()}/lanes/t18/provider_output_limit_probe.out`, `${LOG.join("\n")}\n`);
console.log(`provider_output_limit_probe: ${LOG.length} lines`);
process.exit(0);
