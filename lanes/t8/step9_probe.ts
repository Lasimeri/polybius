// Lane t8, fourth brief step 1: runtime-task/workflow-notification-copy.ts.
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const W = await import(`${R}/core/src/runtime-task/workflow-notification-copy.ts`);

const out = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

const stop = (providerStop: unknown) => W.formatWorkflowProviderStopError({ code: "ProviderStop", message: "plain <m>", providerStop }, "run-1");
out("stop_none", W.formatWorkflowProviderStopError({ code: "X", message: "plain <m>" }, "run-1"));
const full = { providerId: "acme", providerLabel: "Acme", modelId: "m-1", providerCode: "E42", subagent: "s-ref", subagentName: "Scout", phase: "plan", rawMessage: "raw <text>" };
for (const kind of ["auth", "not_configured", "model_unavailable", "invalid_request", "quota", "other"]) {
  out(`stop_${kind}_full`, stop({ kind, reason: "why", ...full }));
  out(`stop_${kind}_bare`, stop({ kind, reason: "why" }));
}
out("stop_quota_reset", stop({ kind: "quota", reason: "why", providerId: "acme", resetAt: 1767225600123 }));
out("stop_label_only", stop({ kind: "auth", reason: "why", providerLabel: "Acme", subagent: "s-ref" }));

out("stall_bare", W.formatWorkflowStallNotification({ runLabel: "Run <A>", runId: "r&1", sinceMs: 29_999.7 }));
out("stall_full", W.formatWorkflowStallNotification({ runLabel: "Run A", runId: "r1", sinceMs: 1_530_000, reason: "429 \"busy\"", cap: 3 }));

out("esc_bare", W.formatWorkflowEscalationNotification({ runLabel: "L", runId: "r1", qid: "q'1", actor: "Scout", question: "Why <now>?" }));
out("esc_ctx", W.formatWorkflowEscalationNotification({ runLabel: "L", runId: "r1", qid: "q1", actor: "Scout", question: "Q", context: "ctx & more" }));
out("esc_emptyctx", W.formatWorkflowEscalationNotification({ runLabel: "L", runId: "r1", qid: "q1", actor: "Scout", question: "Q", context: "" }));

const hole = { runLabel: "L", runId: "r1", holeId: "hole#1", name: "pick", type: "Verdict<A>" };
out("hole_bare", W.formatWorkflowHoleNotification(hole));
out("hole_full", W.formatWorkflowHoleNotification({ ...hole, prompt: "do it", draftPath: "/d/x.ts", line: 12, before: "a", after: "b" }));
out("hole_before", W.formatWorkflowHoleNotification({ ...hole, prompt: "", draftPath: "/d/x.ts", before: "a" }));
out("hole_after", W.formatWorkflowHoleNotification({ ...hole, line: 3, after: "b" }));

const q = (i: number, extra: Record<string, unknown> = {}) => ({ qid: `q${i}`, actor: `actor${i}`, question: `Question ${i}?`, askedAt: 1_000_000, ...extra });
const h = (i: number, extra: Record<string, unknown> = {}) => ({ siteId: `hole#${i}`, ordinal: 1, name: `h${i}`, type: "T", state: "waiting", ...extra });
const now = 1_000_000 + 7 * 60_000 + 0.9;
out("blocked_one_q", W.formatWorkflowBlockedNotification({ runLabel: "L", runId: "r1", ordinal: 1, total: 2, now, questions: [q(1, { actorName: "Scout", context: "c<1>" })], holes: [] }));
out("blocked_one_h", W.formatWorkflowBlockedNotification({ runLabel: "L", runId: "r1", ordinal: 2, total: 2, now, questions: [], holes: [h(1, { since: 1_000_000, line: 9 })], draftPath: "/d/x.ts" }));
out("blocked_mixed", W.formatWorkflowBlockedNotification({ runLabel: "L", runId: "r1", ordinal: 1, total: 3, now: 5, questions: [q(1, { askedAt: 10, context: "" })], holes: [h(1), h(2, { since: 2 })] }));
const many = Array.from({ length: 9 }, (_, i) => q(i, { askedAt: 1_000_000 - i * 60_000 }));
out("blocked_many", W.formatWorkflowBlockedNotification({ runLabel: "L", runId: "r1", ordinal: 1, total: 2, now, questions: many, holes: Array.from({ length: 9 }, (_, i) => h(i)) }));
const long = "x".repeat(2_500);
const longOut = W.formatWorkflowBlockedNotification({ runLabel: "L", runId: "r1", ordinal: 1, total: 2, now, questions: [q(1, { question: long, context: long })], holes: [] });
out("blocked_long_len", longOut.length);
out("blocked_long_text", longOut.split("\n").find((line: string) => line.includes("<text>"))?.length);
