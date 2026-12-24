// Lane t23 run 33, part C3b: the 8 methods of `WorkspaceHookReviewTelemetry` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-telemetry.ts, called on its compiled class with an admission and
// a logger that this probe plays.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/hook_review_telemetry_probe.mjs [case]
// With the name of a case it prints fields of that row and writes nothing. Taken once under real node, the
// runtime of the original. No row holds an error text of the engine.
// One JSON object per case:
//   { case, node, logger, calls, snapshotCalls, lines }
//   logger:        whether the telemetry has one.
//   calls:         [{ method, args }]; a null among the arguments is `undefined` for the original.
//   snapshotCalls: how often the admission was asked for its snapshot. Its n-th answer has the workspace
//                  identity "local:/w<n>", so a line shows which answer it holds.
//   lines:         [{ level, message, context }], what the logger was told.
// ASCII. The probe deletes nothing.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const OUT = fileURLToPath(new URL("./hook_review_telemetry_probe.out", import.meta.url));
const only = process.argv[2];
if (process.versions.bun) throw new Error("this probe asks node");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { WorkspaceHookReviewTelemetry } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-telemetry.js`);

const digest = "0123456789abcdef".repeat(4);
const item = (index, configuredEnabled) => ({
  reviewItemId: `item-${index}`, event: "SessionStart", type: "command", displayName: `echo ${index}`, displayCommand: `echo ${index}`,
  sourcePath: "conf/hooks.json", resolvedTimeoutMs: 60000, resolvedMaxOutputBytes: 32768, executionMode: "foreground",
  configuredEnabled, editable: true, trustState: "pending_trust",
});
const request = (items, generation = 3) => ({
  kind: "workspaceHookReview", reviewFlowId: "flow-1", generation, interactionId: "interaction-1", sessionId: "session-1", taskId: "task-1",
  runId: "run-1", workspaceIdentity: "local:/of-the-request", workspaceLabel: "w", bundleDigest: digest, createdAt: 1000, deadlineAt: 601000,
  sourceFiles: [], summary: { eventCount: 1, hookCount: items.length, pendingCount: 0 }, items, warningCode: "workspace_hooks_execute_code",
});
const target = (generation = 4) => ({
  sessionId: "session-1", taskId: "task-1", runId: "run-1", workspaceIdentity: "local:/of-the-target", bundleDigest: digest,
  reviewFlowId: "flow-1", generation, interactionId: "interaction-1",
});
const decision = { action: "trust_selected", reviewItemIds: ["item-0"] };
const two = request([item(0, true), item(1, false), item(2, true)]);
const one = (method, ...args) => ({ calls: [{ method, args }] });
const REASONS = [
  "review_superseded", "snapshot_mismatch", "trust_store_corrupt", "interaction_timeout", "config_rebuild_failed", "config_write_failed",
  "config_unreadable", "blocked_by_policy",
].map((name) => `workspace_hooks_${name}`);
const cases = {
  "created": one("requestCreated", two),
  "created-without-items": one("requestCreated", request([])),
  "created-with-the-largest-generation": one("requestCreated", request([item(0, false)], Number.MAX_SAFE_INTEGER)),
  "timeout": one("timeout", two),
  "superseded": one("superseded", two),
  ...Object.fromEntries(REASONS.map((reason) => [`rejected-${reason}`, one("responseRejected", target(), reason)])),
  "accepted-without-counts": one("decisionAccepted", target(), decision, null),
  "accepted-with-empty-counts": one("decisionAccepted", target(), decision, {}),
  "accepted-with-granted-alone": one("decisionAccepted", target(), decision, { grantedRecordCount: 2 }),
  "accepted-with-enabled-alone": one("decisionAccepted", target(), decision, { requestEnabledCount: 3 }),
  "accepted-with-counts-of-0": one("decisionAccepted", target(), decision, { grantedRecordCount: 0, requestEnabledCount: 0 }),
  "revoked": one("revoked", digest, 2),
  "revoked-none": one("revoked", digest, 0),
  "revoked-without-a-digest": one("revoked", "", 1),
  "store-failure": one("trustStoreFailure", digest, "Unknown Workspace Hook review item: item-9"),
  "store-failure-without-a-text": one("trustStoreFailure", digest, null),
  "store-failure-with-an-empty-text": one("trustStoreFailure", digest, ""),
  "store-failure-with-a-long-text": one("trustStoreFailure", digest, "0123456789".repeat(31)),
  ...Object.fromEntries(REASONS.map((reason) => [`toggle-${reason}`, one("toggleFailure", digest, reason, "it failed")])),
  "toggle-without-a-text": one("toggleFailure", digest, "workspace_hooks_config_write_failed", null),
  "toggle-with-an-empty-text": one("toggleFailure", digest, "workspace_hooks_config_write_failed", ""),
  "the-snapshot-is-asked-anew": { calls: [...one("timeout", two).calls, ...one("superseded", two).calls, ...one("revoked", digest, 1).calls] },
  "without-a-logger": { logger: false, calls: [...one("requestCreated", two).calls, ...one("revoked", digest, 1).calls] },
};

const LOG = [];
for (const [name, { logger = true, calls }] of Object.entries(cases)) {
  if (only && name !== only) continue;
  let snapshotCalls = 0;
  const admission = {
    getCurrentSnapshot: () => {
      snapshotCalls += 1;
      return { workspaceIdentity: `local:/w${snapshotCalls}` };
    },
  };
  const lines = [];
  const played = Object.fromEntries(
    ["debug", "info", "warn", "error"].map((level) => [level, (message, context) => lines.push({ level, message, context })]),
  );
  const telemetry = new WorkspaceHookReviewTelemetry(admission, logger ? played : undefined);
  for (const { method, args } of calls) telemetry[method](...args.map((arg) => (arg === null ? undefined : arg)));
  LOG.push(JSON.stringify({ case: name, node: process.version, logger, calls, snapshotCalls, lines }));
}
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (only) {
  const { snapshotCalls, lines } = JSON.parse(LOG[0]);
  console.log(JSON.stringify({ snapshotCalls, lines }));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
