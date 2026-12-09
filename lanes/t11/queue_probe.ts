// Probe (lane t11, first run): the private helpers of runtime/methods/runtime-command-queue.ts
// and prompt-admission.ts, cut out of the original's own source text and run as they are.
import { readFileSync } from "node:fs";

const root =
  "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/runtime/methods/";
const cut = (file: string, name: string) => {
  const source = readFileSync(root + file, "utf8");
  const start = source.indexOf(`function ${name}(`);
  const end = source.indexOf("\n}\n", start) + 2;
  // Strip the type annotations of the parameter list and the return type.
  const text = source.slice(start, end);
  const open = text.indexOf("(");
  const body = text.indexOf("{\n", open);
  const params = text.slice(open + 1, text.lastIndexOf(")", body)).split(",")
    .map((p) => p.trim().split(":")[0].trim()).filter((p) => p.length > 0 && p !== "this")
    .map((p) => (p.startsWith("{") || p.startsWith("}") || p.includes(";") ? "" : p))
    .filter((p) => p.length > 0);
  return `function ${name}(${params.join(", ")}) ${text.slice(body)}`;
};
// The same with the parameter list given (multi-line object types defeat the stripper).
const cutWith = (file: string, name: string, params: string) => {
  const source = readFileSync(root + file, "utf8");
  const start = source.indexOf(`function ${name}(`);
  const end = source.indexOf("\n}\n", start) + 2;
  const text = source.slice(start, end);
  return `function ${name}(${params}) ${text.slice(text.indexOf("{\n", text.indexOf("):")))}`;
};
const helpers = new Function(
  `${cut("runtime-command-queue.ts", "runtimeCommandInputId")}
${cut("runtime-command-queue.ts", "runtimeCommandAbortSignal")}
${cut("prompt-admission.ts", "admissionIntent")}
return { runtimeCommandInputId, runtimeCommandAbortSignal, admissionIntent };`,
)();
const signal = new AbortController().signal;
const commands = [
  ["prompt", { mode: "prompt", options: { inputId: "in_1", abortSignal: signal } }],
  ["prompt-none", { mode: "prompt", options: {} }],
  ["target", { mode: "target-continuation", options: { inputId: "in_2" } }],
  ["loop", { mode: "target-continuation-loop", options: { inputId: "in_3" } }],
  ["task-notification", { mode: "task-notification", taskId: "t" }],
] as const;
for (const [label, command] of commands) {
  console.log(label, String(helpers.runtimeCommandInputId(command)),
    helpers.runtimeCommandAbortSignal(command) !== undefined);
}
const intent = { requestedDelivery: "auto", admittedDelivery: "startNow", queuePosition: 2 };
console.log("admissionIntent guide", JSON.stringify(helpers.admissionIntent(intent, "guide")));
console.log("admissionIntent queue", JSON.stringify(helpers.admissionIntent(intent, "queue")));
console.log("admissionIntent none", String(helpers.admissionIntent(undefined, "queue")));

// The lease and the stop over a stand-in `this` holding only the fields they read.
const lease = new Function(
  `${cutWith("runtime-command-queue.ts", "acquireForegroundPromotionLease", "options")}
${cutWith("runtime-command-queue.ts", "stopActiveForegroundExecution", "options = {}")}
return { acquireForegroundPromotionLease, stopActiveForegroundExecution };`,
)();
const self = {
  foregroundPromotionLease: undefined,
  activeForegroundExecution: undefined,
  runtimeCommandDrainActive: false,
  runtimeCommandQueue: { hasPending: () => false },
  activeTurn: undefined,
  activeTurnStartReservation: undefined,
};
for (const leaseId of ["L1", "L2", "L1"]) {
  console.log("lease", leaseId, JSON.stringify(lease.acquireForegroundPromotionLease.call(self,
    { leaseId, mode: "idle-only", promotedInputId: "in_1" })));
}
console.log("stop idle", JSON.stringify(lease.stopActiveForegroundExecution.call(self)));
const busy = { ...self, foregroundPromotionLease: undefined, activeTurn: {} };
console.log("lease busy", JSON.stringify(lease.acquireForegroundPromotionLease.call(busy,
  { leaseId: "L3", mode: "idle-only", promotedInputId: "in_1" })));
const controller = new AbortController();
const active = { ...self, activeForegroundExecution: { controller, foregroundExecutionId: "c1",
  preserveQueueAutoDrainOnCancel: false } };
console.log("stop mismatch", JSON.stringify(lease.stopActiveForegroundExecution.call(active,
  { expectedForegroundExecutionId: "c2" })));
console.log("stop stopped", JSON.stringify(lease.stopActiveForegroundExecution.call(active,
  { preserveQueueAutoDrainOnCancel: true })),
  active.activeForegroundExecution.preserveQueueAutoDrainOnCancel,
  String(controller.signal.reason?.message));
console.log("stop again", JSON.stringify(lease.stopActiveForegroundExecution.call(active)));

// goal-state-reminder.ts
const goal = new Function(
  `${cutWith("goal-state-reminder.ts", "openGoalStateChangeReminderDeferral", "activeTurn")}
return { openGoalStateChangeReminderDeferral };`,
)();
for (const kind of ["regular", "compact", "rewind"]) {
  const turn = { kind, goalStateChangeReminderDeferralOpen: false };
  goal.openGoalStateChangeReminderDeferral(turn);
  console.log("openDeferral", kind, turn.goalStateChangeReminderDeferralOpen);
}
goal.openGoalStateChangeReminderDeferral(undefined);
console.log("openDeferral undefined no throw");
