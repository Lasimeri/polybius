// Lane t23 run 36, item 1: `createWorkspaceHookRuntimeSecurity` of the ORIGINAL's
// bootstrap/src/app/workspace-hook-trust.ts, its compiled function over a real trust store. The cases are those
// of the original's own test file (tests/workspace-hook-trust-reload.test.ts), those of
// workspace-hook-runtime-admission.test.ts that need no app, and what a reading of the file adds.
// Run: HOME=<scratch home> TMPDIR=<scratch> /usr/bin/node lanes/t23/hook_review_trust_probe.mjs [case ...]
// With names of cases it prints fields of those rows and writes nothing. Taken once under real node.
// One JSON object per case:
//   { case, node, options, files, snapshot, steps, made, log, after }
//   options:  trust: `workspaceHookTrustEnabled` (absent: not given); host: the review host is given;
//             emitReview: false leaves out `emitReviewEvent`; emitAdmission: false leaves it out,
//             { fails: name } lets each emit end with an error of that name; appVersion, policy; provider: the
//             policy of a provider that is handed in; explicit: the explicit project configuration, under the
//             working directory; real: the snapshot is that of the files in `files.project`; none: no snapshot.
//   files:    store: the text of the trust store before the start; userConfig: that of the user's configuration;
//             project: { name: text } in the working directory; securityIsAFile: a file stands where the
//             directory of the store belongs. SCRATCH in a text stands for the case's directory.
//   snapshot: the bundle handed in; absent with `real` and `none`.
//   steps:    { do: "activate", source } | { do: "dispatch", item } | { do: "write", store | userConfig } |
//             { do: "reload" } | { do: "request" } | { do: "respond", items } | { do: "toggle", item, enabled } |
//             { do: "revoke", items } | { do: "revokeCurrent", digests }; a target is made from the last request
//             that was emitted, or from a made one when none was.
//   made:     "none" (undefined), "security", or { throws: name }.
//   log:      in order: { admission: payload } | { review: type, payload } | { level, message, context } |
//             { answer: value } | { throws: { name, message } }; every step ends with an answer or a throw.
//   after:    { store, beside, project }: the store's text read as JSON (null without one), how many other files
//             stand in its directory, the project's files.
// Masked: <id> for a random UUID, <time> for a time that is not of the fixtures, and with `real` <digest> for
// twelve or more hexadecimal digits in a row. ASCII. The probe deletes nothing.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = "/path/to/polybius-dev";
const PACKAGES = `${ROOT}/ref/ZCodium-build/apps/zcode-cli/packages`;
const OUT = fileURLToPath(new URL("./hook_review_trust_probe.out", import.meta.url));
const only = process.argv.slice(2);
// A broken store that was moved aside stays there: the record has directories that no try has used.
const SCRATCH = `${ROOT}/target/t23/probe-scratch/hook-review-trust-${only.length ? "try" : "record"}`;
if (process.versions.bun) throw new Error("this probe asks node");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");
await import("./node_ts_hooks.mjs");
const { createWorkspaceHookRuntimeSecurity } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-trust.js`);
const { toWorkspaceHookReviewTarget } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-request.js`);
const { InMemoryWorkspaceHookPolicyProvider } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-policy.js`);
const { resolveWorkspaceHookTrustStorePath } = await import(`${PACKAGES}/adapters/dist/storage/workspace-hook-trust-store.js`);
const { buildWorkspaceHookBundleSnapshot, readWorkspaceHookProjectSources } = await import(`${ROOT}/ref/ZCodium-build/packages/shared/src/workspace-hook-discovery.ts`);

const TIME = "2026-08-06T00:00:00.000Z";
const IDENTITY = "local:/w";
const digest = (letter) => letter.repeat(64);
const runtimeRoot = { enabled: true, timeoutMs: 60000, maxOutputBytes: 32768 };
const hook = (index) => ({
  reviewItemId: `item-${index}`, event: "SessionStart", matcherIndex: 0, hookIndex: index, sourceFileIndex: 0,
  sourceRelativePath: ".zcode/config.json", matcher: "startup", type: "command", command: `echo ${index}`,
  resolvedTimeoutMs: 60000, resolvedMaxOutputBytes: 32768, declarationEnabled: true, sourceRootEnabled: true,
  runtimeHooksEnabled: true, configuredEnabled: true, editable: true, declarationDigestAlgorithm: "sha256",
  hookDeclarationDigest: digest(String(index)),
});
const bundle = {
  schemaVersion: 1, workspaceIdentity: IDENTITY, discoveredAt: TIME, digestAlgorithm: "sha256", bundleDigest: digest("b"),
  sourceFiles: [{
    canonicalPath: "/w/.zcode/config.json", baseDir: "/w", discoveryOrder: 0, configFileKind: ".zcode/config.json",
    explicitProjectConfig: false, editable: true, hooksRoot: { enabled: true },
  }],
  hooks: [hook(0), hook(1)],
};
const record = (index) => ({
  workspaceIdentity: IDENTITY, hookDeclarationDigest: digest(String(index)), digestAlgorithm: "sha256", decision: "trusted",
  grantedAt: TIME, bundleDigestAtGrant: digest("b"), eventAtGrant: "SessionStart", displayCommandAtGrant: `echo ${index}`,
  sourcePathAtGrant: ".zcode/config.json", sourceDiscoveryOrderAtGrant: 0, matcherAtGrant: "startup", matcherIndexAtGrant: 0,
  hookIndexAtGrant: index,
});
const store = (...indexes) => JSON.stringify({ schemaVersion: 1, records: indexes.map(record) });
const config = (...commands) => `${JSON.stringify({ hooks: { enabled: true, events: { SessionStart: [{ hooks: commands.map((command) => ({ type: "command", command })) }] } } }, null, 2)}\n`;

const activate = { do: "activate", source: "startup" };
const dispatch = (item = 0) => ({ do: "dispatch", item });
const reload = { do: "reload" };
const request = { do: "request" };
const respond = (...items) => ({ do: "respond", items });
const toggle = (item, enabled) => ({ do: "toggle", item, enabled });
const revoke = (...items) => ({ do: "revoke", items });
const revokeCurrent = (...digests) => ({ do: "revokeCurrent", digests });
const five = [request, respond("item-0"), toggle(0, false), revoke("item-0"), revokeCurrent(digest("0"))];
const deny = { mode: "deny", reason: "company policy", policyRevision: "p1" };

const CASES = {
  "no-snapshot": { options: { trust: true, none: true } },
  "granted-from-outside-and-reloaded": {
    options: { trust: true }, files: { store: store() },
    steps: [activate, dispatch(), { do: "write", store: store(0) }, dispatch(), reload, dispatch(), dispatch(1)],
  },
  "taken-back-from-outside-and-reloaded": {
    options: { trust: true }, files: { store: store(0, 1) },
    steps: [activate, { do: "write", store: store(1) }, reload, dispatch(), dispatch(1)],
  },
  "trusted-before-the-start": { options: { trust: true }, files: { store: store(0, 1) }, steps: [activate, dispatch(), dispatch(1)] },
  "reloaded-before-the-activation": { options: { trust: true }, files: { store: store(0) }, steps: [reload, dispatch(), activate] },
  "no-store-yet": { options: { trust: true }, steps: [activate, dispatch()] },
  "trust-off": { options: { trust: false, host: true }, files: { store: store(0) }, steps: [activate, dispatch(), reload, ...five] },
  "trust-off-with-a-broken-store": { options: { trust: false }, files: { store: "{ no json" }, steps: [activate, reload] },
  "trust-not-given": { options: { host: true }, files: { store: store(0) }, steps: [activate, dispatch(), ...five] },
  "no-review-host": { options: { trust: true, host: false }, files: { store: store() }, steps: [activate, ...five] },
  "a-host-without-the-emit": { options: { trust: true, host: true, emitReview: false }, files: { store: store() }, steps: [activate, ...five] },
  "no-emit-of-the-admission": { options: { trust: true, host: true, emitAdmission: false }, files: { store: store() }, steps: [activate, request, respond("item-0")] },
  "the-emit-of-the-admission-fails": { options: { trust: true, emitAdmission: { fails: "TypeError" } }, files: { store: store() }, steps: [activate, reload] },
  "a-broken-store": { options: { trust: true, host: true }, files: { store: "{ no json" }, steps: [activate, dispatch(), request, respond("item-0")] },
  "a-store-that-breaks-later": { options: { trust: true }, files: { store: store(0) }, steps: [activate, { do: "write", store: "{ no json" }, reload, dispatch()] },
  "a-user-configuration-that-is-no-json": {
    options: { trust: true, host: true }, files: { userConfig: "{ no json", store: store(0) },
    steps: [activate, dispatch(), { do: "write", userConfig: "{}" }, reload, request, respond("item-0")],
  },
  "a-file-in-place-of-the-directory": { options: { trust: true }, files: { securityIsAFile: true }, steps: [activate, dispatch(), reload] },
  "a-storage-directory-of-the-user": {
    options: { trust: true, host: true }, files: { userConfig: JSON.stringify({ storage: { dir: "SCRATCH/own" } }), store: store(0) },
    steps: [activate, dispatch(), request, respond("item-1")],
  },
  "a-policy": { options: { trust: true, host: true, policy: deny }, files: { store: store(0) }, steps: [activate, dispatch(), request, revokeCurrent(digest("0"))] },
  "a-provider-before-a-policy": {
    options: { trust: true, policy: deny, provider: { mode: "user_decides", policyRevision: "p2" } }, files: { store: store(0) },
    steps: [activate, dispatch(), dispatch(1)],
  },
  "a-policy-that-is-none": { options: { trust: true, policy: { mode: "deny", reason: " ", policyRevision: "p1" } }, files: { store: "{ no json" } },
  "the-commands-with-a-host": {
    options: { trust: true, host: true, appVersion: "1.2.3" }, files: { store: store() },
    steps: [activate, request, respond("item-0"), dispatch(), revokeCurrent(digest("0")), dispatch(), respond("item-1"), dispatch(1)],
  },
  "the-commands-without-an-app-version": { options: { trust: true, host: true }, files: { store: store() }, steps: [activate, request, respond("item-0"), revoke("item-0")] },
  "granted-from-outside-during-a-review": {
    options: { trust: true, host: true }, files: { store: store() },
    steps: [activate, request, { do: "write", store: store(0) }, reload, respond("item-1")],
  },
  "a-toggle": {
    options: { trust: true, host: true, real: true }, files: { store: store(), project: { ".zcode/config.json": config("echo one", "echo two") } },
    steps: [activate, request, toggle(0, false), dispatch()],
  },
  "a-toggle-in-an-explicit-configuration": {
    options: { trust: true, host: true, real: true, explicit: "own.json" }, files: { store: store(), project: { ".zcode/config.json": config("echo one"), "own.json": config("echo own") } },
    steps: [activate, request, toggle(1, false), toggle(0, false)],
  },
};

const LOG = [];
for (const name of only.length ? only : Object.keys(CASES)) {
  const { options, files = {}, steps = [] } = CASES[name];
  const root = path.join(SCRATCH, name);
  const homeDir = path.join(root, "home");
  const workingDirectory = path.join(root, "work");
  const userConfigPath = path.join(root, "user", "config.json");
  const write = (file, text) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text.replaceAll("SCRATCH", root));
  };
  fs.mkdirSync(path.join(workingDirectory, ".git"), { recursive: true });
  fs.mkdirSync(homeDir, { recursive: true });
  const { userConfig: laterConfig, ...early } = files;
  if (laterConfig?.startsWith("{\"")) write(userConfigPath, laterConfig);
  const storePath = await resolveWorkspaceHookTrustStorePath({ homeDir, userConfigPath });
  if (laterConfig) write(userConfigPath, laterConfig);
  if (early.store !== undefined) write(storePath, early.store);
  if (early.securityIsAFile) write(path.dirname(storePath), "a file");
  for (const [file, text] of Object.entries(early.project ?? {})) write(path.join(workingDirectory, file), text);
  const explicit = options.explicit ? path.join(workingDirectory, options.explicit) : undefined;
  let snapshot = options.none ? undefined : bundle;
  if (options.real) {
    const { sources } = await readWorkspaceHookProjectSources({ workingDirectory, ...(explicit ? { explicitProjectConfigPath: explicit } : {}) });
    snapshot = buildWorkspaceHookBundleSnapshot({ workspaceIdentity: IDENTITY, workspacePath: workingDirectory, sources, runtimeRoot });
  }
  const masked = (value, key) => {
    if (Array.isArray(value)) return value.map((item) => masked(item));
    if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, masked(item, key)]));
    if (/At$/.test(key ?? "") && value !== TIME) return "<time>";
    if (typeof value !== "string") return value;
    const text = value.replaceAll(root, "SCRATCH").replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, "<id>");
    return options.real ? text.replace(/[0-9a-f]{12,}/g, "<digest>") : text;
  };
  const log = [];
  const tell = (entry) => void log.push(masked(JSON.parse(JSON.stringify(entry))));
  const line = (level) => (message, context) => tell({ level, message, context });
  const logger = { debug: line("debug"), info: line("info"), warn: line("warn"), error: line("error"), child: () => logger };
  const requests = [];
  const emitReviewEvent = async (event) => {
    if (event.payload.request) requests.push(event.payload.request);
    tell({ review: event.type, payload: event.payload });
  };
  const emitAdmissionEvent = async (event) => {
    tell({ admission: event.payload });
    if (options.emitAdmission?.fails) throw Object.assign(new Error("the emit fails"), { name: options.emitAdmission.fails });
  };
  const sessionId = "session-1";
  const host = { taskId: "task-1", runId: "run-1", workspaceLabel: "w" };
  let security;
  let made;
  try {
    security = createWorkspaceHookRuntimeSecurity({
      appVersion: options.appVersion, logger, projectConfigPath: explicit, policy: options.policy,
      policyProvider: options.provider ? new InMemoryWorkspaceHookPolicyProvider(options.provider) : undefined,
      reviewHost: options.host ? host : undefined, workspaceHookTrustEnabled: options.trust, runtimeRoot, sessionId, snapshot,
      userConfigPath, workingDirectory, homeDir,
      ...(options.emitReview === false ? {} : { emitReviewEvent }), ...(options.emitAdmission === false ? {} : { emitAdmissionEvent }),
    });
    made = security ? "security" : "none";
  } catch (error) {
    made = { throws: error.name };
  }
  const target = () => (requests.length ? toWorkspaceHookReviewTarget(requests.at(-1)) : {
    sessionId, ...host, workspaceLabel: undefined, workspaceIdentity: snapshot.workspaceIdentity, bundleDigest: snapshot.bundleDigest,
    reviewFlowId: "flow", generation: 1, interactionId: "interaction",
  });
  const DO = {
    activate: ({ source }) => security.admission.activate(source),
    dispatch: ({ item }) => {
      const { reviewItemId, hookDeclarationDigest } = snapshot.hooks[item];
      return security.admission.evaluateDispatch({ reviewItemId, hookDeclarationDigest });
    },
    write: ({ store, userConfig }) => {
      if (store !== undefined) write(storePath, store);
      if (userConfig !== undefined) write(userConfigPath, userConfig);
    },
    reload: () => security.reloadTrust(),
    request: () => security.requestReview({ workspaceIdentity: snapshot.workspaceIdentity, bundleDigest: snapshot.bundleDigest }),
    respond: ({ items }) => security.respond(target(), { action: "trust_selected", reviewItemIds: items }),
    toggle: ({ item, enabled }) => security.toggle(target(), snapshot.hooks[item].reviewItemId, enabled),
    revoke: ({ items }) => security.revoke(target(), items),
    revokeCurrent: ({ digests }) => security.revokeCurrent({
      sessionId, workspaceIdentity: snapshot.workspaceIdentity, bundleDigest: security.admission.getCurrentSnapshot().bundleDigest, hookDeclarationDigests: digests,
    }),
  };
  for (const step of steps) {
    let end;
    try {
      end = { answer: (await DO[step.do](step)) ?? null };
    } catch (error) {
      end = { throws: { name: error.name, message: error.message } };
    }
    await new Promise((resolve) => { setImmediate(resolve); });
    tell(end);
  }
  await new Promise((resolve) => { setTimeout(resolve, 50); });
  const directory = path.dirname(storePath);
  const isDirectory = fs.existsSync(directory) && fs.statSync(directory).isDirectory();
  const others = isDirectory ? fs.readdirSync(directory).filter((file) => file !== path.basename(storePath)) : [];
  const text = isDirectory && fs.existsSync(storePath) ? fs.readFileSync(storePath, "utf8") : null;
  const read = (value) => { try { return JSON.parse(value); } catch { return value; } };
  const project = Object.fromEntries(Object.keys(files.project ?? {}).map((file) => [file, fs.readFileSync(path.join(workingDirectory, file), "utf8")]));
  const after = masked({ store: read(text), beside: others.length, project });
  const row = JSON.stringify({ case: name, node: process.version, options, files, ...(options.real || options.none ? {} : { snapshot }), steps, made, log, after });
  LOG.push(row.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
}
const escapes = new Set(LOG.flatMap((line) => line.match(/.{0,30}\\u[0-9a-f]{4}/g) ?? []));
if (only.length) for (const found of [...escapes].slice(0, 5)) console.log("escaped:", found);
if (LOG.some((line) => /[^\x20-\x7e]/.test(line))) throw new Error("a character that is not ASCII");
if (LOG.some((line) => line.includes(ROOT) || line.includes(process.env.HOME))) throw new Error("a path of this machine");
if (only.length) {
  for (const line of LOG) {
    const row = JSON.parse(line);
    console.log(row.case, JSON.stringify(row.made), "beside", row.after.beside, "store", typeof row.after.store);
    for (const entry of row.log) {
      const kind = Object.keys(entry)[0];
      const short = entry.level ? `${entry.message} ${entry.context?.event} ${entry.context?.errorType ?? ""}` : JSON.stringify(entry[kind]);
      console.log(" ", kind, short.slice(0, 160));
    }
  }
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
// The limit of an open review would hold the process for ten minutes.
process.exit(0);
