// Lane t23 run 4: the three key orders that run 3 read and did not probe, from the ORIGINAL's own
// functions. One JSON array per line, noise masked:
//   ["rules", site, updates]          permission updates from every site that builds a rule
//   ["failure", case, event]          model_request_failed with providerRequestId and with usage
//   ["observation", case, event]      model_request_observation, from a completed and a failed event
// Run: ./x js --preload ./lanes/t3/sea_stub.ts lanes/t23/wire_orders_probe.ts
import { writeFileSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const { TestAiSdkModelAdapter, TestProviderConfigFixture } = await import(`${P}/adapters/tests/test-provider-config.ts`);
const { executeAdapterGenerateText, executeAdapterStreamText } = await import(`${P}/adapters/tests/test-adapter-model.ts`);
const { publishModelStatus } = await import(`${P}/adapters/src/model/runner-status.ts`);
const { createBashPermissionRulePolicy } = await import(`${P}/core/src/tool/handlers/bash-command-permission-policy.ts`);
const { buildDefaultPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-suggestions.ts`);
const { applyPermissionUpdates } = await import(`${P}/core/src/tool/executor/permission-rules.ts`);
const { buildSessionPermissionUpdates } = await import(`${P}/bootstrap/src/permission-options.ts`);
const LOG: string[] = [];
const say = (row: unknown) => LOG.push(JSON.stringify(row)
  .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>")
  .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>")
  .replace(/"(durationMs|elapsedMs|streamMaxIdleMs|timeToFirst[A-Za-z]+Ms)":\d+(\.\d+)?/g, "\"$1\":1"));

for (const command of ["git push origin main", "npm run lint && git commit -m x", "echo $(date) > a.txt", "ls"])
  say(["rules", `bash: ${command}`, createBashPermissionRulePolicy(command).suggestedPermissionUpdates]);
for (const [tool, input] of [["Write", { file_path: "/w/a.txt" }], ["Bash", { command: "git push" }], ["Bash", {}], ["WebFetch", { url: "https://a.test" }]] as const)
  say(["rules", `default: ${tool} ${JSON.stringify(input)}`, buildDefaultPermissionUpdates(tool, input)]);
say(["rules", "session", buildSessionPermissionUpdates("CreateWorkflow")]);
say(["rules", "applied", applyPermissionUpdates({ version: 1, allow: [{ toolName: "Bash", ruleContent: "ls" }] }, createBashPermissionRulePolicy("git push origin main").suggestedPermissionUpdates)]);

const events: Record<string, unknown>[] = [];
const run = async (name: string, mode: "stream" | "generate", response: () => Response) => {
  globalThis.fetch = (async () => response()) as never;
  const registry = new TestProviderConfigFixture({ env: {}, providers: { fixture: { kind: "openai-compatible", apiKey: "fake-key", baseURL: "https://provider.example.test/v1", headers: {} } } });
  const adapter = new TestAiSdkModelAdapter({ registry, env: {}, retry: { baseDelayMs: 1, maxDelayMs: 1, jitter: false, maxAttempts: 1 } });
  const request = {
    providerId: "fixture", modelId: "m", modelRequestSessionType: "main", messages: [{ role: "user", content: "hi" }],
    metadata: { querySource: "main_turn", sessionId: "sess_1", requestId: "req_1", turnId: "turn_1" },
    statusSink: { publish: (event: Record<string, unknown>) => {
      if (event.type === "model_request_failed") say(["failure", `${mode} ${name}`, event]);
      if (event.type === "model_request_failed" || event.type === "model_request_completed") events.push(event);
    } },
  } as never;
  try {
    if (mode === "stream") { for await (const _ of executeAdapterStreamText(adapter, request)); }
    else await executeAdapterGenerateText(adapter, request);
  } catch { /* the status events are the subject */ }
};
const json = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
const chunk = (delta: unknown, finish: string | null) => `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`;
const usage = { prompt_tokens: 10, completion_tokens: 0, total_tokens: 10 };
const sse = (finish: string, content: string) => () => new Response(chunk({ role: "assistant", content }, null) + chunk({}, finish) + `data: ${JSON.stringify({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage })}\n\ndata: [DONE]\n\n`, { headers: { "content-type": "text/event-stream" } });
const completion = (finish: string, content: string) => () => json({ id: "c", object: "chat.completion", created: 1, model: "m", choices: [{ index: 0, message: { role: "assistant", content }, finish_reason: finish }], usage });
for (const mode of ["stream", "generate"] as const) {
  await run("request id", mode, () => json({ request_id: "prov_1", error: { message: "scripted", type: "t", code: "c" } }, 400));
  for (const finish of ["model_context_window_exceeded", "sensitive", "length", "stop"])
    await run(`finish ${finish}`, mode, mode === "stream" ? sse(finish, "") : completion(finish, ""));
  await run("success", mode, mode === "stream" ? sse("stop", "Hi") : completion("stop", "Hi"));
}
const seen = new Set<string>();
for (const event of events) {
  const key = `${event.type} ${Object.keys(event).join()}`;
  if (seen.has(key)) continue;
  seen.add(key);
  await publishModelStatus(event, {
    requestObservations: { take: () => [{ kind: "request_signature", signed: true, count: 2 }] },
    statusSink: { publish: (sent: Record<string, unknown>) => { if (sent.type === "model_request_observation") say(["observation", event.type, sent]); } },
  });
}
writeFileSync(`${process.cwd()}/lanes/t23/wire_orders_probe.out`, LOG.join("\n") + "\n");
console.log(`${LOG.length} rows written`);
process.exit(0);
