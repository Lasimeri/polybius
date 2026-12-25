// Lane t23 run 36, item 2: lines 313 to 358 of the ORIGINAL's bootstrap/src/app/create-app.ts: the security of
// the workspace's hooks, and the two emits that reach the runtime once there is one. The compiled file is
// loaded as it is but for two marks: a call before `let runtime;` and one before `const permissionService`, the
// first statement after the range, which gets the security and a way to set `runtime`.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/app_hook_security_probe.mjs [case ...]
// With names of cases it prints fields of those rows and writes nothing. The record is taken once, under real
// node, the runtime of the original.
// One JSON object per case:
//   { case, node, files, options, steps, made, log, after }
//   files:   path -> text below SCRATCH; the working directory is SCRATCH/w, the user's configuration user/config.json.
//   options: trust, host (true), policy, provider (the policy of a provider that is handed in), explicit (the
//            project configuration, below SCRATCH), version: the members of the original's options.
//   steps:   { do: "runtime" }: from now on there is one | "activate" | "request" | { do: "dispatch", item } |
//            { do: "respond", item } | { do: "toggle", item, enabled } | "reload"; `item` is a place in the snapshot.
//   made:    "security", "none" (undefined), or { throws: name } of createZCodeApp.
//   log:     from the first mark on: { level, message, context } (of an error line { level, message, error, keys }: the
//            error's name and the names of the context's members) | { append: { type, sessionId, turnId, traceId,
//            payload } } of the runtime | { answer } | { throws: { name, message } }; every step ends with one.
//   after:   { store, project }: the trust store read as JSON (null without one), and each file below w.
// Masked: <id> a random UUID, <digest> twelve or more hexadecimal digits, <time> a member whose name ends in At.
// ASCII. The probe deletes nothing: raise RUN to record again.
import fs from "node:fs";
import { registerHooks } from "node:module";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const PACKAGES = `${BUILD}/apps/zcode-cli/packages`;
const TEMPORARY = "/path/to/polybius-dev/target/t23/probe-scratch";
const only = process.argv.slice(2);
const RUN = only.length ? `small-${Date.now()}` : "1";
const SCRATCH = `${TEMPORARY}/app-hook-security-${RUN}`;
const OUT = fileURLToPath(new URL("./app_hook_security_probe.out", import.meta.url));
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== TEMPORARY) throw new Error("TMPDIR is not the scratch folder");
if (fs.existsSync(SCRATCH) || (!only.length && fs.existsSync(OUT))) throw new Error("the record exists: raise RUN");

await import("./node_ts_hooks.mjs");
let marks = 0;
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const first = "        let runtime;\n";
    const last = "        const permissionService = new PermissionService({";
    const source = fs.readFileSync(fileURLToPath(url), "utf8");
    marks = source.split(first).length + source.split(last).length - 2;
    return {
      format: "module", shortCircuit: true,
      source: source.replace(first, () => `globalThis.BEFORE();\n${first}`)
        .replace(last, () => `if (await globalThis.AFTER(workspaceHookRuntimeSecurity, (given) => { runtime = given; })) return {};\n${last}`),
    };
  },
});
const { createZCodeApp } = await import(`${PACKAGES}/bootstrap/dist/app/create-app.js`);
if (marks !== 2) throw new Error(`the marks were found ${marks} times`);
const { toWorkspaceHookReviewTarget } = await import(`${PACKAGES}/bootstrap/dist/app/workspace-hook-review-request.js`);
const { InMemoryWorkspaceHookPolicyProvider } = await import(`${PACKAGES}/core/dist/hooks/workspace-hook-policy.js`);
const schema = await import(`${BUILD}/packages/provider/dist/config/schema.js`);
const { ProviderConfigResolver } = await import(`${BUILD}/packages/provider/dist/resolver.js`);
const { ProviderRegistry } = await import(`${BUILD}/packages/provider/dist/registry.js`);
globalThis.fetch = () => { throw new Error("no network"); };
const providerRegistry = new ProviderRegistry(new ProviderConfigResolver().resolve({
  zcodeBuiltinProviders: schema.parseProviderConfigMap([]),
  personalProviders: schema.parsePersonalProviderConfigMap({ providerRules: [] }),
  zcodeBuiltinModelRules: schema.parseZCodeBuiltinModelConfigRules({ modelRules: [], modelApiRules: [], providerSiteRules: [], templateModelRules: [], builtinProviderModelRules: [] }),
  personalModels: schema.parsePersonalModelConfigRules({ providerModelRules: [], manualProviderModelRules: [] }),
  accountProviders: schema.parseProviderConfigMap([]),
}).registryProviders);

const json = (value) => JSON.stringify(value);
const hooks = (...commands) => ({ hooks: { enabled: true, events: { SessionStart: [{ hooks: commands.map((command) => ({ type: "command", command })) }] } } });
const user = (more = {}) => ({ "user/config.json": json({ storage: { dir: "SCRATCH/store" }, ...more }) });
const project = { "w/.zcode/config.json": json(hooks("echo one", "echo two")) };
const plain = { ...user(), ...project };
const step = (name, more = {}) => ({ do: name, ...more });
const [runtime, activate, request, reload] = ["runtime", "activate", "request", "reload"].map((name) => step(name));
const respond = (item) => step("respond", { item });
const dispatch = (item) => step("dispatch", { item });
const toggle = (item, enabled) => step("toggle", { item, enabled });
const all = [runtime, activate, request, respond(0), dispatch(0), dispatch(1), toggle(1, false), reload];
const cases = {
  "no-hooks": { files: user(), options: { trust: true, host: true } },
  "trust-not-given": { files: plain, options: { host: true }, steps: [runtime, activate, request] },
  "no-host": { files: plain, options: { trust: true }, steps: [runtime, activate, request, dispatch(0)] },
  "no-runtime-yet": { files: plain, options: { trust: true, host: true }, steps: [activate, request, runtime, activate] },
  "the-whole-way": { files: plain, options: { trust: true, host: true, version: "1.2.3" }, steps: all },
  "without-a-version": { files: plain, options: { trust: true, host: true }, steps: [runtime, activate, request, respond(1)] },
  "roots-of-the-user": {
    files: { ...user({ hooks: { enabled: true, timeoutMs: 5000, maxOutputBytes: 1000 } }), ...project }, options: { trust: true, host: true },
    steps: [runtime, activate, request, toggle(0, false)],
  },
  "an-explicit-configuration": {
    files: { ...plain, "w/own.json": json(hooks("echo own")) }, options: { trust: true, host: true, explicit: "w/own.json" },
    steps: [runtime, activate, request, toggle(0, false), toggle(1, false)],
  },
  "a-policy": { files: plain, options: { trust: true, host: true, policy: { mode: "deny", reason: "company policy", policyRevision: "p1" } }, steps: [runtime, activate, dispatch(0), request] },
  "a-provider-before-a-policy": {
    files: plain, options: { trust: true, host: true, policy: { mode: "deny", reason: "company policy", policyRevision: "p1" }, provider: { mode: "user_decides", policyRevision: "p2" } },
    steps: [runtime, activate, request],
  },
  "a-policy-that-is-none": { files: plain, options: { trust: true, host: true, policy: { mode: "user_decides", policyRevision: " " } } },
};

let log = [];
let mask = (value) => value;
const tell = (entry) => void log.push(mask(JSON.parse(json(entry))));
const line = (level) => (message, context) => tell({ level, message, context });
const logger = {
  debug: line("debug"), info: line("info"), warn: line("warn"),
  error: (message, error, context) => tell({ level: "error", message, error: error?.name, keys: Object.keys(context ?? {}).sort() }),
  child: () => logger,
};
const HERE = process.cwd();
const ARGV1 = process.argv[1];
const LOG = [];
for (const name of only.length ? only : Object.keys(cases)) {
  const { files, options, steps = [] } = cases[name];
  const place = join(SCRATCH, name);
  const work = join(place, "w");
  fs.mkdirSync(join(work, ".git"), { recursive: true });
  for (const [path, text] of Object.entries({ "entry/main.js": "", ...files })) {
    fs.mkdirSync(dirname(join(place, path)), { recursive: true });
    fs.writeFileSync(join(place, path), text.replaceAll("SCRATCH", place));
  }
  mask = (value, key = "") => {
    if (Array.isArray(value)) return value.map((item) => mask(item));
    if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, mask(item, key)]));
    if (/At$/.test(key)) return "<time>";
    if (typeof value !== "string") return value;
    return value.replaceAll(place, "SCRATCH").replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, "<id>").replace(/[0-9a-f]{12,}/g, "<digest>");
  };
  process.chdir(place);
  process.argv[1] = join(place, "entry/main.js");
  let made;
  globalThis.BEFORE = () => { log = []; };
  globalThis.AFTER = async (security, setRuntime) => {
    made = security ? "security" : "none";
    const requests = [];
    const recorder = {
      appendEvent: async ({ type, sessionId, turnId, traceId, payload }) => {
        if (payload.request) requests.push(payload.request);
        tell({ append: { type, sessionId, turnId, traceId, payload } });
      },
    };
    const { workspaceIdentity, bundleDigest, hooks } = security?.snapshot ?? {};
    const target = () => toWorkspaceHookReviewTarget(requests.at(-1));
    const DO = {
      runtime: () => setRuntime(recorder),
      activate: () => security.admission.activate("startup"),
      dispatch: ({ item }) => security.admission.evaluateDispatch({ reviewItemId: hooks[item].reviewItemId, hookDeclarationDigest: hooks[item].hookDeclarationDigest }),
      request: () => security.requestReview({ workspaceIdentity, bundleDigest }),
      respond: ({ item }) => security.respond(target(), { action: "trust_selected", reviewItemIds: [hooks[item].reviewItemId] }),
      toggle: ({ item, enabled }) => security.toggle(target(), hooks[item].reviewItemId, enabled),
      reload: () => security.reloadTrust(),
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
    return true;
  };
  const host = { taskId: "task-1", runId: "run-1", workspaceLabel: "w" };
  try {
    await createZCodeApp({
      sessionId: "sess_a", traceContext: { traceId: "trace_a", spanId: "span_a", sessionId: "sess_a" }, env: {}, providerRegistry,
      loggerFactory: { createLogger: () => logger }, sessionStore: {}, userConfigPath: join(place, "user/config.json"),
      runtimeConfig: { workingDirectory: work }, version: options.version,
      projectConfigPath: options.explicit ? join(place, options.explicit) : undefined,
      workspaceHookPolicy: options.policy, workspaceHookTrustEnabled: options.trust,
      workspaceHookPolicyProvider: options.provider ? new InMemoryWorkspaceHookPolicyProvider(options.provider) : undefined,
      workspaceHookReviewHost: options.host ? host : undefined,
    });
  } catch (error) {
    if (made) throw error;
    made = { throws: error.name };
  }
  process.chdir(HERE);
  process.argv[1] = ARGV1;
  const storePath = join(place, "store/security/workspace-hook-trust-v1.json");
  const store = fs.existsSync(storePath) ? JSON.parse(fs.readFileSync(storePath, "utf8")) : null;
  const found = fs.readdirSync(work, { recursive: true, withFileTypes: true }).filter((it) => it.isFile());
  const texts = found.map((it) => join(it.parentPath, it.name)).sort().map((file) => [relative(work, file), fs.readFileSync(file, "utf8")]);
  const after = mask({ store, project: Object.fromEntries(texts) });
  const row = json({ case: name, node: process.version, files, options, steps, made, log, after });
  LOG.push(row.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
  if (/\/(media|home|usr)\//.test(row)) throw new Error(`${name}: a path of this machine`);
}
if (only.length) {
  for (const text of LOG) {
    const row = JSON.parse(text);
    console.log(row.case, json(row.made), "store", row.after.store?.records?.length, "files", Object.keys(row.after.project).join(" "));
    for (const entry of row.log) {
      const kind = Object.keys(entry)[0];
      const short = entry.level ? `${entry.message} ${entry.context?.event} ${entry.error ?? ""} ${entry.keys ?? ""}`
        : entry.append ? `${entry.append.type} ${entry.append.sessionId} ${entry.append.turnId} ${entry.append.traceId}` : json(entry[kind]);
      console.log(" ", kind, short.slice(0, 180));
    }
  }
} else {
  fs.writeFileSync(OUT, `${LOG.join("\n")}\n`);
  console.log(`${LOG.length} rows`);
}
process.exit(0);
