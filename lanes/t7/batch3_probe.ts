// What the original answers for lane t7's hook helpers: hooks/output.ts (processHookOutput,
// mergeHookRunResult), hooks/runner-helpers.ts and hooks/session-mailbox.ts.
// Run from lanes/t7/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t7/batch3_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const out = await import(`${C}/hooks/output.ts`);
const helpers = await import(`${C}/hooks/runner-helpers.ts`);
const mailbox = await import(`${C}/hooks/session-mailbox.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

console.log("# processHookOutput");
const outputs: Array<[string, string, unknown]> = [
  ["void", "PreToolUse", undefined],
  ["continue false pre", "PreToolUse", { continue: false, reason: "r1" }],
  ["continue false post", "PostToolUse", { continue: false, stopReason: "s1", reason: "r1" }],
  ["continue false stop", "Stop", { continue: false, reason: "r" }],
  ["continue true stop", "Stop", { continue: true, reason: "again" }],
  ["approve pre", "PreToolUse", { decision: "approve" }],
  ["approve post", "PostToolUse", { decision: "approve" }],
  ["block permission", "PermissionRequest", { decision: "block", systemMessage: "sys" }],
  ["block stop", "Stop", { decision: "block", systemMessage: "sys", reason: "why" }],
  ["block prompt", "UserPromptSubmit", { decision: "block", reason: "no" }],
  ["contexts", "SessionStart", { additionalContext: "a", additional_context: "b", hookSpecificOutput: { hookEventName: "SessionStart", additionalContext: "c" } }],
  ["pre specific", "PreToolUse", { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: "ask", permissionDecisionReason: "pr", updatedInput: { x: 1 }, additionalContext: "ctx" } }],
  ["permission specific", "PermissionRequest", { hookSpecificOutput: { hookEventName: "PermissionRequest", decision: { behavior: "deny", message: "m" } } }],
];
for (const [label, event, output] of outputs) {
  show(label, out.processHookOutput(event, output));
}
try {
  out.processHookOutput("PreToolUse", { hookSpecificOutput: { hookEventName: "Stop" } });
} catch (error) {
  show("wrong event", [error.type, error.message, error.context, error.recoverable]);
}

console.log("# mergeHookRunResult");
const target = { additionalContexts: ["t"], stopReason: "old", permissionBehavior: "allow" };
out.mergeHookRunResult(target, { additionalContexts: ["n"], blockRequested: true });
show("block keeps reason", target);
out.mergeHookRunResult(target, { additionalContexts: [], preventContinuation: true });
show("prevent overwrites reason", target);
out.mergeHookRunResult(target, { additionalContexts: [], stopShouldContinue: false, stopReason: "stop", updatedInput: { y: 2 }, permissionRequestResult: { behavior: "allow" }, hookPermissionDecisionReason: "why", permissionBehavior: "ask" });
show("rest", target);
out.mergeHookRunResult(target, { additionalContexts: [], permissionBehavior: "deny" });
show("deny wins", target);
out.mergeHookRunResult(target, { additionalContexts: [], permissionBehavior: "allow" });
show("deny stays", target);

console.log("# runner helpers");
show("admission none", helpers.resolveHookRunAdmission({ callback: () => undefined, event: "Stop" }, { hookEventName: "Stop" }));
const warnings: unknown[] = [];
show(
  "admission throws",
  helpers.resolveHookRunAdmission(
    { admission: () => { throw new Error("gate broke"); }, callback: () => undefined, event: "Stop", source: "src" },
    { hookEventName: "Stop" },
    { warn: (message: string, context: unknown) => warnings.push([message, context]) },
  ),
);
show("admission warning", warnings);
show("matchers", [
  helpers.matchesAnyHookMatcher({}, "Write"),
  helpers.matchesAnyHookMatcher({ matchValues: ["Read"], matchValue: "Write" }, "Write"),
  helpers.matchesAnyHookMatcher({ matchValues: ["Read"] }, "Write"),
  helpers.matchesAnyHookMatcher({ matchValue: "Edit" }, undefined),
]);
const timeoutError = helpers.createHookTimeoutError(1500);
const cancelledError = helpers.createHookCancelledError();
show("timeout error", [timeoutError.type, timeoutError.message, timeoutError.recoverable]);
show("cancelled error", [cancelledError.type, cancelledError.message, cancelledError.recoverable]);
show("outcomes", [helpers.resolveHookFailureOutcome(timeoutError), helpers.resolveHookFailureOutcome(cancelledError), helpers.resolveHookFailureOutcome(new Error("x")), helpers.resolveHookFailureOutcome({ ...timeoutError, type: "tool_execution_failed" })]);
show("default descriptor", helpers.resolveHookDescriptor({ callback: () => undefined, event: "Stop", async: true }, 30000, { hookEventName: "Stop" }));
show("source descriptor", helpers.resolveHookDescriptor({ callback: () => undefined, event: "Stop", source: "builtin.x", timeoutMs: 5 }, 30000, { hookEventName: "Stop" }));

console.log("# session mailbox");
const drained = [
  { version: 1, messageId: "m\"1", fromSessionId: "s<2", toSessionId: "s1", content: "hello & bye", createdAt: "2026-01-01T00:00:00.000Z" },
  { version: 1, messageId: "m2", fromSessionId: "s3", toSessionId: "s1", content: "second", createdAt: "t&2" },
];
const enqueued: unknown[] = [];
const registrations = mailbox.createSessionMailboxHookRegistrations({
  mailbox: { drainUnread: async (input: unknown) => { enqueued.push(["drain", input]); return drained; } },
  sessionId: "s1",
  enqueuePendingInput: async (text: string, trace: unknown) => { enqueued.push([text, trace]); },
});
show("registrations", registrations.map((r: { event: string; descriptor: unknown; source: string }) => [r.event, r.descriptor, r.source]));
const base = { cwd: "/w", mode: "build", sessionId: "s1", timestamp: "2026-01-01T00:00:00.000Z", traceId: "t1", turnId: "u1" };
show("prompt", await registrations[0].callback({ ...base, hookEventName: "UserPromptSubmit", prompt: "p" }, { hookIndex: 0 }));
show("stop", await registrations[2].callback({ ...base, hookEventName: "Stop", responsePreview: "x", stopHookActive: false, toolCallCount: 0 }, { hookIndex: 0 }));
show("post", await registrations[1].callback({ ...base, hookEventName: "PostToolUse", toolCallId: "c", toolInput: {}, toolName: "Read", toolResponse: {}, toolResultPreview: "" }, { hookIndex: 0 }) ?? null);
show("enqueued", enqueued);
const empty = mailbox.createSessionMailboxHookRegistrations({ mailbox: { drainUnread: async () => [] }, sessionId: "s1" });
show("empty", (await empty[0].callback({ ...base, hookEventName: "UserPromptSubmit", prompt: "p" }, { hookIndex: 0 })) ?? null);
