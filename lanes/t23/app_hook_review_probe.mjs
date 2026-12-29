// Lane t23 run 58, the fifteenth step: the five hook members of the app object, lines 937 to 1009 of
// the ORIGINAL's bootstrap/src/app/create-app.ts. The compiled file is loaded with one more export:
// its own text of the range, wrapped as a function of the one local it closes over. The app is not
// opened; the security is a double that records its arguments and answers what the case says.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/app_hook_review_probe.mjs
// With the argument "small" it prints fields of the first cases and writes nothing.
// node 26.15.0; 24.14.0 is not measured (no row holds an error text of the engine).
// One JSON object per case, in app_hook_review_probe.out:
//   { case, call, input, security, out, calls }
//   security: null is a workspace without hooks; { answer } is what the double answers; { error } is
//             a failure of the double, [name, message].
//   out:      { value } or { error: [name, message] }; the reload's nothing is null.
//   calls:    [method, ...arguments] in the order of the calls, keys in the order they were handed.
import { readFileSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const MARKS = [
  "            respondWorkspaceHookReview: (input) => ",
  "            setModelIoFullRetentionEnabled: (enabled) => ",
];
registerHooks({
  load(url, context, next) {
    if (!url.endsWith("/bootstrap/dist/app/create-app.js")) return next(url, context);
    const source = readFileSync(fileURLToPath(url), "utf8");
    const at = MARKS.map((mark) => {
      if (source.split(mark).length !== 2) throw new Error(`a mark does not stand once: ${mark}`);
      return source.indexOf(mark);
    });
    if (at[1] <= at[0]) throw new Error("the marks are out of order");
    return {
      format: "module", shortCircuit: true,
      source: `${source}\nexport const PROBE = (workspaceHookRuntimeSecurity) => ({\n${source.slice(at[0], at[1])}});\n`,
    };
  },
});
const { PROBE } = await import("../../../ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist/app/create-app.js");

const rows = [];
const run = async (name, call, input, security) => {
  const calls = [];
  const method = (key) => (...args) => {
    calls.push([key, ...args]);
    return security.error
      ? Promise.reject(Object.assign(new Error(security.error[1]), { name: security.error[0] }))
      : Promise.resolve(security.answer ?? undefined);
  };
  const double = security === null ? undefined : Object.fromEntries(
    ["respond", "toggle", "revoke", "revokeCurrent", "requestReview", "reloadTrust"].map((key) => [key, method(key)]),
  );
  let out;
  try {
    out = { value: (await PROBE(double)[call](input)) ?? null };
  } catch (error) {
    out = { error: [error.name, error.message] };
  }
  rows.push({ case: name, call, input: input ?? null, security, out, calls });
};

const TARGET = {
  sessionId: "sess_a", taskId: "task_a", runId: "run_a", workspaceIdentity: "work_a",
  bundleDigest: "bundle_a", reviewFlowId: "flow_a", generation: 3, interactionId: "inter_a",
};
const CURRENT = { sessionId: "sess_a", workspaceIdentity: "work_a", bundleDigest: "bundle_a" };
const REQUEST = {
  kind: "workspaceHookReview", reviewFlowId: "flow_b", generation: 4, interactionId: "inter_b",
  sessionId: "sess_a", taskId: "task_a", runId: "run_a", workspaceIdentity: "work_a", workspaceLabel: "work",
  bundleDigest: "bundle_b", createdAt: 5, deadlineAt: 6, sourceFiles: [],
  summary: { eventCount: 0, hookCount: 0, pendingCount: 0 }, items: [], warningCode: "workspace_hooks_execute_code",
};
const accepted = { accepted: true, reviewItemIds: ["item_b", "item_a"] };
const members = [
  ["respond", "respondWorkspaceHookReview", { ...TARGET, decision: { action: "trust_selected", reviewItemIds: ["item_b", "item_a"] } }, accepted],
  ["toggle", "toggleWorkspaceHookReviewItem", { ...TARGET, reviewItemId: "item_a", enabled: false }, { ...accepted, request: REQUEST }],
  ["revoke", "revokeWorkspaceHookTrust", { ...TARGET, reviewItemIds: ["item_b", "item_a"] }, accepted],
  ["revoke current", "revokeWorkspaceHookTrust", { ...CURRENT, hookDeclarationDigests: ["digest_b", "digest_a"] }, accepted],
  ["request", "requestWorkspaceHookReview", CURRENT, accepted],
];
for (const [name, call, input, answer] of members) {
  await run(`${name}, no security`, call, input, null);
  await run(`${name}, answered`, call, input, { answer });
  await run(`${name}, a remote session`, call, { ...input, remoteSessionId: "remote_a" }, { answer });
  await run(`${name}, an empty remote session`, call, { ...input, remoteSessionId: "" }, { answer });
  await run(`${name}, a further field`, call, { ...input, further: "x" }, { answer });
  await run(`${name}, refused`, call, input, { answer: { accepted: false, reasonCode: "workspace_hooks_review_superseded" } });
  await run(`${name}, fails`, call, input, { error: ["StoreError", "the store is locked"] });
}
await run("toggle, answered without a request, enabled", "toggleWorkspaceHookReviewItem", { ...TARGET, reviewItemId: "item_b", enabled: true }, { answer: accepted });
await run("reload, no security", "reloadWorkspaceHookTrust", undefined, null);
await run("reload, answered", "reloadWorkspaceHookTrust", undefined, { answer: null });
await run("reload, fails", "reloadWorkspaceHookTrust", undefined, { error: ["StoreError", "the store is locked"] });

const summary = { node: process.version, rows: rows.length, errors: rows.filter((row) => row.out.error).length, asked: rows.filter((row) => row.calls.length === 1).length };
if (process.argv[2] === "small") {
  const fields = rows.slice(0, 7).map((row) => [row.case, row.calls.map((call) => call[0]), Object.keys(row.calls[0]?.[1] ?? {}).length, Object.keys(row.out)[0]]);
  console.log(JSON.stringify({ ...summary, fields }));
} else {
  const record = rows.map((row) => JSON.stringify(row)).join("\n") + "\n";
  if (/home|1TB|NVMe/.test(record)) throw new Error("a fact of the machine stands in the record");
  if (/[^\x0a\x20-\x7e]/.test(record)) throw new Error("the record is not ASCII");
  writeFileSync(fileURLToPath(new URL("app_hook_review_probe.out", import.meta.url)), record);
  console.log(JSON.stringify({ ...summary, bytes: record.length }));
}
