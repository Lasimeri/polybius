// Lane t23 run 32, part C3b: `applyWorkspaceHookRevoke` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-revoke.ts, called from its compiled file with the original's
// own coordinator (epoch "epoch-1") and a store that this probe plays.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/hook_review_revoke_probe.mjs [case]
// With the name of a case it prints that row and writes nothing. Taken once under real node, the
// runtime of the original. The function answers no error text, so no row holds one.
// One JSON object per case:
//   { case, node, policy, before, snapshot, digests, reviewItemIds, store, calls, answer, after }
//   policy: the policy of every workspace, or "throws": its provider throws.
//   before: the records the coordinator holds.
//   store:  { records }: what the store's revoke answers; { fails: "wait" }: the store is never there;
//           { fails: "revoke" }: its revoke fails.
//   calls:  the inputs of the store's revoke.
//   after:  { counterBefore, counter, states, held }: the coordinator's revision of the workspace before and
//           after the call, the trust state of each hook of the snapshot, and what the store holds then
//           (before the call it holds what the coordinator holds, `before`).
// ASCII. The probe deletes nothing.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const OUT = fileURLToPath(new URL("./hook_review_revoke_probe.out", import.meta.url));
const only = process.argv[2];
if (process.versions.bun) throw new Error("this probe asks node");
if (!only && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { applyWorkspaceHookRevoke } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-revoke.js`);
const { WorkspaceHookTrustCoordinator } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-trust-coordinator.js`);
const { InMemoryWorkspaceHookPolicyProvider } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-policy.js`);

const WORKSPACE = "local:/w";
const digest = (letter) => letter.repeat(64);
const hook = (index) => ({
  reviewItemId: `item-${index}`, event: "SessionStart", matcherIndex: 0, hookIndex: index, sourceFileIndex: 0,
  sourceRelativePath: "conf/hooks.json", matcher: null, command: `echo ${index}`, resolvedTimeoutMs: 60000,
  resolvedMaxOutputBytes: 32768, sourceRootEnabled: true, declarationEnabled: true, runtimeHooksEnabled: true,
  configuredEnabled: true, editable: true, declarationDigestAlgorithm: "sha256", hookDeclarationDigest: digest(`${index}`), type: "command",
});
const snapshot = {
  schemaVersion: 1, workspaceIdentity: WORKSPACE, discoveredAt: "2026-08-06T00:00:00.000Z",
  sourceFiles: [{ canonicalPath: "/w/conf/hooks.json", baseDir: "/w", discoveryOrder: 0, configFileKind: "explicit", explicitProjectConfig: false, editable: true, hooksRoot: { enabled: true } }],
  hooks: [hook(0), hook(1), hook(2)], digestAlgorithm: "sha256", bundleDigest: digest("b"),
};
const record = (index, more = {}) => ({
  workspaceIdentity: WORKSPACE, hookDeclarationDigest: digest(`${index}`), digestAlgorithm: "sha256", decision: "trusted",
  grantedAt: "2026-08-06T00:00:00.000Z", bundleDigestAtGrant: digest("b"), eventAtGrant: "SessionStart", displayCommandAtGrant: `echo ${index}`,
  sourcePathAtGrant: "conf/hooks.json", sourceDiscoveryOrderAtGrant: 0, matcherAtGrant: null, matcherIndexAtGrant: 0, hookIndexAtGrant: index, ...more,
});
const USER = { mode: "user_decides", policyRevision: "p1" };
const both = [record(0), record(1)];
const first = { digests: [digest("0")], reviewItemIds: ["item-0"] };
const cases = {
  "one-of-two": { ...first, store: { records: [record(1)] } },
  "both-of-two": { digests: [digest("0"), digest("1")], reviewItemIds: ["item-0", "item-1"], store: { records: [] } },
  "the-store-still-holds-it": { ...first, store: { records: both } },
  "the-store-holds-another-one": { ...first, store: { records: [record(1), record(2)] } },
  "a-hook-that-was-not-trusted": { digests: [digest("2")], reviewItemIds: ["item-2"], store: { records: both } },
  "nothing-to-revoke": { digests: [], reviewItemIds: [], store: { records: both } },
  "items-and-digests-told-twice": { digests: [digest("0"), digest("0")], reviewItemIds: ["item-0", "item-0"], store: { records: [record(1)] } },
  "denied": { ...first, policy: { mode: "deny", reason: "no", policyRevision: "p2" }, store: { records: [record(1)] } },
  "only-what-is-trusted": { ...first, policy: { mode: "allow_trusted_only", policyRevision: "p3" }, store: { records: [record(1)] } },
  "the-policy-throws": { ...first, policy: "throws", store: { records: [record(1)] } },
  "denied-without-a-store": { ...first, policy: { mode: "deny", reason: "no", policyRevision: "p2" }, store: { fails: "wait" } },
  "no-store": { ...first, store: { fails: "wait" } },
  "the-store-fails": { ...first, store: { fails: "revoke" } },
  "a-record-that-is-none": { ...first, store: { records: [record(1, { hookDeclarationDigest: "x" })] } },
  "a-good-record-before-one-that-is-none": { ...first, store: { records: [record(2), record(1, { displayCommandAtGrant: " " }), record(1)] } },
};

const LOG = [];
for (const [name, { policy = USER, digests, reviewItemIds, store }] of Object.entries(cases)) {
  if (only && name !== only) continue;
  const policyProvider = policy === "throws"
    ? { getPolicy: () => { throw new Error("no policy"); }, subscribe: () => () => {} }
    : new InMemoryWorkspaceHookPolicyProvider(policy);
  const coordinator = new WorkspaceHookTrustCoordinator({ coordinatorEpoch: "epoch-1", policyProvider });
  coordinator.replacePersistentTrustRecords(both, { status: "ok" });
  const counterBefore = coordinator.getSecurityRevision(WORKSPACE).counter;
  const calls = [];
  let held = both;
  const played = {
    grant: async () => { throw new Error("not asked"); },
    revoke: async (input) => {
      calls.push(JSON.parse(JSON.stringify(input)));
      if (store.fails) throw new Error("the store fails");
      held = store.records;
      return { schemaVersion: 1, records: held };
    },
  };
  const waiting = store.fails === "wait" ? Promise.reject(new Error("no store")) : Promise.resolve(played);
  waiting.catch(() => {});
  const answer = await applyWorkspaceHookRevoke({ coordinator, digests, reviewItemIds, snapshot, store: waiting });
  const after = {
    counterBefore, counter: coordinator.getSecurityRevision(WORKSPACE).counter,
    states: coordinator.evaluateSnapshot({ snapshot }).items.map((item) => item.trustState), held,
  };
  LOG.push(JSON.stringify({ case: name, node: process.version, policy, before: both, snapshot, digests, reviewItemIds, store, calls, answer, after }));
}
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (only) {
  const { policy, calls, answer, after } = JSON.parse(LOG[0]);
  console.log(JSON.stringify({ policy, calls, answer, after }));
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
