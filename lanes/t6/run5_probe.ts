// Run 5 probe of lane t6: prints the values the Rust tests pin.
// Run from lanes/t6/scratch: ../../../x js <absolute path of this file>
const ROOT =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";

const conversation = await import(`${ROOT}/conversation.ts`);
const budget = await import(`${ROOT}/media-budget.ts`);
const provider = await import(`${ROOT}/provider-request-messages.ts`);

const out = (label: string, value: unknown) => console.log(`${label} => ${JSON.stringify(value)}`);

// conversation
const msgs = [
  { role: "user", content: "a" },
  { role: "assistant", content: "b" },
  { role: "user", content: " \n<system-reminder>x</system-reminder>" },
];
out("conv latest", conversation.findLatestRealUserMessageIndex(msgs));
out("conv latest none", conversation.findLatestRealUserMessageIndex([msgs[1], msgs[2]]));
out("conv meta", conversation.isMetaUserContextMessage(msgs[2]));
out("conv browser none", conversation.formatBrowserAmbientUserInput("do it"));
out("conv browser zero", conversation.formatBrowserAmbientUserInput("do it", { tabCount: 0 }));
out("conv browser one", conversation.formatBrowserAmbientUserInput("do it", { tabCount: 1 }));
out(
  "conv browser url",
  conversation.formatBrowserAmbientUserInput("do it", { tabCount: 3, currentUrl: "https://example.com/" }),
);
const image = { type: "image", mediaType: "image/png", dataUrl: "data:image/png;base64,AAAA" };
const video = { type: "video", mediaType: "video/mp4", dataUrl: "data:video/mp4;base64,BBBB" };
const att = (contentBlock: unknown, mime: string) => ({ contentBlock, mime, url: "", metadata: {} });
out("conv content empty", conversation.buildUserContentFromTurn("hi", []));
out(
  "conv content media",
  conversation.buildUserContentFromTurn("hi", [att(video, "video/mp4"), att(image, "image/png")]),
);
out("conv content media no text", conversation.buildUserContentFromTurn("", [att(image, "image/png")]));

// media budget
const bmsgs = [
  { role: "user", content: [image, { type: "text", text: "first" }] },
  { role: "assistant", content: "ok" },
  {
    role: "user",
    content: [{ type: "text", text: "second" }, { type: "image", mediaType: "image/png", dataUrl: "data:image/png;base64,CCCCCCCC" }],
  },
];
out("budget fits", budget.projectMessagesForMediaBudget(bmsgs, { maxMediaBytes: 1000 }));
out("budget omit", budget.projectMessagesForMediaBudget(bmsgs, { maxMediaBytes: 40 }));
out("budget no protect", budget.projectMessagesForMediaBudget(bmsgs, { maxMediaBytes: 40, preserveLatestUserMedia: false }));
out("budget index 0", budget.projectMessagesForMediaBudget(bmsgs, { maxMediaBytes: 40, latestRealUserMessageIndex: 0 }));
for (const max of [10, -1]) {
  try {
    budget.projectMessagesForMediaBudget(bmsgs, { maxMediaBytes: max });
  } catch (error: any) {
    out(`budget error ${max}`, { code: error.code, message: error.message, context: error.context });
  }
}

// media observability (module-private functions cut from the original and type-stripped)
{
  const source = await Bun.file(`${ROOT}/media-observability.ts`).text();
  const tail = source.slice(source.indexOf("function summarizeResolvedTurnAttachment"));
  const js = new Bun.Transpiler({ loader: "ts" }).transformSync(tail);
  const obs = new Function(
    `${js}; return { summarizeResolvedTurnAttachment, collectMediaBlockSummaries, classifyAttachmentUrl, countBy };`,
  )();
  const fileBlock = { type: "file", mediaType: "application/pdf", dataUrl: "data:application/pdf;base64,QUJD" };
  const sourced = {
    type: "image",
    mediaType: "image/jpeg",
    dataUrl: "data:image/jpeg;base64,/9j/",
    source: { id: "a1", kind: "inline", placeholder: "[Image #1]" },
  };
  out("obs summary image", obs.summarizeResolvedTurnAttachment(
    { contentBlock: sourced, mime: "image/jpeg", url: "zcode-artifact://x", filename: "a.jpg", metadata: { sizeBytes: 3, artifactUri: "zcode-artifact://x", storageKind: "artifact" } },
    0,
  ));
  out("obs summary text", obs.summarizeResolvedTurnAttachment(
    {
      contentBlock: { type: "text", text: "body" },
      mime: "text/plain",
      url: "data:text/plain;base64,Ym9keQ==",
      source: { type: "file", path: "/w/a.txt", text: { value: "@a.txt", start: 0, end: 6 } },
      metadata: { errorCode: "E1" },
    },
    1,
  ));
  out("obs summary file", obs.summarizeResolvedTurnAttachment({ contentBlock: fileBlock, mime: "application/pdf", url: "", metadata: {} }, 2));
  out("obs collect", obs.collectMediaBlockSummaries([
    { role: "user", content: [sourced, { type: "text", text: "t" }, fileBlock, { ...fileBlock, text: "extracted" }] },
    { role: "assistant", content: "plain" },
  ]));
  out("obs urls", ["", "zcode-artifact://a", "data:x", "https://a"].map(obs.classifyAttachmentUrl));
}

// turn errors
{
  const te = await import(`${ROOT}/turn-errors.ts`);
  const deps = await import(`${ROOT}/../deps.ts`);
  const brief = (e: any) =>
    e === undefined ? "undefined" : { name: e.name, type: e.type, code: e.code, message: e.message, context: e.context, recoverable: e.recoverable, retryable: e.retryable, cause: e.cause === undefined ? undefined : { name: e.cause.name, message: e.cause.message, code: e.cause.code } };
  const aborted = new AbortController();
  aborted.abort();
  out("te abort reason", { name: aborted.signal.reason.name, message: aborted.signal.reason.message, code: aborted.signal.reason.code });
  const core = deps.createCoreError(deps.CoreErrorType.ModelError, "model down");
  out("te core name", core.name);
  const fault = te.createExternalTurnFaultError("HOST_FAULT", "host stopped");
  const faulted = new AbortController();
  faulted.abort(fault);
  const plain = new Error("boom");
  const wrapped = Object.assign(new Error("outer"), { cause: Object.assign(new Error("inner"), { code: "ABORT_ERR" }) });
  const ctx = Object.assign(new Error("prompt is too long: 300000 tokens > 200000 maximum"), {});
  out("te fail plain", brief(te.createTurnFailureError(plain, undefined, "Turn execution failed")));
  out("te fail aborted", brief(te.createTurnFailureError(plain, aborted.signal, "Turn execution failed")));
  out("te fail fault signal", brief(te.createTurnFailureError(plain, faulted.signal, "Turn execution failed")));
  out("te fail fault cause", brief(te.createTurnFailureError(Object.assign(new Error("x"), { cause: fault }), undefined, "Turn execution failed")));
  out("te fail core model", brief(te.createTurnFailureError(core, undefined, "Turn execution failed")));
  out("te fail core model other", brief(te.createTurnFailureError(core, undefined, "Compact failed")));
  out("te fail context", brief(te.createTurnFailureError(ctx, undefined, "Turn execution failed")));
  out("te fail wrapped abort", brief(te.createTurnFailureError(wrapped, undefined, "Turn execution failed")));
  out("te cancelled of cancelled", brief(te.createTurnCancelledError(deps.createCoreError(deps.CoreErrorType.TurnCancelled, "already"))));
  out("te is cancel", [
    te.isTurnCancellationError(plain),
    te.isTurnCancellationError(plain, aborted.signal),
    te.isTurnCancellationError(plain, faulted.signal),
    te.isTurnCancellationError(wrapped),
    te.isTurnCancellationError(Object.assign(new Error("m"), { code: "MODEL_REQUEST_CANCELLED" })),
    te.isTurnCancellationError(Object.assign(new Error("m"), { code: "model_request_cancelled" })),
    te.isTurnCancellationError(Object.assign(new Error("m"), { name: "AbortError" })),
    te.isTurnCancellationError(deps.createCoreError(deps.CoreErrorType.TurnCancelled, "c")),
  ]);
  out("te turn cancelled type", deps.CoreErrorType.TurnCancelled);
}

// provider projection
const entries = [
  { message: { role: "user", content: "q1" }, metadata: { source: "real_user" } },
  {
    message: { role: "assistant", content: "", toolCalls: [{ id: "c1", name: "read", input: {} }] },
  },
  { message: { role: "tool", content: "out", toolCallId: "c1", toolName: "read" } },
  { kind: "attachment", content: "hook body", metadata: { source: "hook_context" } },
  { message: { role: "user", content: "q2" }, metadata: { source: "real_user" } },
  { kind: "attachment", content: "plan body", metadata: { source: "plan_file_reference" } },
  { message: { role: "assistant", content: "a2" } },
  { message: { role: "user", content: "stop" }, metadata: { source: "real_user", inputPresentation: "user_steer" } },
];
console.log(`provider entries => ${JSON.stringify(entries)}`);
for (const [label, options] of [
  ["mcs", { useMidConversationSystem: true }],
  ["plain", { useMidConversationSystem: false }],
  ["cache loaded", { applyCacheControl: true, loadedToolCallIds: new Set(["c1"]) }],
  ["cache skip", { applyCacheControl: true, skipCacheWrite: true }],
] as const) {
  const result = provider.buildProviderRequestMessages({ entries, ...options });
  out(`provider ${label} messages`, result.messages);
  out(`provider ${label} sources`, result.sourceEntries.map((entry: any) => entry === undefined ? null : JSON.stringify(entry)));
  out(`provider ${label} diagnostics`, result.diagnostics);
}
