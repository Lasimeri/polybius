// Lane t23 run 2: the ORIGINAL's event half of bootstrap/src/zcode-protocol/session-mapper.ts and
// bootstrap/src/permission-options.ts. One JSON array per line:
//   ["event", {type, payload, turnId}, mapped]        mapSessionEvent (every SessionEventType)
//   ["exposed", {type, payload}, boolean]             shouldExposeSessionEventToProtocol
//   ["delivery", null, mapped]                        mapSessionEvent with deliveryKind and seq
//   ["events", null, list]                            mapSessionEvents
//   ["options", source, list]                         buildProtocolPermissionOptions
//   ["denied", feedback, text] / ["session-updates", tool, list] / ["legacy-policy", policy, x]
// Run: ./x js lanes/t23/event_mapper_probe.ts  (writes lanes/t23/event_mapper_probe.out)
import { writeFileSync } from "node:fs";
const P = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const mapper = await import(`${P}/bootstrap/src/zcode-protocol/session-mapper.ts`);
const options = await import(`${P}/bootstrap/src/permission-options.ts`);
const { SessionEventType } = await import(`${P}/contracts/src/index.ts`);
const LOG: string[] = [];
const say = (kind: string, input: unknown, output: unknown) => LOG.push(JSON.stringify([kind, input ?? null, output ?? null]));
const AT = 1797928432658;
const event = (type: string, payload: unknown, turnId?: string) => ({ id: "evt_1", sessionId: "sess_1", type, timestamp: new Date(AT), traceId: "trace_1", sequenceNumber: 7, payload, ...(turnId ? { turnId } : {}) });
const map = (type: string, payload: unknown, turnId?: string) => say("event", { type, payload, turnId }, mapper.mapSessionEvent(event(type, payload, turnId)));
for (const type of Object.values(SessionEventType) as string[]) {
  map(type, { a: 1, kind: "own", decision: "allow", startedAt: "2026-12-22T00:00:00.000Z" }, "turn_1");
  say("exposed", { type, payload: { a: 1 } }, mapper.shouldExposeSessionEventToProtocol(event(type, { a: 1 })));
}
map("tool_call_started", { toolCallId: "c" });
map("tool_call_started", { startedAt: 5 });
map("tool_call_started", { startedAt: "  " });
map("model_request", { messages: [1, 2, 3], providerId: "p", modelId: "m", temperature: 0.5, maxTokens: 9, toolCount: 0, iteration: 2, secret: "x" });
map("model_request", { messageCount: 4, messages: [1], iteration: null });
map("model_request", { temperature: 1.0 });
map("model_request", null);
const network = SessionEventType.ModelNetworkStatus as string;
for (const payload of [
  { type: "model_request_started", attempt: 1, maxAttempts: 11 }, { type: "model_request_started", attempt: 3, maxAttempts: 11, providerId: "p" },
  { type: "model_request_failed", attempt: 2, maxAttempts: 11, retryDelayMs: 2000, statusCode: 500, message: "m" },
  { type: "model_request_retry_scheduled", attempt: 2, nextAttempt: 3, maxAttempts: 11, delayMs: 4000, retryDelayMs: 4000, statusCode: 500, reason: "server_error", _meta: { other: 1, zcode: { keep: true } } },
  { type: "model_request_completed", attempt: 2, maxAttempts: 11 },
  { type: "model_retry_scheduled", attempt: 2, maxAttempts: 11, retryDelayMs: 4000, delayMs: 4000, statusCode: 500, message: "m", _meta: { other: 1, zcode: { keep: true } } },
  { type: "model_retry_scheduled" },
  { type: "model_request_started", attempt: 2, streamRecovery: { attempt: 2, maxAttempts: 3, reason: "idle" } },
]) map(network, payload);
for (const type of ["StreamRecoveryStarted", "StreamRecoveryRetryStarted", "StreamRecoveryBlocked"])
  for (const payload of [{ attempt: 1, maxAttempts: 3 }, { attempt: 2, maxAttempts: 3, reason: "idle", _meta: { zcode: { k: 1 } } }]) map(SessionEventType[type], payload);
const permission = SessionEventType.PermissionRequested as string;
const update = [{ behavior: "allow", rules: [{ toolName: "Bash", ruleContent: "ls" }], type: "addRules" }];
for (const payload of [
  { toolName: "Bash", toolCallId: "c", input: { command: "ls" }, display: { x: 1 }, optionsPolicy: "session-always-allow" },
  { toolName: "Bash", input: { command: "ls" } }, { toolName: "Bash", input: "raw" }, { input: { url: " ", path: "/p" } },
  { toolName: "Bash", approvalMode: "user-once" }, { toolName: "Bash", suggestedPermissionUpdates: update }, { toolName: "Bash", suggestedPermissionUpdates: [] },
]) map(permission, payload);
map(SessionEventType.PermissionDenied, null);
for (const payload of [{ kind: "text_delta", delta: "a" }, { kind: "text_delta", delta: "" }, { kind: "reasoning_delta", delta: "r" }, { kind: "start" }, { kind: "tool_input_start" }, { kind: "tool_input_delta" }, { kind: "tool_input_end" }, { kind: "tool_call" }, null])
  say("exposed", { type: "model_streaming", payload }, mapper.shouldExposeSessionEventToProtocol(event("model_streaming", payload)));
say("delivery", null, mapper.mapSessionEvent(event("turn_complete", { response: "r" }, "turn_1"), "desktop-continuous", { seq: 99 }));
say("events", null, mapper.mapSessionEvents([event("turn_complete", {}), event("model_streaming", { kind: "start" }), event("session_ended", {})]));
for (const source of [
  { toolName: "Bash" }, { toolName: "Bash", input: { file_path: "/f", command: "" } }, { toolName: "T", optionsPolicy: "no-always-allow" }, { toolName: "T", optionsPolicy: "session-always-allow" },
  { toolName: "T", optionsPolicy: "session-always-allow", approvalMode: "user-once" }, { toolName: "T", suggestedPermissionUpdates: [{ behavior: "allow", rules: [{ toolName: "zcode:permission-capability:official_cua" }], type: "addRules" }] },
]) say("options", source, options.buildProtocolPermissionOptions(source as never));
for (const feedback of [undefined, "", "  ", " do x \n"]) say("denied", feedback, options.buildPermissionDeniedContent(feedback));
say("session-updates", "CreateWorkflow", options.buildSessionPermissionUpdates("CreateWorkflow"));
for (const policy of ["no-always-allow", "session-always-allow", "other", null, 3]) say("legacy-policy", policy, options.toLegacyPermissionOptionsPolicy(policy));
writeFileSync(`${process.cwd()}/lanes/t23/event_mapper_probe.out`, LOG.join("\n") + "\n");
console.log(LOG.length, "rows");
