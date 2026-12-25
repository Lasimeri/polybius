// Lane t23 run 33, part C3b: `WorkspaceHookReviewController` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-review-controller.ts, driven on its compiled class with the original's
// own coordinator, admission and policy provider, and with a host, a store and a mutation that this probe
// plays. The timers of node:test are the clock. The cases are those of the original's own test file
// (tests/workspace-hook-review-controller.test.ts) and what a reading of the file adds.
// Run: HOME=<scratch home> /usr/bin/node lanes/t23/hook_review_controller_probe.mjs [case ...]
// With names of cases it prints fields of those rows and writes nothing. Taken once under real node, the
// runtime of the original. Every error text is the played parts' own or the original's, none the engine's.
// One JSON object per case:
//   { case, node, options, snapshots, steps, answers, log, after }
//   options:   { appVersion, remoteSessionId, storeStatus, store: "missing" when the store is never there,
//              policy, of the workspace }.
//   snapshots: { first, next, ... }: the admission begins with `first`.
//   steps:     in order, each after everything before it came to rest (see `background`):
//              { do: "request", with }           requestReview of the present snapshot, `with` replaces members;
//              { do: "respond", at, items, with } a target made from the at-th request that was emitted;
//              { do: "toggle", at, item, enabled, with }, { do: "revoke", at, items, with };
//              { do: "revokeCurrent", digests, with };
//              { do: "tick", ms }, { do: "policy", policy }, { do: "replace", snapshot }: of the admission;
//              { do: "next", part, act }: what the next call of `part` ("grant", "revoke", "toggle") does:
//                 { fails: text, code, committed } | { snapshot } | { records } | { held: true };
//              { do: "release" }: lets a held call go on; { do: "hostFails" }: the next emit fails.
//              `background`: the command is started and the next step does not wait for its answer.
//   answers:   one a command, in the order of the commands: the answer, or { throws: message }.
//   log:       what is seen outside, in order: ["line", message, context], ["emit", event],
//              ["grant", records], ["revoke", input], ["toggle", bundleDigest, reviewItemId, enabled].
//   after:     { bundleDigest, states, flow, held }: the admission's bundle, the trust state of each of its
//              hooks for the coordinator, the state of the present flow with its generation or null, and the
//              records the store holds.
// ASCII. The probe deletes nothing.
import fs from "node:fs";
import { mock } from "node:test";
import { fileURLToPath } from "node:url";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const OUT = fileURLToPath(new URL("./hook_review_controller_probe.out", import.meta.url));
const only = process.argv.slice(2);
if (process.versions.bun) throw new Error("this probe asks node");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { WorkspaceHookReviewController } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-controller.js`);
const { toWorkspaceHookReviewTarget } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-request.js`);
const { WorkspaceHookTrustCoordinator } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-trust-coordinator.js`);
const { InMemoryWorkspaceHookPolicyProvider } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-policy.js`);
const { createWorkspaceHookRuntimeAdmission } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-runtime-admission.js`);

const WORKSPACE = "local:/w";
const START = 1000;
const LIMIT = 600000;
const digest = (letter) => letter.repeat(64);
const hook = (index, enabled = true, more = {}) => ({
  reviewItemId: `item-${index}`, event: index % 2 ? "UserPromptSubmit" : "SessionStart", matcherIndex: 0, hookIndex: index, sourceFileIndex: 0,
  sourceRelativePath: "conf/hooks.json", matcher: null, command: `echo ${index}`, resolvedTimeoutMs: 60000,
  resolvedMaxOutputBytes: 32768, sourceRootEnabled: true, declarationEnabled: enabled, runtimeHooksEnabled: true,
  configuredEnabled: enabled, editable: true, declarationDigestAlgorithm: "sha256", hookDeclarationDigest: digest(`${index}`), type: "command", ...more,
});
const snapshot = (letter, ...hooks) => ({
  schemaVersion: 1, workspaceIdentity: WORKSPACE, discoveredAt: "2026-08-06T00:00:00.000Z",
  sourceFiles: [{ canonicalPath: "/w/conf/hooks.json", baseDir: "/w", discoveryOrder: 0, configFileKind: "explicit", explicitProjectConfig: false, editable: true, hooksRoot: { enabled: true } }],
  hooks, digestAlgorithm: "sha256", bundleDigest: digest(letter),
});
const one = snapshot("b", hook(0));
const oneOff = snapshot("c", hook(0, false));
const two = snapshot("b", hook(0), hook(1, false));
const twoOn = snapshot("b", hook(0), hook(1));
const oneNext = { first: one, next: oneOff };
const deny = { mode: "deny", reason: "managed", policyRevision: "rev-1" };

const request = (more = {}) => ({ do: "request", ...more });
const respond = (at, items = ["item-0"], more = {}) => ({ do: "respond", at, items, ...more });
const toggle = (at, item = "item-0", enabled = false, more = {}) => ({ do: "toggle", at, item, enabled, ...more });
const revoke = (at, items = ["item-0"], more = {}) => ({ do: "revoke", at, items, ...more });
const revokeCurrent = (digests = [digest("0")], more = {}) => ({ do: "revokeCurrent", digests, ...more });
const tick = (ms = LIMIT) => ({ do: "tick", ms });
const next = (part, act) => ({ do: "next", part, act });
const release = { do: "release" };
const hostFails = { do: "hostFails" };
const background = { background: true };
const cases = {
  // requestReview
  "request": { steps: [request()] },
  "request-of-a-hook-that-is-off": { snapshots: { first: oneOff }, steps: [request()] },
  "request-twice": { steps: [request(), request()] },
  "request-twice-then-the-limit": { steps: [request(), request(), tick()] },
  "request-under-deny": { options: { policy: deny }, steps: [request()] },
  "request-with-a-corrupt-store": { options: { storeStatus: "corrupt" }, steps: [request()] },
  "request-of-another-bundle": { steps: [request({ with: { bundleDigest: digest("e") } })] },
  "request-of-another-workspace": { steps: [request({ with: { workspaceIdentity: "local:/other" } })] },
  "request-with-nothing-pending": { steps: [request(), respond(0), request()] },
  "request-of-no-hooks": { snapshots: { first: snapshot("b") }, steps: [request()] },
  "request-after-the-limit": { steps: [request(), tick(), request(), tick()] },
  "request-over-a-pending-one-of-another-bundle": { snapshots: { first: one, next: snapshot("c", hook(1)) }, steps: [request(), { do: "replace", snapshot: "next" }, request()] },
  "request-and-the-host-fails": { steps: [hostFails, request(), request(), tick()] },
  "request-with-a-remote-session": { options: { remoteSessionId: "remote-1" }, steps: [request(), respond(0)] },
  // respond
  "respond": { steps: [request(), respond(0), tick()] },
  "respond-without-an-app-version": { options: { appVersion: null }, steps: [request(), respond(0)] },
  "respond-with-an-empty-app-version": { options: { appVersion: "" }, steps: [request(), respond(0)] },
  "respond-without-a-review": { steps: [request(), respond(0), respond(0)] },
  "respond-to-one-of-two": { snapshots: { first: two }, steps: [request(), respond(0), tick()] },
  "respond-to-one-then-the-other": { snapshots: { first: two }, steps: [request(), respond(0), respond(1, ["item-1"])] },
  "respond-to-both": { snapshots: { first: twoOn }, steps: [request(), respond(0, ["item-1", "item-0"])] },
  "respond-to-an-unknown-item": { steps: [request(), respond(0, ["item-9"])] },
  "respond-to-nothing": { steps: [request(), respond(0, [])] },
  "respond-to-an-old-generation": { snapshots: { first: two, next: snapshot("c", hook(0), hook(1)) }, steps: [request(), toggle(0, "item-1", true), respond(0), respond(1)] },
  "respond-after-the-snapshot-was-replaced": { snapshots: oneNext, steps: [request(), { do: "replace", snapshot: "next" }, respond(0)] },
  "respond-under-a-policy-that-came-later": { steps: [request(), { do: "policy", policy: deny }, respond(0)] },
  "respond-and-the-store-fails": { steps: [request(), next("grant", { fails: "disk full" }), respond(0), respond(0)] },
  "respond-and-the-store-fails-without-a-text": { steps: [request(), next("grant", { fails: "" }), respond(0)] },
  "respond-without-a-store": { options: { store: "missing" }, steps: [request(), respond(0)] },
  "respond-and-the-store-answers-none": { steps: [request(), next("grant", { records: [] }), respond(0)] },
  "respond-and-the-limit-comes-first": { steps: [request(), next("grant", { held: true }), respond(0, ["item-0"], background), tick(), release] },
  "respond-twice-at-once": { steps: [request(), next("grant", { held: true }), respond(0, ["item-0"], background), respond(0, ["item-0"], background), release] },
  "request-while-a-respond-waits": { steps: [request(), next("grant", { held: true }), respond(0, ["item-0"], background), request(), release] },
  "respond-and-the-host-fails": { steps: [request(), hostFails, respond(0), request()] },
  // toggle
  "toggle": { snapshots: oneNext, steps: [request(), toggle(0), tick()] },
  "toggle-then-request-then-the-limit": { snapshots: oneNext, steps: [request(), toggle(0), request(), tick()] },
  "toggle-leaves-nothing-pending": { snapshots: { first: two, next: snapshot("c", hook(0)) }, steps: [request(), respond(0), toggle(1, "item-1", true), tick()] },
  "toggle-of-an-old-generation": { snapshots: oneNext, steps: [request(), toggle(0), toggle(0)] },
  "toggle-of-an-unknown-item": { snapshots: oneNext, steps: [request(), toggle(0, "item-9")] },
  "toggle-of-what-cannot-be-edited": { snapshots: { first: snapshot("b", hook(0, true, { editable: false })), next: oneOff }, steps: [request(), toggle(0)] },
  "toggle-and-the-bundle-changed": { snapshots: oneNext, steps: [request(), next("toggle", { fails: "the bundle changed", code: "workspace_hooks_snapshot_mismatch" }), toggle(0)] },
  "toggle-and-the-config-is-unreadable": { snapshots: oneNext, steps: [request(), next("toggle", { fails: "no config", code: "workspace_hooks_config_unreadable" }), toggle(0)] },
  "toggle-and-the-write-fails": { snapshots: oneNext, steps: [request(), next("toggle", { fails: "disk full" }), toggle(0)] },
  "toggle-and-the-rebuild-fails": { snapshots: oneNext, steps: [request(), next("toggle", { fails: "no rebuild", committed: true }), toggle(0), tick()] },
  "toggle-while-a-request-comes": { snapshots: oneNext, steps: [request(), next("toggle", { held: true }), toggle(0, "item-0", false, background), request(), release] },
  // revoke, revokeCurrent
  "revoke-of-a-pending-review": { snapshots: { first: two }, steps: [request(), respond(0), revoke(1), tick()] },
  "revoke-of-an-old-generation": { snapshots: { first: two }, steps: [request(), respond(0), revoke(0)] },
  "revoke-of-an-unknown-item": { steps: [request(), revoke(0, ["item-9"])] },
  "revoke-and-the-store-fails": { snapshots: { first: two }, steps: [request(), respond(0), next("revoke", { fails: "disk full" }), revoke(1)] },
  "revoke-current-without-a-review": { steps: [revokeCurrent()] },
  "revoke-current-after-a-respond": { steps: [request(), respond(0), revokeCurrent(), respond(1)] },
  "revoke-current-then-the-limit": { steps: [request(), respond(0), revokeCurrent(), tick()] },
  "revoke-current-during-a-review": { snapshots: { first: two }, steps: [request(), respond(0), revokeCurrent([digest("0"), digest("0")]), tick()] },
  "revoke-current-of-another-bundle": { steps: [revokeCurrent([digest("0")], { with: { bundleDigest: digest("e") } })] },
  "revoke-current-of-another-session": { steps: [revokeCurrent([digest("0")], { with: { sessionId: "session-2" } })] },
  "revoke-current-of-a-remote-session": { steps: [revokeCurrent([digest("0")], { with: { remoteSessionId: "remote-1" } })] },
  "revoke-current-of-the-hosts-remote-session": { options: { remoteSessionId: "remote-1" }, steps: [revokeCurrent([digest("0")], { with: { remoteSessionId: "remote-1" } })] },
  "revoke-current-of-an-unknown-digest": { steps: [revokeCurrent([digest("0"), digest("9")])] },
  "revoke-current-of-nothing": { steps: [revokeCurrent([])] },
  "revoke-current-under-deny": { options: { policy: deny }, steps: [revokeCurrent()] },
  "revoke-current-and-the-store-fails": { steps: [next("revoke", { fails: "disk full" }), revokeCurrent()] },
};

const rest = async () => {
  for (let count = 0; count < 5; count += 1) await new Promise((resolve) => setImmediate(resolve));
};
const DEFAULTS = { appVersion: "1.0.0", remoteSessionId: null, storeStatus: "missing", store: "ready", policy: null };

async function play(name, given) {
  const options = { ...DEFAULTS, ...given.options };
  const snapshots = given.snapshots ?? { first: one };
  mock.timers.enable({ apis: ["setTimeout", "Date"], now: START });
  const log = [];
  const policyProvider = new InMemoryWorkspaceHookPolicyProvider();
  if (options.policy) policyProvider.setWorkspacePolicy(WORKSPACE, options.policy);
  const coordinator = new WorkspaceHookTrustCoordinator({ coordinatorEpoch: "epoch-1", policyProvider });
  coordinator.replacePersistentTrustRecords([], { status: options.storeStatus });
  const admission = createWorkspaceHookRuntimeAdmission({ coordinator, enabled: true, ready: Promise.resolve(), snapshot: snapshots.first });
  const acts = {};
  let letGo;
  const act = async (part) => {
    const mine = acts[part] ?? {};
    delete acts[part];
    if (mine.held) await new Promise((resolve) => { letGo = resolve; });
    return mine;
  };
  const fail = (mine) => {
    const error = new Error(mine.fails);
    if (mine.code) Object.assign(error, { name: "WorkspaceHookMutationError", code: mine.code });
    throw error;
  };
  let held = [];
  const store = {
    grant: async (records) => {
      log.push(["grant", records]);
      const mine = await act("grant");
      if (mine.fails !== undefined) fail(mine);
      held = mine.records ?? [...held, ...records];
      return { schemaVersion: 1, records: held };
    },
    revoke: async (input) => {
      log.push(["revoke", input]);
      const mine = await act("revoke");
      if (mine.fails !== undefined) fail(mine);
      held = held.filter((record) => !input.hookDeclarationDigests.includes(record.hookDeclarationDigest));
      return { schemaVersion: 1, records: held };
    },
  };
  const mutation = {
    toggle: async (input, onWriteCommitted) => {
      log.push(["toggle", input.snapshot.bundleDigest, input.reviewItemId, input.enabled]);
      const mine = await act("toggle");
      if (mine.fails !== undefined && !mine.committed) fail(mine);
      await onWriteCommitted();
      if (mine.fails !== undefined) fail(mine);
      return snapshots.next;
    },
  };
  let emitFails = false;
  const requests = [];
  const host = {
    taskId: "task-1", runId: "run-1", workspaceLabel: "w", ...(options.remoteSessionId ? { remoteSessionId: options.remoteSessionId } : {}),
    emit: async (event) => {
      log.push(["emit", event]);
      if (event.payload.request) requests.push(event.payload.request);
      if (emitFails) {
        emitFails = false;
        throw new Error("the host fails");
      }
    },
  };
  const line = (message, context) => log.push(["line", message, context]);
  const logger = { debug: line, info: line, warn: line, error: line, child: () => logger };
  const waiting = options.store === "missing" ? Promise.reject(new Error("no store")) : Promise.resolve(store);
  waiting.catch(() => {});
  let ids = 0;
  const controller = new WorkspaceHookReviewController({
    admission, ...(options.appVersion === null ? {} : { appVersion: options.appVersion }), coordinator, host, logger, mutation,
    sessionId: "session-1", store: waiting, createId: () => `id-${(ids += 1)}`,
  });
  const answers = [];
  const commands = {
    request: ({ with: more }) => {
      const { workspaceIdentity, bundleDigest } = admission.getCurrentSnapshot();
      return controller.requestReview({ workspaceIdentity, bundleDigest, ...more });
    },
    respond: ({ at, items, with: more }) =>
      controller.respond({ ...toWorkspaceHookReviewTarget(requests[at]), ...more }, { action: "trust_selected", reviewItemIds: items }),
    toggle: ({ at, item, enabled, with: more }) => controller.toggle({ ...toWorkspaceHookReviewTarget(requests[at]), ...more }, item, enabled),
    revoke: ({ at, items, with: more }) => controller.revoke({ ...toWorkspaceHookReviewTarget(requests[at]), ...more }, items),
    revokeCurrent: ({ digests, with: more }) => {
      const { workspaceIdentity, bundleDigest } = admission.getCurrentSnapshot();
      return controller.revokeCurrent({ sessionId: "session-1", workspaceIdentity, bundleDigest, hookDeclarationDigests: digests, ...more });
    },
  };
  for (const step of given.steps) {
    if (commands[step.do]) {
      const index = answers.push(null) - 1;
      const done = (async () => commands[step.do](step))().then(
        (answer) => { answers[index] = answer; },
        (error) => { answers[index] = { throws: error.message }; },
      );
      if (!step.background) await done;
    } else if (step.do === "tick") mock.timers.tick(step.ms);
    else if (step.do === "policy") policyProvider.setWorkspacePolicy(WORKSPACE, step.policy);
    else if (step.do === "replace") admission.replaceSnapshot(snapshots[step.snapshot]);
    else if (step.do === "next") acts[step.part] = step.act;
    else if (step.do === "release") letGo();
    else if (step.do === "hostFails") emitFails = true;
    else throw new Error(`no step ${step.do}`);
    await rest();
  }
  if (answers.includes(null)) throw new Error(`${name}: a command has no answer`);
  const present = admission.getCurrentSnapshot();
  const flow = controller.registry.getCurrentFlow("session-1");
  const after = {
    bundleDigest: present.bundleDigest,
    states: coordinator.evaluateSnapshot({ snapshot: present }).items.map((item) => item.trustState),
    flow: flow ? { generation: flow.request.generation, state: flow.state.state } : null,
    held,
  };
  mock.timers.reset();
  return JSON.stringify({ case: name, node: process.version, options, snapshots, steps: given.steps, answers, log, after });
}

const LOG = [];
for (const [name, given] of Object.entries(cases)) {
  if (only.length && !only.includes(name)) continue;
  LOG.push(await play(name, given));
}
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (only.length) {
  for (const row of LOG.map((line) => JSON.parse(line))) {
    const seen = row.log.map(([kind, first, second]) =>
      kind === "line" ? `line ${second.event.slice(15)}` : kind === "emit" ? `${first.type} ${first.payload.state ?? first.payload.pendingCount ?? ""}` : kind);
    const answers = row.answers.map((answer) => answer.throws ?? answer.reasonCode ?? answer.reviewItemIds.join("+"));
    console.log(JSON.stringify({ case: row.case, answers, seen, after: [row.after.states.join(), row.after.flow?.state ?? null] }));
  }
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
