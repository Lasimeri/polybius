// Prints what the original runtime helpers answer for the cases pinned in the tests of lane t6's
// batch 1 (crates/zc-core/src/runtime/helpers). Run: ./x js lanes/t6/batch1_probe.ts
const H =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";
const data = await import(`${H}/data.ts`);
const project = await import(`${H}/project.ts`);
const dataUrl = await import(`${H}/attachment-data-url.ts`);
const pdf = await import(`${H}/attachment-pdf.ts`);
const video = await import(`${H}/attachment-video.ts`);
const quotes = await import(`${H}/conversation-quotes.ts`);
const anomaly = await import(`${H}/model-anomaly.ts`);
const business = await import(`${H}/provider-business-error.ts`);
const persistence = await import(`${H}/tool-result-media-persistence.ts`);

const out = (label: string, value: unknown) =>
  console.log(`${label} => ${value === undefined ? "undefined" : JSON.stringify(value)}`);

// data
const hunk = { oldStart: 1, oldLines: 2, newStart: 1, newLines: 3, lines: ["a", "b"] };
out("isRuntimeDiffHunk ok", data.isRuntimeDiffHunk(hunk));
out("isRuntimeDiffHunk bad line", data.isRuntimeDiffHunk({ ...hunk, lines: [1] }));
out("isRuntimeDiffHunk missing", data.isRuntimeDiffHunk({ oldStart: 1, oldLines: 2, newStart: 1, lines: [] }));
out("isRuntimeDiffHunk array", data.isRuntimeDiffHunk([hunk]));
out("isRuntimeDiffHunk null", data.isRuntimeDiffHunk(null));
out("objectKeys mixed", data.objectKeys({ b: 1, "10": 2, a: 3, "2": 4 }));
out("objectKeys array", data.objectKeys([5, 6]));
out("objectKeys string", data.objectKeys("str"));
out("objectKeys zero", data.objectKeys(0));
out("objectKeys null", data.objectKeys(null));
const many: Record<string, number> = {};
for (let i = 0; i < 25; i += 1) many[`k${i}`] = i;
out("objectKeys 25", data.objectKeys(many));
out("stringProperty", [data.stringProperty({ a: "x", b: 1 }, "a"), data.stringProperty({ a: "x", b: 1 }, "b")]);

// project
out("title spaces", project.titleFromInput("  hello \t\n  world \n"));
out("title empty", project.titleFromInput(" 　 "));
out("title 60", project.titleFromInput("a".repeat(60)));
out("title 61", project.titleFromInput("a".repeat(61)));
out("title wide", project.titleFromInput(String.fromCodePoint(0x4f60).repeat(70)));
out("slug path", project.slugify("/home/User/My Repo/x.y_z"));
out("slug dashes", project.slugify("---"));
out("slug unicode", project.slugify(String.fromCodePoint(0xc4) + "BC"));
out("slug sigma", project.slugify("A" + String.fromCodePoint(0x3a3) + "B"));
out("projectId", project.projectIdFromDirectory("/home/dev/My Repo"));
out("projectId long", project.projectIdFromDirectory("/" + "d".repeat(100)));

// attachment-data-url
for (const value of ["data:Image/PNG;base64,xx", "DATA:text/plain,hi", "data:,x", "nodata", "data:;base64,x", "data: Text/HTML ;charset=utf-8,x", "data:image/png"]) {
  out(`parseDataUrlHeader ${JSON.stringify(value)}`, dataUrl.parseDataUrlHeader(value));
}
for (const value of ["aGk=", "aGVsbG8=", "", "abc", "aGVsbG8hIQ=="]) {
  out(`base64PayloadByteLength ${JSON.stringify(value)}`, dataUrl.base64PayloadByteLength(value));
}
for (const value of ["", "aGk=", "aGk", "a=Gk", "aG=k", "====", "ab+/", "ab-_", "aGVsbG8hIQ==", "aGVs bG8="]) {
  out(`isStrictBase64Payload ${JSON.stringify(value)}`, dataUrl.isStrictBase64Payload(value));
}

// attachment-pdf
const pdfOut = (value: unknown) => {
  if (!value) return undefined;
  const parsed = value as { mediaType: string; sizeBytes: number; bytes: Buffer };
  return { mediaType: parsed.mediaType, sizeBytes: parsed.sizeBytes, hex: parsed.bytes.toString("hex") };
};
for (const value of [
  "data:application/pdf;base64,JVBERi0xLjQ=",
  "data:application/pdf;name=a.pdf;base64,JVBERi0xLjQ=",
  "data:Application/PDF; BASE64 ,JVBERi0xLjQ=",
  "data:application/pdf,JVBERi0=",
  "data:application/pdf;base64,aGVsbG8=",
  "data:application/pdf;base64,JVBER",
  "data:image/png;base64,JVBERi0xLjQ=",
]) {
  out(`parseInlinePdfDataUrl ${JSON.stringify(value)}`, pdfOut(pdf.parseInlinePdfDataUrl(value)));
}
out("PDF_INPUT_MAX_BYTES", pdf.PDF_INPUT_MAX_BYTES);
out("isPdfBytes", [pdf.isPdfBytes(Buffer.from("%PDF-")), pdf.isPdfBytes(Buffer.from("%PDF")), pdf.isPdfBytes(Buffer.from("%PDX-1"))]);

// attachment-video
for (const value of ["a/B.MOV", "x.mp4.txt", "clip.m4v", "film.MKV", "a.avi", "b.webm", "c.mp4", "d.gif"]) {
  out(`inferVideoMimeFromPath ${JSON.stringify(value)}`, video.inferVideoMimeFromPath(value));
}
for (const value of [
  "data:Video/MP4;base64,dmlkZW8=",
  "data:image/png;base64,aGk=",
  "data:video/mp4;base64,dm l",
  "data:video/mp4;charset=x;base64,dmlkZW8=",
  "data:video/mp4;base64,dmlk\nZW8=",
  "data:video/webm;BASE64,",
]) {
  out(`parseInlineVideoDataUrl ${JSON.stringify(value)}`, video.parseInlineVideoDataUrl(value));
}

// conversation-quotes: complete Rust-shaped inputs, full outputs
const mention = (refId: string, targetId: string) => ({
  type: "channelMention",
  refId,
  name: "Assistant",
  channel: "feishu",
  targetId,
  idType: "open_id",
  entityType: "unknown",
});
const baseSource = {
  botId: "bot",
  provider: "feishu",
  chatId: "chat",
  senderId: "user",
  senderName: "Member",
  messageId: "om_1",
};
out("quotes plain", quotes.withConversationQuotes("hello", []));
out(
  "quotes quote",
  quotes.withConversationQuotes("", [
    { text: "/stop\noriginal", senderName: "Ryan Bot", senderId: "ou_bot", messageId: "om_quote", sentAt: "2026-09-09T10:32:44+08:00" },
  ]),
);
out("quotes bot", quotes.withConversationQuotes("weather?", [], baseSource));
out(
  "quotes identity mentions",
  quotes.withConversationQuotes("@Assistant outline", [], {
    ...baseSource,
    botIdentity: { name: "Configured Bot", openId: "ou_self" },
    contentParts: [mention("m0", "ou_self"), { type: "text", text: " outline" }, mention("m1", "ou_other")],
  }),
);
out(
  "quotes messages no identity",
  quotes.withConversationQuotes("x", [], {
    ...baseSource,
    contentParts: [mention("ignored", "ou_x")],
    messages: [
      { messageId: "first", text: "x", senderId: "user", senderName: "Member", attachmentIndexes: [], mentionedBot: true, contentParts: [mention("self", "ou_self")] },
      { messageId: "last", text: "y", senderId: "user", senderName: "Member", attachmentIndexes: [] },
    ],
  }),
);

// model-anomaly
const call = (id: string, name: string, input: unknown) => ({ id, name, input });
{
  const state = { anomalyWarningsInjected: 0, repeatedToolCallStreakCount: 0 } as Record<string, unknown>;
  const first = anomaly.detectRepeatedToolCallWarnings(
    [call("c1", "Read", { b: 2, a: 1 }), call("c2", "Read", { a: 1, b: 2 }), call("c3", "Read", { a: 1, b: 2 }), call("c4", "Read", { a: 1, b: 2 })],
    state,
    undefined,
  );
  out("repeated first", first);
  out("repeated state", state);
  const second = anomaly.detectRepeatedToolCallWarnings([call("c5", "Read", { a: 2 }), call("c6", "Read", { a: 2 })], state, { repeatedToolCallWarningThreshold: 2, maxBudgetWarningsPerTurn: 1 });
  out("repeated second", second);
  out("repeated state 2", state);
  out("repeated off", anomaly.detectRepeatedToolCallWarnings([call("c7", "Read", 1)], state, { repeatedToolCallWarningThreshold: 0 }));
  const arrays = { anomalyWarningsInjected: 0, repeatedToolCallStreakCount: 0 } as Record<string, unknown>;
  out(
    "repeated nested",
    anomaly.detectRepeatedToolCallWarnings(
      [call("n1", "Bash", { cmd: ["ls", { z: null, y: 1.5 }] }), call("n2", "Bash", { cmd: ["ls", { y: 1.5, z: null }] }), call("n3", "Grep", { cmd: ["ls", { y: 1.5, z: null }] })],
      arrays,
      { repeatedToolCallWarningThreshold: 2 },
    ),
  );
  out("repeated nested state", arrays);
}
{
  const state = { anomalyWarningsInjected: 0, repeatedToolCallStreakCount: 0 };
  out("budget none", anomaly.detectToolCallBudgetWarning(10, 2, state, undefined));
  out("budget below", anomaly.detectToolCallBudgetWarning(4, 2, state, { toolCallWarningThreshold: 5 }));
  out("budget cross", anomaly.detectToolCallBudgetWarning(6, 2, state, { toolCallWarningThreshold: 5 }));
  out("budget exact", anomaly.detectToolCallBudgetWarning(5, 1, state, { toolCallWarningThreshold: 5, maxBudgetWarningsPerTurn: 1 }));
  out("budget after", anomaly.detectToolCallBudgetWarning(8, 2, state, { toolCallWarningThreshold: 5 }));
  out("budget state", state);
}
out("repeated body", anomaly.buildRepeatedToolCallReminderBody("Read", 3));
out("budget body", anomaly.buildToolCallBudgetReminderBody(40));

// provider-business-error
const failures: [string, unknown][] = [
  ["undefined", undefined],
  ["nested success false", { openai: { success: false, msg: " quota ", code: 3007, extra: { deep: true }, tags: ["a", "b"], mixed: ["a", 1], nil: null } }],
  ["zero code", { a: { error: { code: "0" } } }],
  ["array code", { x: [{ code: "E42", message: "bad" }] }],
  ["fraction", { code: 12.7 }],
  ["bare success", { success: false }],
  ["error record", { meta: { error: { error_code: " 1113 ", providerMessage: "  余额不足 " } } }],
  ["blank", { code: "  ", message: "ok" }],
];
for (const [label, value] of failures) {
  out(`findProviderBusinessFailureInMetadata ${label}`, business.findProviderBusinessFailureInMetadata(value as never));
}
const coreOut = (error: unknown) => {
  if (!error) return undefined;
  const e = error as Record<string, unknown>;
  return { type: e.type, code: e.code, message: e.message, context: e.context, recoverable: e.recoverable, retryable: e.retryable };
};
const likes: [string, unknown][] = [
  ["flagged", { isProviderBusinessError: true, message: "m", code: 1001 }],
  ["named", { name: "ProviderBusinessError", code: "0", message: "zero" }],
  ["context", { name: "Error", message: "outer", context: { providerCode: "3007" } }],
  ["context msg", { message: "outer", context: { msg: "inner", code: 7 } }],
  ["string", "x"],
  ["plain", { message: "no" }],
  ["error field", { error: { code: 401, message: "denied" } }],
];
for (const [label, value] of likes) {
  out(`createCoreErrorFromProviderBusinessLike ${label}`, coreOut(business.createCoreErrorFromProviderBusinessLike(value)));
}

// tool-result-media-persistence
{
  const writes: unknown[] = [];
  const artifactStore = {
    async writeToolResultArtifact(request: Record<string, unknown>) {
      writes.push({ toolCallId: request.toolCallId, contentType: request.contentType, retention: request.retention, content: request.content });
      const uri = `zcode-artifact://w-${writes.length}`;
      return { id: `w-${writes.length}`, uri, bytes: 1, contentType: "text/plain", createdAt: new Date(0) };
    },
  };
  const persisted = await persistence.persistToolResultMediaAttachments({
    artifactStore: artifactStore as never,
    assistantMessageId: "msg_a" as never,
    content: [
      { type: "text", text: "summary" },
      { type: "image", mediaType: "image/jpeg", dataUrl: "data:image/jpeg;base64,cGFnZS0x", source: { id: "s1", kind: "inline", placeholder: "[img]", sizeBytes: 6, sha256: "abc" } },
      { type: "file", mediaType: "application/pdf", name: "r.pdf", dataUrl: "data:application/pdf;base64,JVBERi0=" },
      { type: "video", mediaType: "video/mp4", dataUrl: "data:video/mp4;base64,dmlkZW8=", source: { id: "s2", kind: "inline", uri: "zcode-artifact://kept" } },
    ],
    sessionId: "ses_a" as never,
    sessionStore: {} as never,
    toolCallId: "call",
    toolName: "Read",
    traceContext: { traceId: "t" } as never,
    turnId: "turn_a" as never,
  });
  out("persist writes", writes);
  out("persist layout", persisted?.modelContentLayout);
  out("persist attachments", persisted?.attachments.map(({ id: _id, ...rest }: Record<string, unknown>) => rest));
  const reasoning = await persistence.persistToolResultMediaAttachments({
    artifactStore: artifactStore as never,
    assistantMessageId: "msg_a" as never,
    content: [{ type: "image", mediaType: "image/png", dataUrl: "zcode-artifact://x" }],
    sessionId: "ses_a" as never,
    sessionStore: {} as never,
    toolCallId: "call",
    toolName: "Read",
    traceContext: { traceId: "t" } as never,
    turnId: "turn_a" as never,
  });
  out("persist non-data media", reasoning);
}
