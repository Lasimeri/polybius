// Lane t18 run 16, item 3b: what the original stores of a prompt whose turn ends before its first
// request. The original has no context guard (full_context_probe.ts FULL-OFF); its two endings
// before a request are:
//  HOOK      a UserPromptSubmit hook that prevents the continuation (core/src/hooks)
//  CREATION  the model of the turn cannot be created (the assembled application)
// Per case one answered turn first, then the prompt that is refused, then an answered one.
// Recorded after each turn: the session store's messages (role, text, finish, error) and the
// event types the turn added; at the end what the last request carried.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/refused_prompt_probe.ts
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createTestAgentRuntime } = await import(`${R}/core/tests/test-agent-runtime.ts`);
const { createTestSessionEventStore } = await import(`${R}/core/tests/test-event-store.ts`);
const { createTestModelFactory } = await import(`${R}/core/tests/test-runtime-model.ts`);
const { createInMemoryHookRunner } = await import(`${R}/core/src/hooks/index.ts`);
const { createSqliteSessionStore, createInMemorySessionEventStore } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/storage/index.ts`);
const { createZCodeApp } = await import(`${R}/bootstrap/src/app/create-app.ts`);
const { createTestProviderRegistry } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createModel } = await import(`${R}/bootstrap/node_modules/@zcode/adapters/src/model/index.ts`);
const c = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
type Any = any;
const lines: string[] = [];
const out = (label: string, value: Any) => lines.push(`${label}\t${JSON.stringify(value)}`);
const dir = `${scratch}refused-prompt`;
mkdirSync(dir, { recursive: true });
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
let lastRequest: Any[] = [];
let requests = 0;
const generateText = async (request: Any) => {
  requests++;
  lastRequest = request.messages;
  return { finishReason: "stop", text: `Answer ${requests}.`, usage, content: [{ type: "text", text: `Answer ${requests}.` }] };
};
const stored = async (store: Any, sessionID: Any) =>
  (await store.messages({ sessionID }).catch((error: Error) => [{ info: { role: String(error) }, parts: [] }])).map((m: Any) => ({
    role: m.info.role, finish: m.info.finish, error: m.info.error, source: m.info.metadata?.source,
    parts: m.parts.map((p: Any) => (p.type === "text" ? p.text.slice(0, 80) : p.type)),
  }));
const carried = () => lastRequest.filter((m) => m.role !== "system").map((m) => `${m.role}: ${c.modelMessageContentToText(m.content).slice(0, 40)}`);

{ // HOOK
  requests = 0;
  const sessionId = c.createSessionId(`refused-hook-${Date.now()}`);
  const store = await createSqliteSessionStore({ dbPath: ":memory:" });
  const eventStore = createTestSessionEventStore();
  const hookRunner = createInMemoryHookRunner({});
  hookRunner.register({
    event: c.HookEventName.UserPromptSubmit,
    callback: async (input: Any) => (input.prompt.includes("REFUSED") ? { continue: false, stopReason: "The hook stops it." } : {}),
  });
  const runtime = createTestAgentRuntime(sessionId, { workingDirectory: dir }, {
    eventStore, hookRunner, sessionStore: store, modelFactory: createTestModelFactory({ generateText } as never),
  } as never);
  let seen = 0;
  for (const prompt of ["First.", "REFUSED prompt.", "Third."]) {
    const result = await runtime.executeTurn(prompt).catch((error: Error) => ({ thrown: String(error) }));
    const events = await eventStore.getEvents(sessionId);
    out(`HOOK ${prompt} result`, (result as Any).thrown ?? (result as Any).response);
    out(`HOOK ${prompt} events`, events.slice(seen).map((e: Any) => e.type));
    seen = events.length;
    out(`HOOK ${prompt} stored`, await stored(store, sessionId));
  }
  out("HOOK last request", carried());
}
{ // CREATION
  requests = 0;
  const sessionId = c.createSessionId(`refused-creation-${Date.now()}`);
  const store = await createSqliteSessionStore({ dbPath: ":memory:" });
  const eventStore = createInMemorySessionEventStore();
  let broken = false;
  const selection = { providerId: "zai", modelId: "glm-4.6", options: { reasoningLevel: "low" } };
  const app = await createZCodeApp({
    skipUserConfig: true, env: {}, sessionId, sessionStore: store, eventStore,
    providerRegistry: createTestProviderRegistry(),
    permissionBroker: { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) },
    runtimeConfig: { workingDirectory: dir, titleGeneration: { enabled: false }, modelSelection: selection },
    modelAdapter: {
      addStatusSink: () => {}, setModelIoFullRetentionEnabled: () => {},
      createModel: (input: Any) => {
        if (broken) throw new Error("The model cannot be created.");
        return createModel({
          providerId: input.providerId, modelId: input.modelId, displayName: input.displayName,
          properties: input.modelConfig.properties, optionSpecs: input.modelConfig.optionSpecs, options: input.options,
          executor: { generateText, streamText: async function* () { throw new Error("unused"); } },
        });
      },
    },
  } as never);
  let seen = 0;
  for (const prompt of ["First.", "REFUSED prompt.", "Third."]) {
    broken = prompt.includes("REFUSED");
    const result = await app.submitPrompt(prompt as never, {} as never).catch((error: Error) => ({ thrown: String(error) }));
    const events = await eventStore.getEvents(sessionId);
    out(`CREATION ${prompt} result`, (result as Any).thrown ?? (result as Any).response);
    out(`CREATION ${prompt} events`, events.slice(seen).map((e: Any) => e.type));
    seen = events.length;
    out(`CREATION ${prompt} stored`, await stored(store, sessionId));
  }
  out("CREATION last request", carried());
  await (app as Any).close?.();
}
writeFileSync(`${process.cwd()}/lanes/t18/refused_prompt_probe.out`, `${lines.join("\n")}\n`);
console.log(`refused_prompt_probe: ${lines.length} lines`);
process.exit(0);
