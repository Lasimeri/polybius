// Lane q3 probe: prints what @zcode/contracts (zod 3) computes for values the Rust tests of
// zc-contracts pin. Run with `./x js lanes/q3/probe_contracts.ts` from the repository root.
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/contracts/src";
const trust = await import(`${C}/hooks/workspace-hook-trust.ts`);
const reducer = await import(`${C}/events/event-reducer.ts`);

const DIGEST = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

function issues(schema: any, value: unknown): string {
  const result = schema.safeParse(value);
  if (result.success) return "ok";
  return JSON.stringify(result.error.issues.map((i: any) => [i.path.join("."), i.message]));
}

function effective(trustState: string, admission: string, runnable: boolean, configured: boolean) {
  return {
    reviewItemId: "r", sourceRootEnabled: true, declarationEnabled: true,
    runtimeHooksEnabled: true, configuredEnabled: configured, editable: true,
    trustState, admissionClass: admission, effectiveRunnable: runnable, sourcePaths: ["a"],
  };
}

console.log("effective ok:", issues(trust.workspaceHookEffectiveStateSchema,
  effective("trusted_persistent", "admitted", true, true)));
console.log("effective bad:", issues(trust.workspaceHookEffectiveStateSchema,
  { ...effective("pending_trust", "admitted", true, false), reasonCode: "workspace_hooks_revoked" }));
console.log("flow bad:", issues(trust.workspaceHookReviewFlowStateSchema, {
  reviewFlowId: "f", generation: 1, interactionId: "i", sessionId: "s", workspaceIdentity: "w",
  bundleDigest: DIGEST, state: "superseded", createdAt: 10, deadlineAt: 5,
}));
const snapshot = {
  schemaVersion: 1, workspaceIdentity: "w", discoveredAt: "2026-11-25T12:00:00.000Z",
  sourceFiles: [{
    canonicalPath: "/w/zcode.json", baseDir: "/w", discoveryOrder: 0, configFileKind: "zcode.json",
    explicitProjectConfig: false, editable: true, hooksRoot: { timeoutMs: 5000 },
  }],
  hooks: [{
    reviewItemId: "r", event: "PreToolUse", matcherIndex: 0, hookIndex: 0, sourceFileIndex: 0,
    sourceRelativePath: "zcode.json", matcher: null, command: "echo", resolvedTimeoutMs: 5000,
    resolvedMaxOutputBytes: 1024, sourceRootEnabled: true, declarationEnabled: true,
    runtimeHooksEnabled: true, configuredEnabled: true, editable: true,
    declarationDigestAlgorithm: "sha256", hookDeclarationDigest: DIGEST, type: "command", shell: true,
  }],
  digestAlgorithm: "sha256", bundleDigest: DIGEST,
};
console.log("snapshot ok:", issues(trust.workspaceHookBundleSnapshotSchema, snapshot));
console.log("snapshot bad digest:", issues(trust.workspaceHookBundleSnapshotSchema,
  { ...snapshot, bundleDigest: "ABC" }));

// Reducer: the steer queue fixture of event_reducer.rs.
function event(type: string, ms: number, payload: unknown) {
  return { id: `e${ms}`, sessionId: "s1", turnId: "turn-1", type, timestamp: new Date(ms),
    traceId: "trace-1", sequenceNumber: ms, payload };
}
function intent(id: string) {
  return { sourceCommandId: "c", queueItemId: id, clientId: "cl", kind: "sendText",
    admissionSeq: 1, admittedAt: 1, requestedDelivery: "queue", admittedDelivery: "queue" };
}
function queued(id: string, ms: number, withIntent: boolean) {
  return event("turn_steer_queued", ms, { pendingInputId: id, input: id, inputPreview: id,
    inputSize: 1, targetTurnId: "turn-1", queueLength: 1, ...(withIntent ? { intent: intent(id) } : {}) });
}
let p = new reducer.EventReducer().reduce([
  queued("a", 1, true), queued("b", 2, false), queued("c", 3, true), queued("a", 4, true),
  event("turn_steer_reordered", 5, { orderedPendingInputIds: ["c", "a"], targetTurnId: "turn-1" }),
]);
console.log("steer ids:", JSON.stringify(p.pendingSteerInputs.map((i: any) =>
  [i.pendingInputId, i.queuedAt.getTime(), i.intent?.queuePosition ?? null])));
p = new reducer.EventReducer().apply(p, event("session_mode_changed", 6, {
  permissionGrant: { interactionId: "i", queueItemIds: ["a", "b"] }, mode: "build",
  previousMode: "plan", source: "command" }));
console.log("grant modes:", JSON.stringify(p.pendingSteerInputs.map((i: any) => i.intent?.mode ?? null)),
  "planEnabled:", p.planEnabled);
const v = new reducer.EventReducer().reduce([
  event("target_completion_verification", 1, { targetId: "t", status: "started",
    verificationId: "v1", anchorTurnId: "turn-9" }),
  event("target_completion_verification", 2, { targetId: "t", status: "cancelled",
    verificationId: "v2", goalIteration: 1 }),
]);
console.log("timeline:", JSON.stringify(v.targetCompletionVerificationTimeline),
  "verifications:", JSON.stringify(v.targetCompletionVerifications));
const m = new reducer.EventReducer().reduce([
  event("model_complete", 1, { content: "", stopReason: "stop", querySource: "main_turn",
    usage: { inputTokens: 100, outputTokens: 20, totalTokens: 120 } }),
  event("model_complete", 2, { content: "", stopReason: "tool_internal", usage: { inputTokens: 5 } }),
]);
console.log("contextUsed:", m.contextUsed);

// dynamic-workflow-run.port.ts: boundDynamicWorkflowRunEventPayload.
const dwf = await import(`${C}/interfaces/dynamic-workflow-run.port.ts`);
const cut = dwf.boundDynamicWorkflowRunEventPayload({ s: "a".repeat(2047) + "\u{1F600}tail" });
console.log("bound string:", cut.payload.s.length, cut.truncated);
const keyed: Record<string, unknown> = {};
for (let i = 0; i < 34; i++) keyed[`k${i}`] = i;
keyed["7"] = "index";
const keys = Object.keys(dwf.boundDynamicWorkflowRunEventPayload(keyed).payload);
console.log("bound keys:", keys.length, keys[0], keys[31]);
console.log("bound deep:", JSON.stringify(dwf.boundDynamicWorkflowRunEventPayload(
  { a: { b: { c: { d: { e: { f: { g: 1 } }, list: [[[1]]] } } } } })));
console.log("bound items:", dwf.boundDynamicWorkflowRunEventPayload(
  { items: Array.from({ length: 40 }, (_, i) => i) }).payload.items.length);
