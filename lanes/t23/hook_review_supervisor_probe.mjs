// Lane t23 run 33, part C3b: `superviseWorkspaceHookReviewFlow` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-supervisor.ts, called from its compiled file with the original's
// own registry and telemetry, a host that this probe plays, and the timers of node:test for the clock.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/hook_review_supervisor_probe.mjs [case]
// With the name of a case it prints fields of that row and writes nothing. Taken once under real node, the
// runtime of the original. The one error text of a row is the played host's.
// One JSON object per case:
//   { case, node, requests, sessionId, hostFails, steps, events, end }
//   requests:  the generations. The registry opens the first one and the supervisor is started on it, when
//              the clock says 1000.
//   sessionId: what the supervisor is told.
//   steps:     what happens then, in order, each after the supervisor had its turn (`together`: before it):
//              { do: "supersede", from, to }, { do: "resolve", at }, { do: "fail", at, reason },
//              { do: "close", at }, { do: "tick", ms }.
//   events:    what is seen outside, in order: ["line", level, message, context] and ["emit", event].
//   end:       "ended", "waiting" (after the last step), or { fails: message }.
// ASCII. The probe deletes nothing.
import fs from "node:fs";
import { mock } from "node:test";
import { fileURLToPath } from "node:url";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const OUT = fileURLToPath(new URL("./hook_review_supervisor_probe.out", import.meta.url));
const only = process.argv[2];
if (process.versions.bun) throw new Error("this probe asks node");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { superviseWorkspaceHookReviewFlow } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-supervisor.js`);
const { WorkspaceHookReviewTelemetry } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-telemetry.js`);
const { toWorkspaceHookReviewTarget } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-request.js`);
const { WorkspaceHookReviewFlowRegistry } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-review-flow.js`);

const START = 1000;
const LIMIT = 600000;
const request = (generation, createdAt = START) => ({
  kind: "workspaceHookReview", reviewFlowId: "flow-1", generation, interactionId: `interaction-${generation}`, sessionId: "session-1",
  taskId: "task-1", runId: "run-1", workspaceIdentity: "local:/w", workspaceLabel: "w", bundleDigest: `${generation}`.repeat(64),
  createdAt, deadlineAt: createdAt + LIMIT, sourceFiles: [{ path: "/w/conf/hooks.json", displayPath: "conf/hooks.json", editable: true }],
  summary: { eventCount: 1, hookCount: 1, pendingCount: 1 },
  items: [{
    reviewItemId: "item-0", event: "SessionStart", type: "command", displayName: "echo 0", displayCommand: "echo 0", sourcePath: "conf/hooks.json",
    resolvedTimeoutMs: 60000, resolvedMaxOutputBytes: 32768, executionMode: "foreground", configuredEnabled: true, editable: true, trustState: "pending_trust",
  }],
  warningCode: "workspace_hooks_execute_code",
});
const next = (from, more = {}) => ({ do: "supersede", from, to: from + 1, ...more });
const fail = (at, reason) => ({ do: "fail", at, reason: `workspace_hooks_${reason}` });
const tick = (ms) => ({ do: "tick", ms });
const cases = {
  "nothing-happens": { requests: [request(1)], steps: [] },
  "one-ms-before-the-limit": { requests: [request(1)], steps: [tick(LIMIT - 1)] },
  "the-limit": { requests: [request(1)], steps: [tick(LIMIT)] },
  "the-limit-and-a-host-that-fails": { requests: [request(1)], hostFails: true, steps: [tick(LIMIT)] },
  "a-decision": { requests: [request(1)], steps: [{ do: "resolve", at: 0 }] },
  "a-decision-then-the-limit": { requests: [request(1)], steps: [{ do: "resolve", at: 0 }, tick(LIMIT)] },
  "closed-without-a-decision": { requests: [request(1)], steps: [{ do: "close", at: 0 }] },
  "failed-by-the-store": { requests: [request(1)], steps: [fail(0, "trust_store_corrupt")] },
  "failed-as-superseded-without-a-next-one": { requests: [request(1)], steps: [fail(0, "review_superseded")] },
  "failed-as-timed-out": { requests: [request(1)], steps: [fail(0, "interaction_timeout")] },
  "superseded": { requests: [request(1), request(2)], steps: [next(0)] },
  "superseded-then-the-limit": { requests: [request(1), request(2)], steps: [next(0), tick(LIMIT)] },
  "superseded-later-has-a-later-limit": { requests: [request(1), request(2, START + 5000)], steps: [tick(5000), next(0), tick(LIMIT - 5000)] },
  "superseded-later-then-its-limit": { requests: [request(1), request(2, START + 5000)], steps: [tick(5000), next(0), tick(LIMIT)] },
  "superseded-then-a-decision": { requests: [request(1), request(2)], steps: [next(0), { do: "resolve", at: 1 }] },
  "superseded-twice-then-the-limit": { requests: [request(1), request(2), request(3)], steps: [next(0), next(1), tick(LIMIT)] },
  "superseded-twice-at-once-then-the-limit": { requests: [request(1), request(2), request(3)], steps: [next(0, { together: true }), next(1), tick(LIMIT)] },
  "superseded-under-another-session": { requests: [request(1), request(2)], sessionId: "session-2", steps: [next(0), tick(LIMIT)] },
};

const turn = () => new Promise((resolve) => setImmediate(resolve));
const LOG = [];
for (const [name, { requests, sessionId = "session-1", hostFails = false, steps }] of Object.entries(cases)) {
  if (only && name !== only) continue;
  mock.timers.enable({ apis: ["setTimeout", "Date"], now: START });
  const events = [];
  const logger = Object.fromEntries(
    ["debug", "info", "warn", "error"].map((level) => [level, (message, context) => events.push(["line", level, message, context])]),
  );
  const host = {
    taskId: "task-1", runId: "run-1", workspaceLabel: "w",
    emit: async (event) => {
      events.push(["emit", event]);
      if (hostFails) throw new Error("the host fails");
    },
  };
  const telemetry = new WorkspaceHookReviewTelemetry({ getCurrentSnapshot: () => ({ workspaceIdentity: "local:/w" }) }, logger);
  const registry = new WorkspaceHookReviewFlowRegistry();
  const flow = registry.open(requests[0]);
  let end = "waiting";
  superviseWorkspaceHookReviewFlow({ flow, host, registry, sessionId, telemetry }).then(
    () => { end = "ended"; },
    (error) => { end = { fails: error.message }; },
  );
  await turn();
  for (const step of steps) {
    const target = (index) => toWorkspaceHookReviewTarget(requests[index]);
    if (step.do === "supersede") registry.supersede(target(step.from), requests[step.to]);
    if (step.do === "resolve" && !registry.resolve(target(step.at), { action: "trust_selected", reviewItemIds: ["item-0"] }).accepted) throw new Error(`${name}: not resolved`);
    if (step.do === "fail" && !registry.fail(target(step.at), step.reason)) throw new Error(`${name}: not failed`);
    if (step.do === "close" && !registry.closeWithoutDecision(target(step.at))) throw new Error(`${name}: not closed`);
    if (step.do === "tick") mock.timers.tick(step.ms);
    if (!step.together) await turn();
  }
  LOG.push(JSON.stringify({ case: name, node: process.version, requests, sessionId, hostFails, steps, events, end }));
  mock.timers.reset();
}
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (only) {
  const { events, end } = JSON.parse(LOG[0]);
  console.log(JSON.stringify({ end, events: events.map((event) => [event[0], event.at(-1).event ?? event.at(-1).type, event.at(-1).payload]) }));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
