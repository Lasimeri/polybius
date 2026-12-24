// Lane t23 run 32, part C3b: the three functions of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-request.ts, called from its compiled file.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/hook_review_request_probe.mjs [case]
// With the name of a case it prints that row and writes nothing. Taken once under real node, because
// the file uses node's path functions. No row holds an error text of the engine: the one error is the
// original's own. One JSON object per case:
//   { case, node, snapshot, evaluation, input, calls, answer, target }   the request and its target
//     input: { reviewFlowId, generation, sessionId, host, now, id }; calls: the order of now() and createId()
//   { case, node, snapshot, reviewItemIds, digests } or { .., error }     the digests of review items
// ASCII: characters above U+007E are escapes. The probe deletes nothing.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const APP = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist/app";
const OUT = fileURLToPath(new URL("./hook_review_request_probe.out", import.meta.url));
const only = process.argv[2];
if (process.versions.bun) throw new Error("this probe asks node");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { buildWorkspaceHookReviewRequest, resolveWorkspaceHookReviewDigests, toWorkspaceHookReviewTarget } =
  await import(`${APP}/workspace-hook-review-request.js`);

const digest = (letter) => letter.repeat(64);
const source = (canonicalPath, baseDir, editable = true) => ({
  canonicalPath, baseDir, discoveryOrder: 0, configFileKind: "explicit", explicitProjectConfig: false, editable, hooksRoot: { enabled: true },
});
let next = 0;
const hook = (more = {}) => {
  const index = next++;
  return {
    reviewItemId: `item-${index}`, event: "SessionStart", matcherIndex: 0, hookIndex: index, sourceFileIndex: 0,
    sourceRelativePath: "conf/hooks.json", matcher: null, command: "echo project", resolvedTimeoutMs: 60000,
    resolvedMaxOutputBytes: 32768, sourceRootEnabled: true, declarationEnabled: true, runtimeHooksEnabled: true,
    configuredEnabled: true, editable: true, declarationDigestAlgorithm: "sha256",
    hookDeclarationDigest: digest("0123456789abcdef"[index % 16]), type: "command", ...more,
  };
};
const snapshot = (hooks, sourceFiles = [source("/w/conf/hooks.json", "/w")]) => {
  next = 0;
  return {
    schemaVersion: 1, workspaceIdentity: "local:/w", discoveredAt: "2026-08-06T00:00:00.000Z", sourceFiles,
    hooks: hooks.map(hook), digestAlgorithm: "sha256", bundleDigest: digest("b"),
  };
};
const state = (reviewItemId, trustState) => ({
  reviewItemId, sourceRootEnabled: true, declarationEnabled: true, runtimeHooksEnabled: true, configuredEnabled: true, editable: true,
  trustState, admissionClass: "pending", effectiveRunnable: false, sourcePaths: ["conf/hooks.json"],
});
const evaluation = (items) => ({
  workspaceIdentity: "local:/w", bundleDigest: digest("b"), policy: { mode: "user_decides", policyRevision: "p1" },
  securityRevision: { coordinatorEpoch: "epoch-1", counter: 1 }, storeStatus: "ok", items,
});
const STATES = ["not_applicable", "pending_trust", "trusted_persistent", "blocked_untrusted", "blocked_policy", "revoked", "stale_digest"];
const host = { taskId: "task-1", runId: "run-1", workspaceLabel: "Workspace" };
const input = { reviewFlowId: "flow-1", generation: 1, sessionId: "sess_a", host, now: 1000, id: "id-1" };
const requests = {
  "no-hook": { snapshot: snapshot([], []), items: [] },
  "one-hook": { snapshot: snapshot([{ matcher: "startup" }]), items: [state("item-0", "pending_trust")] },
  "matchers": { snapshot: snapshot([{}, { matcher: "" }, { matcher: "Bash|Edit" }, { matcher: "\u00e9 \u4e2d" }]), items: [] },
  "every-event": { snapshot: snapshot([{}, { event: "UserPromptSubmit" }, { event: "PreToolUse", matcher: "Bash" }, { event: "PreToolUse" }, { event: "Stop" }]), items: [] },
  "every-trust-state": { snapshot: snapshot([...STATES.map(() => ({})), {}]), items: STATES.map((it, index) => state(`item-${index}`, it)) },
  "a-state-told-twice": { snapshot: snapshot([{}]), items: [state("item-0", "revoked"), state("item-0", "trusted_persistent")] },
  "a-state-of-an-unknown-item": { snapshot: snapshot([{}]), items: [state("item-9", "revoked")] },
  "pending-though-switched-off": { snapshot: snapshot([{ configuredEnabled: false, declarationEnabled: false }, { editable: false }]), items: [state("item-0", "pending_trust"), state("item-1", "stale_digest")] },
  "commands": { snapshot: snapshot([{ async: true }, { async: false }, { command: "", shell: "bash" }]), items: [] },
  "processes": { snapshot: snapshot([{ type: "process", command: "run" }, { type: "process", command: "run", args: [] }, { type: "process", command: "run", args: ["a b", "", "c"] }, { type: "process", command: "", args: ["x"] }]), items: [] },
  "a-command-with-args-and-a-process-in-the-background": { snapshot: snapshot([{ args: ["x"] }, { type: "process", command: "run", async: true }]), items: [] },
  "source-files": {
    snapshot: snapshot([], [
      source("/w/conf/hooks.json", "/w"), source("/w/conf/hooks.json", "/w/"), source("/w/x.json", "/w/a/b", false), source("/w", "/w"), source("/", "/"),
      source("/w/a/../x.json", "/w/./"), source("/other/x.json", "/w"), source("/wide/x.json", "/w"), source("/w//a//x.json", "/w"), source("/w/x.json", "/w/x.json/"),
    ]),
    items: [],
  },
  "a-remote-session": { snapshot: snapshot([{}]), items: [], input: { host: { ...host, remoteSessionId: "remote-1" }, generation: 7, now: 1760000000123, id: "" } },
  "an-empty-remote-session": { snapshot: snapshot([{}]), items: [], input: { host: { taskId: "", runId: "", workspaceLabel: "", remoteSessionId: "" }, now: 0 } },
};
const three = snapshot([{}, {}, {}]);
const digests = {
  "digests-of-none": { snapshot: three, reviewItemIds: [] },
  "digests-in-the-order-asked": { snapshot: three, reviewItemIds: ["item-2", "item-0", "item-2", "item-1", "item-0"] },
  "digests-of-an-unknown-item": { snapshot: three, reviewItemIds: ["item-0", "item-9", "item-8"] },
  "digests-of-an-item-told-twice": { snapshot: snapshot([{}, { reviewItemId: "item-0" }]), reviewItemIds: ["item-0"] },
  "digests-of-an-empty-id": { snapshot: three, reviewItemIds: [""] },
};

const LOG = [];
const tell = (row) => {
  if (only && row.case !== only) return;
  LOG.push(JSON.stringify(row).replace(/[^\x20-\x7e]/g, (it) => `\\u${it.charCodeAt(0).toString(16).padStart(4, "0")}`));
};
for (const [name, given] of Object.entries(requests)) {
  const told = { ...input, ...given.input };
  const calls = [];
  const { now, id, ...rest } = told;
  const evaluated = evaluation(given.items);
  const answer = buildWorkspaceHookReviewRequest({
    snapshot: given.snapshot, evaluation: evaluated, ...rest,
    now: () => { calls.push("now"); return now; },
    createId: () => { calls.push("id"); return id; },
  });
  tell({ case: name, node: process.version, snapshot: given.snapshot, evaluation: evaluated, input: told, calls, answer, target: toWorkspaceHookReviewTarget(answer) });
}
for (const [name, given] of Object.entries(digests)) {
  const row = { case: name, node: process.version, ...given };
  try {
    row.digests = resolveWorkspaceHookReviewDigests(given.snapshot, given.reviewItemIds);
  } catch (error) {
    row.error = error.message;
  }
  tell(row);
}
if (only) {
  const { snapshot: _, evaluation: __, ...rest } = JSON.parse(LOG[0]);
  console.log(JSON.stringify(rest));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
