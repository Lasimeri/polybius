// workflow/expert/failures.ts.
// Run: HOME=$PWD/lanes/t19/scratch/home ./x js lanes/t19/failures_probe.ts
// Rows:
//   ["activity", name, activity]
//   ["failure", case, errorSpec, activityName|null, workflowFailureFromError(error, `msg ${case}`, activity)]
//   ["actions", case, failure, workflowRecoveryActions(failure)]
//   ["latest", case, keysOverBase, latestWorkflowActivity(snapshot) ?? null]
// An errorSpec describes the thrown value so that the Rust test can build the same value:
//   {"core": type, "message", "retryable"?, "context"?, "cause"?}  createCoreError(...)
//   {"name", "message", "code"?, "context"?, "cause"?}             an Error with those properties
//   {"cancelled": reason}                                          an AbortError
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const failures = await import(`${C}/core/src/workflow/expert/failures.ts`);
const def = await import(`${C}/core/src/workflow/definition.ts`);
const prompts = await import(`${C}/core/src/workflow/expert/prompts.ts`);
const { createCoreError, WorkflowRunSnapshotSchema } = await import(`${C}/contracts/src/index.ts`);
const ascii = (text: string) =>
  text.replace(/[\u0080-\uffff]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const row = (...values: unknown[]) => console.log(ascii(JSON.stringify(values)));

type Spec = Record<string, any>;
const build = (spec: Spec): unknown => {
  const cause = spec.cause ? (build(spec.cause) as Error) : undefined;
  if (spec.cancelled !== undefined) {
    const error = new Error(spec.cancelled);
    error.name = "AbortError";
    return error;
  }
  if (spec.core) {
    return createCoreError(spec.core, spec.message, {
      cause,
      context: spec.context,
      retryable: spec.retryable,
    });
  }
  const error = new Error(spec.message) as Error & Record<string, unknown>;
  error.name = spec.name;
  if (spec.code !== undefined) error.code = spec.code;
  if (spec.context !== undefined) error.context = spec.context;
  if (cause !== undefined) error.cause = cause;
  return error;
};

const activity = {
  activityId: "act-9", kind: "agent_session", phase: "exec", startedAt: "t", status: "failed",
  nodeId: "node-3", sessionId: "s-9", traceId: "tr-9", turnId: "u-9",
};
const bare = { activityId: "", kind: "agent_session", phase: "exec", startedAt: "t", status: "failed" };
const specs: [string, Spec][] = [
  ["plain", { name: "Error", message: "boom" }],
  ["core-context", { core: "model_context_exceeded", message: "too long" }],
  ["core-rate", { core: "model_rate_limited", message: "slow down", retryable: true }],
  ["core-timeout", { core: "model_timeout", message: "late" }],
  ["core-perm-denied", { core: "permission_denied", message: "no" }],
  ["core-perm-timeout", { core: "permission_timeout", message: "no answer" }],
  ["core-tool-failed", { core: "tool_execution_failed", message: "tool broke" }],
  ["core-tool-timeout", { core: "tool_timeout", message: "tool late" }],
  ["core-tool-max", { core: "tool_max_calls", message: "too many" }],
  ["core-config", { core: "configuration_error", message: "bad config" }],
  ["core-cancelled", { core: "turn_cancelled", message: "stopped" }],
  ["core-other", { core: "session_not_found", message: "where" }],
  ["core-other-ctx-reason", { core: "session_not_found", message: "where", context: { reason: "network down" } }],
  ["core-other-ctx-retry", { core: "unknown_error", message: "x", context: { retryable: true } }],
  ["code-rate", { name: "Error", message: "m", code: "RATE_LIMIT" }],
  ["code-timeout", { name: "Error", message: "m", code: "ETIMEDOUT_timeout" }],
  ["code-context", { name: "Error", message: "m", code: "context_length" }],
  ["code-auth", { name: "Error", message: "m", code: "AUTH_FAILED" }],
  ["code-not-configured", { name: "Error", message: "m", code: "provider_not_configured" }],
  ["code-permission", { name: "Error", message: "m", code: "permission" }],
  ["code-tool", { name: "Error", message: "m", code: "toolbox" }],
  ["code-network", { name: "Error", message: "m", code: "NETWORK" }],
  ["code-proxy", { name: "Error", message: "m", code: "proxy_error" }],
  ["code-tls", { name: "Error", message: "m", code: "TLS" }],
  ["code-provider", { name: "Error", message: "m", code: "PROVIDER_ERROR" }],
  ["code-model-request", { name: "Error", message: "m", code: "model_request_failed" }],
  ["code-empty", { name: "Error", message: "m", code: "" }],
  ["code-other", { name: "TypeError", message: "m", code: "EWHAT" }],
  ["ctx-reason", { name: "Error", message: "m", context: { reason: "rate cap" } }],
  ["ctx-retry-false", { name: "Error", message: "m", code: "X", context: { retryable: false } }],
  ["ctx-retry-true", { name: "Error", message: "m", context: { retryable: true } }],
  ["ctx-retry-string", { name: "Error", message: "m", context: { retryable: "no" } }],
  ["cause-core", { name: "Error", message: "outer", cause: { core: "model_rate_limited", message: "inner" } }],
  ["cause-code", { name: "Error", message: "outer", cause: { name: "Error", message: "inner", code: "proxy" } }],
  ["core-cause-core", { core: "unknown_error", message: "outer", cause: { core: "tool_timeout", message: "inner" } }],
  ["core-cause-plain", { core: "unknown_error", message: "outer", cause: { name: "Error", message: "inner", code: "NETWORK" } }],
  ["auth-retry", { name: "Error", message: "m", code: "auth", context: { retryable: true } }],
  ["cancelled", { cancelled: "aborted" }],
  ["deep", { name: "E", message: "1", cause: { name: "E", message: "2", cause: { name: "E", message: "3", cause: { name: "E", message: "4", cause: { name: "E", message: "5", cause: { name: "E", message: "6", cause: { name: "E", message: "7", cause: { name: "E", message: "8", cause: { name: "E", message: "9", code: "rate" } } } } } } } } }],
  ["depth8", { name: "E", message: "1", cause: { name: "E", message: "2", cause: { name: "E", message: "3", cause: { name: "E", message: "4", cause: { name: "E", message: "5", cause: { name: "E", message: "6", cause: { name: "E", message: "7", cause: { name: "E", message: "8", code: "rate" } } } } } } } }],
];
row("activity", "full", activity);
row("activity", "bare", bare);
const withActivity = new Set(["plain", "core-rate", "cancelled"]);
for (const [name, spec] of specs) {
  for (const [suffix, act] of [["", null], ["full", activity], ["bare", bare]] as const) {
    if (suffix !== "" && !withActivity.has(name)) continue;
    const failure = failures.workflowFailureFromError(build(spec), `msg ${name}`, act ?? undefined);
    row("failure", name, spec, suffix || null, failure);
    if (suffix !== "" && name !== "core-rate") {
      row("actions", `${name}+${suffix}`, failure, failures.workflowRecoveryActions(failure));
    }
  }
}
row("actions", "unscoped", { kind: "unknown", message: "m", recoverable: true, retryable: true },
  failures.workflowRecoveryActions({ kind: "unknown", message: "m", recoverable: true, retryable: true }));

const definition = def.createExpertWorkflowDefinition();
const base = {
  activities: [], artifacts: [], createdAt: "t", cwd: "/w", graph: prompts.createPhaseGraph(definition),
  kind: "expert", phaseOrder: definition.phaseOrder,
  phases: definition.phaseOrder.map((phase: string) => ({ phase, status: "pending" })),
  runId: "run-1", schemaVersion: 1, status: "running", strategy: definition.strategy, task: "t", updatedAt: "t",
};
const act = (id: string, phase: string, status: string) =>
  ({ activityId: id, kind: "agent_session", phase, startedAt: "t", status });
const snapshots: [string, Record<string, unknown>][] = [
  ["empty", {}],
  ["none-match", { activities: [act("a1", "exec", "completed")] }],
  ["failed-first", { activities: [act("a1", "exec", "failed"), act("a2", "exec", "completed")] }],
  ["active-last", { activities: [act("a1", "exec", "failed"), act("a2", "plan", "active")] }],
  ["current-phase", { currentPhase: "clarify", activities: [act("a1", "clarify", "completed"), act("a2", "exec", "completed")] }],
  ["current-phase-later", { currentPhase: "exec", activities: [act("a1", "clarify", "failed"), act("a2", "exec", "completed")] }],
];
// A "latest" row carries the keys it sets over the base. latestWorkflowActivity reads only
// `activities` and `currentPhase`, so the Rust test sets these keys over the "empty" snapshot
// of prompts_probe.out (same schema, other task and cwd).
for (const [name, extra] of snapshots) {
  const snapshot = WorkflowRunSnapshotSchema.parse({ ...base, ...extra });
  row("latest", name, extra, failures.latestWorkflowActivity(snapshot) ?? null);
}
