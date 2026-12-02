// Prints what the original runtime helpers answer for the cases pinned in the tests of lane t6's
// batch 3 (attachment-artifacts, attachment-placeholder, attachment-path-reference, tool-result,
// steering, child-client-ports). Run from lanes/t6/scratch:
//   ../../../x js <absolute path of this file>
const H =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";
const artifacts = await import(`${H}/attachment-artifacts.ts`);
const placeholder = await import(`${H}/attachment-placeholder.ts`);
const pathRef = await import(`${H}/attachment-path-reference.ts`);
const toolResult = await import(`${H}/tool-result.ts`);
const steering = await import(`${H}/steering.ts`);
const childPorts = await import(`${H}/child-client-ports.ts`);

const out = (label: string, value: unknown) =>
  console.log(`${label} => ${value === undefined ? "undefined" : JSON.stringify(value)}`);
const tryOut = (label: string, f: () => unknown) => {
  try {
    out(label, f());
  } catch (error) {
    out(`${label} THROWS`, (error as Error).message);
  }
};

// attachment-artifacts
const trace = { traceId: "trace_1" };
out("persist existing", await artifacts.persistAttachmentDataUrl("data:image/png;base64,AA", 0, "image/png", {
  existingArtifactUri: "zcode-artifact://a/1", traceContext: trace,
}));
out("persist no store", await artifacts.persistAttachmentDataUrl("data:image/png;base64,AA", 0, "image/png", {
  sessionId: "ses_1", traceContext: trace,
}));
const writes: unknown[] = [];
const store = {
  async writeToolResultArtifact(request: unknown) {
    writes.push(request);
    return { id: "art_1", uri: "zcode-artifact://ses_1/art_1", bytes: 2, contentType: "text/plain", createdAt: new Date(0) };
  },
  async readToolResultArtifact(request: { uri: string }) {
    if (request.uri.endsWith("/bad")) throw new Error("missing");
    if (request.uri.endsWith("/text")) return { uri: request.uri, content: "plain", contentType: "text/plain", bytes: 5 };
    return { uri: request.uri, content: "data:image/png;base64,BB", contentType: "text/plain", bytes: 24 };
  },
};
out("persist store", await artifacts.persistAttachmentDataUrl("data:video/mp4;base64,AA", 2, "video/mp4", {
  artifactStore: store, sessionId: "ses_1", traceContext: trace, turnId: "turn_1",
}));
out("persist store request", writes[0]);
for (const attachment of [
  { type: "image" },
  { type: "image", content: "data:image/png;base64,AA" },
  { type: "image", content: "zcode-artifact://ses_1/ok" },
  { type: "image", content: "zcode-artifact://ses_1/text" },
  { type: "image", content: "zcode-artifact://ses_1/bad" },
  { type: "image", content: "/abs/a.png" },
]) {
  out(`readInline ${JSON.stringify(attachment)}`, await artifacts.readInlineAttachmentContent(attachment, { artifactStore: store, traceContext: trace }));
}
out("readInline no store", await artifacts.readInlineAttachmentContent({ type: "image", content: "zcode-artifact://ses_1/ok" }, { traceContext: trace }));
for (const attachment of [
  { type: "image", path: "/p/a.png", content: "data:x" },
  { type: "image" },
  { type: "image", content: "data:image/png;base64,AA" },
  { type: "image", content: "zcode-artifact://x" },
  { type: "image", path: "", content: "c" },
]) {
  out(`safeRef ${JSON.stringify(attachment)}`, artifacts.safeAttachmentOriginalRef(attachment));
}

// attachment-placeholder
for (const [attachment, options] of [
  [{ type: "image", content: "data:image/png;base64,AA" }, {}],
  [{ type: "pdf", content: "data:application/pdf;base64,AA" }, { filename: "a.pdf", sizeBytes: 9 }],
  [{ type: "pdf", path: "/d/a.pdf" }, {}],
  [{ type: "video", content: "zcode-artifact://v/1" }, { mime: "video/mp4" }],
  [{ type: "video", content: "data:video/mp4;base64,AA" }, {}],
  [{ type: "video" }, {}],
  [{ type: "file", path: "/d/a.txt", content: "body" }, {}],
  [{ type: "file" }, {}],
] as const) {
  out(`placeholder ${JSON.stringify(attachment)} ${JSON.stringify(options)}`,
    placeholder.resolvedPlaceholderAttachment(attachment, "PH", "E_CODE", options));
}

// attachment-path-reference
out("inlineText path", pathRef.resolvedInlineTextAttachment({ type: "file", path: "/d/notes.md", content: "héllo" }, 0));
out("inlineText none", pathRef.resolvedInlineTextAttachment({ type: "file" }, 3));
for (const reason of [
  "binary_file", "deferred_clipboard_text", "deferred_topic_history", "image_too_large",
  "pdf_too_large", "text_too_large", "video_too_large",
]) {
  out(`pathRef ${reason}`, pathRef.resolvedPathReferenceAttachment({ type: "file", path: "/d/x.bin" }, "x.bin", { reason }));
}
out("pathRef image", pathRef.resolvedPathReferenceAttachment({ type: "image", content: "data:image/png;base64,AA" }, "img", { reason: "image_too_large", filename: "i.png", sizeBytes: 5 }));
out("pathRef mime", pathRef.resolvedPathReferenceAttachment({ type: "file" }, "p", { reason: "binary_file", mime: "application/zip" }));
for (const p of ["a.TS", "a.ts.bak", "README", "x.Yml", "dir.md/file", "a.py", "a.rs", "a.tsx", "a.csv", "a.cJs"]) {
  out(`isTextLikePath ${p}`, pathRef.isTextLikePath(p));
}
for (const p of ["a.PDF", "a.json", "a.csv", "a.md", "a.MOV", "clip.webm", "a.mkv", "a.ts", "noext", "a.png", "dir.d/x.Json", "a.m4v"]) {
  out(`inferMime ${p}`, pathRef.inferAttachmentMimeFromPath(p));
}
for (const c of ["data:x", "zcode-artifact://y", "/p", "DATA:x"]) out(`isDataOrArtifactUrl ${c}`, pathRef.isDataOrArtifactUrl(c));

// tool-result
out("emptyTokenUsageInfo", toolResult.emptyTokenUsageInfo());
out("toTokenUsageInfo none", toolResult.toTokenUsageInfo());
out("toTokenUsageInfo full", toolResult.toTokenUsageInfo({ inputTokens: 1, outputTokens: 2, totalTokens: 3, reasoningTokens: 4, cacheReadTokens: 5, cacheWriteTokens: 6 }));
out("toTokenUsageInfo partial", toolResult.toTokenUsageInfo({ outputTokens: 7 }));
for (const input of [{ a: 1 }, [1, 2], "s", 3, null, true]) out(`toRecordInput ${JSON.stringify(input)}`, toolResult.toRecordInput(input));
const base = { toolCallId: "c1", toolName: "T", durationMs: 1, startedAt: new Date(0), completedAt: new Date(0) };
for (const r of [
  { ...base, success: true, output: "text", modelContent: "model" },
  { ...base, success: true, output: "text", modelContent: [{ type: "text", text: "a" }, { type: "text", text: "b" }] },
  { ...base, success: false, output: "out", error: { message: "boom" } },
  { ...base, success: false, output: "out", error: { message: "" } },
  { ...base, success: true, output: "plain" },
  { ...base, success: true, output: undefined },
  { ...base, success: true, output: { b: 1, a: [1, "x"] } },
  { ...base, success: true, output: null },
  { ...base, success: true, output: 2.5 },
]) {
  out(`stringify ${JSON.stringify(r.output)} ${JSON.stringify(r.modelContent)} ${r.error?.message ?? "-"}`, toolResult.stringifyToolResultOutput(r));
  out(`modelContent ${JSON.stringify(r.output)} ${JSON.stringify(r.modelContent)}`, toolResult.modelContentForToolResult(r));
}
for (const v of [{ a: 1 }, "s", 1.5, null, [1], undefined]) out(`stringifyForEstimation ${JSON.stringify(v)}`, toolResult.stringifyForEstimation(v));
for (const name of ["mcp__srv__tool", "mcp__srv__a__b", "mcp__srv", "mcp____t", "Read", "mcp__s__"]) {
  out(`parseMcpToolName ${name}`, toolResult.parseMcpToolName(name));
}
const schedule = { items: [], parallelGroups: [["a", "b"], ["c"]], executionOrder: ["a", "b", "c"] };
for (const id of ["a", "c", "z"]) out(`findParallelGroupIndex ${id}`, toolResult.findParallelGroupIndex(schedule, id));

// steering
out("MAX_TURN_STEER_INPUT_BYTES", steering.MAX_TURN_STEER_INPUT_BYTES);
for (const v of ["abc", "hé", "\u{1F600}", ""]) out(`measureUtf8Bytes ${JSON.stringify(v)}`, steering.measureUtf8Bytes(v));
for (const v of ["  a \n\t b  ", "x".repeat(200), "x".repeat(201), " a　b﻿", `${"y".repeat(199)}\u{1F600}z`]) {
  out(`previewInput ${JSON.stringify(v)}`, steering.previewInput(v));
}
out("findLatestUserMessageFromEnd", steering.findLatestUserMessageFromEnd([
  { role: "user", content: "a" }, { role: "assistant", content: "b" }, { role: "tool", content: "c" },
]));
out("findLatestUserMessageFromEnd none", steering.findLatestUserMessageFromEnd([{ role: "assistant", content: "b" }]));
const goal = {
  sessionID: "ses_parent", targetID: "tgt_1", objective: "o", summaryTitle: null, status: "active",
  tokenBudget: null, tokensUsed: 1, timeUsedSeconds: 2, activeInputId: "in_1",
  activeRunStartedAtMs: 5, activeRunLastSeenAtMs: 6, time: { created: 1, updated: 2 },
};
const userMessage = {
  id: "msg_u1", sessionID: "ses_parent", role: "user", time: { created: 1 }, agent: "build",
  anchor: {
    turnId: "turn_1", productTurnId: "pt_1", orderedMessageIds: ["msg_u1", "msg_x"],
    boundaryMessageId: "msg_u1",
    goalBoundary: { kind: "snapshot", target: goal, verificationEntryIds: ["ve_1", "ve_2"] },
  },
  metadata: { k: 1 },
};
const assistantMessage = {
  id: "msg_a1", sessionID: "ses_parent", role: "assistant", time: { created: 2 }, parentID: "msg_u1",
  mode: "build", agent: "build", path: { cwd: "/w", root: "/w" }, cost: 0,
  tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
};
const orphan = { ...assistantMessage, id: "msg_a2", parentID: "msg_gone" };
const forkOptions = {
  forkedSessionId: "ses_child",
  messageIdMap: new Map([["msg_u1", "msg_c1"], ["msg_a1", "msg_c2"]]),
  nextMessageId: "msg_c9",
  turnIdMap: new Map([["turn_1", "turn_c1"]]),
  productTurnIdMap: new Map([["pt_1", "pt_c1"]]),
  targetIdMap: new Map([["tgt_1", "tgt_c1"]]),
  verificationEntryIdMap: new Map([["ve_1", "ve_c1"]]),
};
out("fork user input", userMessage);
tryOut("fork user", () => steering.cloneMessageForFork(userMessage, forkOptions));
tryOut("fork user strict", () => steering.cloneMessageForFork(userMessage, { ...forkOptions, strictLocalReferences: true }));
out("fork assistant input", assistantMessage);
tryOut("fork assistant", () => steering.cloneMessageForFork(assistantMessage, forkOptions));
out("fork orphan input", orphan);
tryOut("fork orphan", () => steering.cloneMessageForFork(orphan, forkOptions));
tryOut("fork orphan strict", () => steering.cloneMessageForFork(orphan, { ...forkOptions, strictLocalReferences: true }));

const partBase = { id: "prt_1", sessionID: "ses_parent", messageID: "msg_a1" };
const timeline = {
  ...partBase, type: "timeline", display: "separator", anchorMessageId: "msg_gone", anchorTurnId: "turn_x",
  timelineType: "context_compaction", operationId: "op_1", trigger: "manual", summaryMessageId: "msg_u1",
};
const goalTimeline = {
  ...partBase, type: "timeline", display: "worklog", anchorMessageId: "msg_u1", anchorTurnId: "turn_1",
  timelineType: "goal_verification", targetId: "tgt_1", verificationId: "ver_1",
};
const compaction = {
  ...partBase, type: "compaction", auto: true, summaryMessageId: "msg_u1", tail_start_id: "msg_gone",
  compactBoundary: {
    boundaryId: "b_1", trigger: "auto", preCompactTokenCount: 10, summarizedMessageCount: 2,
    lastSummarizedMessageId: "msg_a1", summaryMessageIds: ["msg_u1", "msg_gone"],
    attachmentMessageIds: ["msg_a1"], hookResultMessageIds: ["msg_x"],
    preservedSegment: { headMessageId: "msg_u1", anchorMessageId: "msg_a1", tailMessageId: "msg_q" },
    traceId: "trace_1", turnId: "turn_1",
  },
};
const tool = {
  ...partBase, type: "tool", callID: "call_1", tool: "Read",
  state: {
    status: "completed", input: {}, output: "o", title: "t", metadata: {}, time: { start: 1, end: 2 },
    attachments: [{ id: "prt_f1", sessionID: "ses_parent", messageID: "msg_a1", type: "file", mime: "image/png", url: "u" }],
  },
};
const partOptions = {
  forkedSessionId: "ses_child", nextMessageId: "msg_c9", nextPartId: "prt_c1",
  partIdMap: new Map([["prt_f1", "prt_cf1"]]),
  messageIdMap: new Map([["msg_u1", "msg_c1"], ["msg_a1", "msg_c2"]]),
  turnIdMap: new Map([["turn_1", "turn_c1"]]),
  targetIdMap: new Map([["tgt_1", "tgt_c1"]]),
  verificationIdMap: new Map([["ver_1", "ver_c1"]]),
  toolCallIdMap: new Map([["call_1", "call_c1"]]),
};
for (const [label, part] of [["timeline", timeline], ["goalTimeline", goalTimeline], ["compaction", compaction], ["tool", tool]] as const) {
  out(`part ${label} input`, part);
  tryOut(`part ${label}`, () => steering.clonePartForFork(part, partOptions));
  tryOut(`part ${label} strict`, () => steering.clonePartForFork(part, { ...partOptions, strictLocalReferences: true }));
}
tryOut("part timeline no message map", () => steering.clonePartForFork(timeline, { forkedSessionId: "ses_child", nextMessageId: "msg_c9", nextPartId: "prt_c1" }));

// child-client-ports
const seen: unknown[] = [];
const parentHeaders = {
  refreshBeforeModelRequest(input: unknown) {
    seen.push(input);
    return Promise.resolve({ headersApplied: true });
  },
};
const derived = childPorts.deriveChildClientPorts({ providerRuntimeHeadersPort: parentHeaders }, {
  agentId: "agent_x", agentType: "explore", childSessionId: "ses_child", description: "d", parentSessionId: "ses_parent",
});
out("derived keys", Object.keys(derived));
out("derived should", derived.providerRuntimeHeadersPort?.shouldRefreshBeforeModelRequest?.({ providerId: "p", modelId: "m" }));
await derived.providerRuntimeHeadersPort?.refreshBeforeModelRequest({ sessionId: "ses_child", providerId: "p", modelId: "m", reason: "x", traceContext: trace });
out("derived refresh input", seen[0]);
out("derived empty keys", Object.keys(childPorts.deriveChildClientPorts({}, { agentId: "a", agentType: "t", childSessionId: "c", description: "d", parentSessionId: "p" })));
