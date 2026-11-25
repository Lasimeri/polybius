// Differential probe of packages/shared/src/task-realtime-core.ts for
// crates/zc-shared/src/task_realtime_core.rs (`./x js lanes/q2/realtime_probe.ts`).
import * as m from "/path/to/polybius-dev/ref/ZCodium-build/packages/shared/src/task-realtime-core.ts";

const base = {
  commandRequestId: "c",
  workspacePath: "/w",
  workspaceKey: "/w",
  taskId: "t",
  runId: "r",
};
const review = {
  ...base,
  type: "respond_workspace_hook_review",
  remoteSessionId: "rs",
  sessionId: "s",
  bundleDigest: "a".repeat(64),
  reviewFlowId: "f",
  generation: 1,
  interactionId: "i",
  decision: { action: "trust_selected", reviewItemIds: ["a"] },
};
const cases: [string, keyof typeof m, unknown][] = [
  ["request review without identity", "taskOwnerCommandRequestSchema", review],
  ["delivery review without identity", "taskOwnerCommandDeliverySchema", { ...review, requesterHostId: "h" }],
  ["request stop bad key", "taskOwnerCommandRequestSchema", { ...base, workspaceKey: "x", type: "stop_generation" }],
  ["lease target mismatch", "taskStreamMirrorTargetSchema", { workspacePath: "/w", workspaceKey: "/w", taskId: "t", runId: "r", traceId: "x" }],
  ["lease result false", "taskRunLeaseResultSchema", { leaseRequestId: "l", acquired: false, ownerHostId: "h", reason: "owned_by_other_host" }],
  ["lease result bad", "taskRunLeaseResultSchema", { leaseRequestId: "l", acquired: "yes", ownerHostId: "h" }],
  ["publish op user", "taskStreamMirrorPublishOpSchema", { kind: "user_message", messageId: " m ", content: "", timestamp: 1.5, attachments: [{ kind: "file", filename: "f", mimeType: "t", sizeBytes: 1 }] }],
  ["publish op event passthrough", "taskStreamMirrorPublishOpSchema", { kind: "stream_event", event: { type: "x", taskId: "t", traceId: "tr", extra: 1 } }],
  ["invalidated", "taskRealtimeEventSchema", { type: "task_snapshot_invalidated", eventId: "e", workspacePath: "/w", workspaceIdentity: " id ", workspaceKey: "id", traceId: "t", createdAt: 1, reason: "task_pinned", taskId: "t" }],
];
for (const [name, key, value] of cases) {
  const schema = m[key] as { safeParse(v: unknown): { success: boolean; data?: unknown; error?: { issues: unknown[] } } };
  const r = schema.safeParse(value);
  console.log(name, r.success, JSON.stringify(r.success ? r.data : r.error!.issues));
}
