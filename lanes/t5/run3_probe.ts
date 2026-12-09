// Prints what the original answers for the values pinned in the third run of lane t5:
// agent/runtime_input_presentation.rs, agent/compact_session.rs.
// Run from lanes/t5/scratch: ../../../x js /path/to/polybius-dev/Rust-Port/lanes/t5/run3_probe.ts
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const { runtimeInputMetadata } = await import(`${SRC}/agent/runtime-input-presentation.ts`);
const cs = await import(`${SRC}/agent/compact-session.ts`);

const out = (section: string, value: unknown) => console.log(`${section}\t${JSON.stringify(value)}`);

for (const value of ["user_steer", "coordinator_input", "bogus", 17, null]) {
  out(`runtimeInputMetadata ${JSON.stringify(value)}`, runtimeInputMetadata(value) ?? null);
}

// The session fixture (the Rust test builds the same JSON).
const tokens = { input: 10, output: 5, reasoning: 1, cache: { read: 2, write: 3 }, total: 21 };
const user = (id: string, extra: Record<string, unknown> = {}) => ({
  info: { id, sessionID: "s", role: "user", time: { created: 1 }, agent: "build", ...extra },
  parts: [] as unknown[],
});
const assistant = (id: string, extra: Record<string, unknown> = {}) => ({
  info: {
    id, sessionID: "s", role: "assistant", time: { created: 1 }, parentID: "m0", mode: "build",
    agent: "build", path: { cwd: "/w", root: "/w" }, cost: 0, tokens, ...extra,
  },
  parts: [] as unknown[],
});
const hidden = {
  origin: "agent_runtime", kind: "user_prompt", uiVisibility: "hidden",
  providerVisibility: "hidden", transcriptVisibility: "hidden",
};
const compaction = (id: string, segment: Record<string, string> | undefined, timelineStatus?: string) => ({
  id: `p_${id}`, sessionID: "s", messageID: id, type: "compaction", auto: true,
  ...(timelineStatus ? { timelineStatus } : {}),
  compactBoundary: {
    boundaryId: "b1", trigger: "auto", preCompactTokenCount: 100, summarizedMessageCount: 4,
    summaryMessageIds: [], traceId: "t1", ...(segment ? { preservedSegment: segment } : {}),
  },
});
const session = (segment: Record<string, string> | undefined) => {
  const boundary = user("m5");
  boundary.parts.push(compaction("m5", segment));
  return [
    user("m0"), assistant("m1"), assistant("m2", { error: { name: "APIError" } }),
    user("m3", { semantics: hidden }), user("m4"), boundary, user("m6"), user("m7"),
  ];
};
const ids = (messages: any[]) => messages.map((message) => message.info.id);
const cases: [string, Record<string, string> | undefined][] = [
  ["anchored", { headMessageId: "m0", anchorMessageId: "m6", tailMessageId: "m4" }],
  ["anchor_missing", { headMessageId: "m0", anchorMessageId: "mX", tailMessageId: "m4" }],
  ["tail_before_head", { headMessageId: "m4", anchorMessageId: "m6", tailMessageId: "m1" }],
  ["tail_at_boundary", { headMessageId: "m0", anchorMessageId: "m6", tailMessageId: "m5" }],
  ["no_segment", undefined],
];
for (const [name, segment] of cases) {
  const messages = session(segment);
  out(`active ${name} true`, ids(cs.compactActiveSessionMessages(messages, 5, true)));
  out(`active ${name} false`, ids(cs.compactActiveSessionMessages(messages, 5, false)));
  out(`preserved ${name}`, ids(cs.compactPreservedSegmentMessages(messages, 5)));
}
const preserved = cs.compactPreservedSegmentMessages(session(cases[0]![1]), 5);
out("preserved assistant tokens", preserved.find((m: any) => m.info.role === "assistant")?.info.tokens);
out("preservable", session(undefined).map((m: any) => cs.isCompactPreservableSessionMessage(m)));
out("boundary of m5", cs.compactBoundaryFromMessage(session(undefined)[5])?.boundaryId ?? null);
const parts = [
  compaction("m9", undefined),
  compaction("m9", undefined, "completed"),
  { ...compaction("m9", undefined, "completed"), compactBoundary: undefined },
  { ...compaction("m9", undefined), compactBoundary: undefined },
  { id: "p_t", sessionID: "s", messageID: "m9", type: "text", text: "hi" },
];
out("activeBoundaryPart", parts.map((part) => cs.isActiveCompactionBoundaryPart(part)));

// tool/executor/events.ts: every event without its random id and its timestamp.
const ev = await import(`${SRC}/tool/executor/events.ts`);
const emitted: any[] = [];
const warnings: any[] = [];
const deps: any = {
  sessionId: "s1",
  turnId: "t-deps",
  emitEvent: async (event: any) => { emitted.push(event); },
  sessionModePort: { supportsPermissionFullAccess: () => true },
  logger: { warn: (message: string, context: any) => warnings.push({ message, context }) },
};
const call = { id: "call_1", name: "Write", input: { file_path: "/w/a.txt", content: "x".repeat(250) } };
const trace = { traceId: "tr1", spanId: "sp1", sessionId: "s1", turnId: "t-trace" };
const traceNoTurn = { traceId: "tr2", spanId: "sp2" };
await ev.emitToolCallStarted(deps, call, trace, "t-arg", 1700000000123, undefined, { readOnly: false, sideEffectScope: "workspace" });
await ev.emitToolCallStarted(deps, call, trace, undefined, 1700000000123);
const serialization = { content: "done", originalBytes: 4, returnedBytes: 4, truncated: false, budgetStrategy: "inline" };
await ev.emitToolCallResult(deps, call, trace, "t-arg", serialization, 17, undefined, undefined, undefined, "plug");
await ev.emitToolCallResult(deps, call, trace, "t-arg", { ...serialization, artifactPath: "/a/b", truncated: true, budgetStrategy: "artifact" }, 18, undefined, undefined, undefined, "");
await ev.emitToolCallError(deps, "call_1", trace, undefined, { type: "tool_execution_failed", message: "boom", code: "E1" });
await ev.emitSkippedToolError(deps, { toolCallId: "call_2", toolName: "Read", success: false, output: null, error: { type: "skipped", message: "blocked" }, durationMs: 0, startedAt: new Date(), completedAt: new Date() }, traceNoTurn);
await ev.emitPermissionRequested(deps, call, call.input, "req_1", "medium", undefined, [], trace);
await ev.emitPermissionRequested(deps, call, call.input, "req_2", "high", "why", [], traceNoTurn, { approvalMode: "user-once", optionsPolicy: undefined });
await ev.emitPermissionResolved(deps, call, "req_1", { decision: "allow", reason: "ok", modifiedInput: { a: 1 } }, trace);
await ev.emitPermissionResolved(deps, call, "req_2", { decision: "deny" }, traceNoTurn);
await ev.emitPermissionDenied(deps, call, undefined, trace);
await ev.emitPermissionDenied(deps, call, "nope", traceNoTurn);
for (const event of emitted) {
  out(`event ${event.type}`, { sessionId: event.sessionId, turnId: event.turnId ?? null, traceId: event.traceId, sequenceNumber: event.sequenceNumber, payload: JSON.parse(JSON.stringify(event.payload)) });
}
out("skipped warning", warnings.map(({ message, context }) => ({ message, context })));
