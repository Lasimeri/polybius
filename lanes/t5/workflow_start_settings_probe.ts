// Probe (lane t5, twenty-first run): dynamic-workflow-run-start.ts and
// dynamic-workflow-run-settings.ts, the refusals before any port or file write.
import { startSavedWorkflowRun, boundedCompileDiagnostics } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-start.ts";
import { amendWorkflowRunSettings } from "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-settings.ts";

const idle = { workingDirectory: "no-such-dir/probe", hasActiveOrQueuedTurnWork: () => false } as never;
const busy = { workingDirectory: "no-such-dir/probe", hasActiveOrQueuedTurnWork: () => true } as never;
console.log("busy", JSON.stringify(await startSavedWorkflowRun.call(busy, { name: "flow" })));
console.log("invalid", JSON.stringify(await startSavedWorkflowRun.call(idle, { name: "Bad Name!" })));
console.log("missing_project", JSON.stringify(await startSavedWorkflowRun.call(idle, { name: "absent-flow", scope: "project" })));
console.log("diag", JSON.stringify(boundedCompileDiagnostics("H:", [{ code: 1, line: 2, column: 3, message: "m" }])));
const long = boundedCompileDiagnostics("H:", [{ code: 1, line: 1, column: 1, message: "x".repeat(2500) }]);
console.log("diag_long", long.length, JSON.stringify(long.slice(-3)));
console.log("settings_no_port", JSON.stringify(await amendWorkflowRunSettings.call({ sessionId: "s-own" } as never, { runId: "r1" })));
const port = { amend: async () => ({ ok: true }), getTask: async () => undefined };
console.log("settings_not_found", JSON.stringify(await amendWorkflowRunSettings.call({ sessionId: "s-own", dynamicWorkflowRunPort: port } as never, { runId: "r1" })));
const foreign = { amend: async () => ({ ok: true }), getTask: async () => ({ parentSessionId: "s-other" }) };
console.log("settings_foreign", JSON.stringify(await amendWorkflowRunSettings.call({ sessionId: "s-own", dynamicWorkflowRunPort: foreign } as never, { runId: "r1" })));
const done = { amend: async () => ({ ok: true }), getTask: async () => ({ parentSessionId: "s-own", runStatus: "completed" }) };
console.log("settings_completed", JSON.stringify(await amendWorkflowRunSettings.call({ sessionId: "s-own", dynamicWorkflowRunPort: done } as never, { runId: "r1" })));
const live = { amend: async () => ({ ok: true }), getTask: async () => ({ parentSessionId: "s-own", runStatus: "running" }) };
console.log("settings_unchanged", JSON.stringify(await amendWorkflowRunSettings.call({ sessionId: "s-own", dynamicWorkflowRunPort: live } as never, { runId: "r1" })));
