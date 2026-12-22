// Lane t18 run 14, items 1b and 2f: the original's runtime at a full context, and the
// configuration seam of its automatic compaction (`runtimeConfig.compact`).
// Cases (window, `compact`, the usage the answers report, the number of earlier turns):
//  FULL-OFF      10,000, enabled false, 9,500 of 10,000 used: is the next prompt sent?
//  FULL-DEFAULT  10,000, no setting, 9,500 used
//  SEAM-BELOW    200,000, contextWindow 171,000 and bufferTokens 0, 149,990 used, 4 turns
//  SEAM-ABOVE    the same, 150,000 used
//  OFF-ABOVE     200,000, enabled false, 199,900 used, 4 turns
// Printed per case: the requests, what the last one carries, the compaction events, the result.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/full_context_probe.ts
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createApiKeyProviderConfig } = await import(`${R}/bootstrap/tests/provider-config-fixtures.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
const { ModelConfig, ModelOptionSpecsConfig, ModelPropertiesConfig, ProviderRegistry } = await import(
  `${R}/bootstrap/node_modules/@zcode/provider/src/index.ts`
);

const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) {
  throw new Error("HOME must be under lanes/t18/scratch");
}
const registry = (contextWindow: number) =>
  new ProviderRegistry([
    {
      providerId: "zai",
      config: createApiKeyProviderConfig({
        apiFormat: "anthropic-messages",
        apiKey: "k",
        baseURL: "https://zai.registry.test",
        models: ["glm-4.6"],
      }),
      models: [
        {
          modelId: "glm-4.6",
          config: new ModelConfig({
            enabled: true,
            visibility: "visible",
            properties: new ModelPropertiesConfig({
              requiresMfjsToolSchema: false,
              contextWindow,
              inputFormat: { supportsText: true, supportsImage: false, supportsVideo: false, supportsAudio: false, supportsPdf: false },
              outputFormat: { supportsText: true },
              supportsToolCall: true,
              supportsJsonSchemaOutput: false,
              supportsNativeWebSearch: false,
              supportsMidConversationSystem: false,
            }),
            optionSpecs: new ModelOptionSpecsConfig({
              reasoningLevel: { values: ["low", "medium", "high", "deep"], map: '{"output_config":{"effort":reasoningLevel}}' },
              maxOutputTokens: { max: 32000, map: '{"max_tokens":maxOutputTokens}' },
            }),
          }),
        },
      ],
    },
  ]);
const textOf = (m: { content: unknown }): string =>
  typeof m.content === "string"
    ? m.content
    : Array.isArray(m.content)
      ? (m.content as Array<Record<string, unknown>>).map((b) => (typeof b.text === "string" ? b.text : `[${String(b.type)}]`)).join(" | ")
      : JSON.stringify(m.content);

let sequence = 0;
const run = async (label: string, window: number, compact: unknown, used: number, turns: number) => {
  sequence += 1;
  const dir = `${scratch}full-context-${Date.now()}-${sequence}/project`;
  mkdirSync(dir, { recursive: true });
  const requests: string[] = [];
  const answerFor = (request: Record<string, unknown>) => {
    const messages = request.messages as Array<{ role: string; content: unknown }>;
    const all = messages.map(textOf).join("\n");
    const summary = /create a detailed summary/i.test(all.slice(-9000));
    const last = messages.at(-1)!;
    requests.push(`${summary ? "SUMMARY " : ""}${messages.length} messages, max ${JSON.stringify((request.options as never) ?? null)?.slice(0, 80)}, last ${last.role} ${JSON.stringify(textOf(last).slice(0, 70))}`);
    return {
      finishReason: "stop",
      text: summary ? "<summary>SUMMARY-MARK</summary>" : `Answer ${requests.length}.`,
      usage: { inputTokens: summary ? 50 : used - 3, outputTokens: 3, totalTokens: summary ? 53 : used },
    };
  };
  async function* streamText(request: Record<string, unknown>) {
    const answer = answerFor(request);
    yield { id: "t", type: "text_start" };
    yield { id: "t", text: answer.text, type: "text_delta" };
    yield { id: "t", type: "text_end" };
    yield { finishReason: "stop", type: "finish", usage: answer.usage };
  }
  const events: string[] = [];
  const app = (await createRegistryBackedTestApp({
    skipUserConfig: true,
    env: {},
    providerRegistry: registry(window),
    permissionBroker: { requestPermission: async () => ({ decision: "allow_once", resolvedAt: new Date() }) },
    modelExecutor: { generateText: async (request: Record<string, unknown>) => answerFor(request), streamText } as never,
    runtimeConfig: { workingDirectory: dir, modelStreaming: "on", ...(compact ? { compact } : {}) },
    sessionId: createSessionId(`full-${label.toLowerCase()}`),
    configuredDefaultModelSelection: { providerId: "zai", modelId: "glm-4.6", options: { reasoningLevel: "low" } },
  } as never)) as Record<string, (...args: never[]) => Promise<unknown>>;
  const onEvent = (event: Record<string, unknown>) => {
    if (/compact|error/i.test(String(event.type))) {
      const p = (event.payload ?? {}) as Record<string, unknown>;
      events.push(`${String(event.type)} ${JSON.stringify({ status: p.status, reason: p.reason, trigger: p.trigger, message: p.message })}`);
    }
  };
  const responses: string[] = [];
  for (let turn = 1; turn <= turns + 1; turn += 1) {
    try {
      const result = (await app.submitPrompt(`Question ${turn}.` as never, { onEvent } as never)) as Record<string, unknown>;
      responses.push(String(result.response));
    } catch (error) {
      responses.push(`THROWN ${String(error)}`);
    }
  }
  console.log(`== ${label}: ${requests.length} requests; responses ${JSON.stringify(responses)}`);
  for (const line of requests) console.log(`  request ${line}`);
  for (const line of events) console.log(`  event ${line}`);
};
await run("FULL-OFF", 10_000, { enabled: false }, 9_500, 1);
await run("FULL-DEFAULT", 10_000, undefined, 9_500, 1);
await run("SEAM-BELOW", 200_000, { contextWindow: 171_000, bufferTokens: 0 }, 149_990, 4);
await run("SEAM-ABOVE", 200_000, { contextWindow: 171_000, bufferTokens: 0 }, 150_000, 4);
await run("OFF-ABOVE", 200_000, { enabled: false }, 199_900, 4);
process.exit(0);
