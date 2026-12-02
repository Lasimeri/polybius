// Prints what the original runtime helpers answer for the cases pinned in the tests of lane t6's
// batch 2. Run: ./x js lanes/t6/batch2_probe.ts
const H =
  "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src/runtime/helpers";
const commands = await import(`${H}/commands.ts`);
const usage = await import(`${H}/context-usage-breakdown.ts`);
const changes = await import(`${H}/turn-file-changes.ts`);
const image = await import(`${H}/attachment-image.ts`);
const compact = await import(`${H}/compact-media.ts`);
const allowlist = await import(`${H}/tool-allowlist.ts`);
const errors = await import(`${H}/model-errors.ts`);

const out = (label: string, value: unknown) =>
  console.log(`${label} => ${value === undefined ? "undefined" : JSON.stringify(value)}`);

// commands
for (const input of ["/compact", "  /compact   keep the plan  ", "/compact    ", "/compactx", "hello"]) {
  const value = commands.parseCompactCommand(input);
  out(`parseCompactCommand ${JSON.stringify(input)}`, value === null ? "null" : value === undefined ? "undefined" : value);
}
for (const input of [
  "/fork", "/fork latest", "/fork  cp_1 ", "/rewind", "/rewind status", "/rewind help", "/rewind -h",
  "/rewind fork", "/rewind fork cp_2", "/rewind cascade message msg_1", "/rewind cascade code msg_2",
  "/rewind cascade nope msg_3", "/rewind code  msg_4", "/rewind both msg_5", "/rewind workspace msg_6",
  "/rewind latest", "/rewind cp_9", "/rewind a b c", "/rewindx", "text",
]) {
  out(`parseRewindCommand ${JSON.stringify(input)}`, commands.parseRewindCommand(input));
}

// context-usage-breakdown
const metric = { chars: 10, tokens: 3, tokenMethod: "estimated", confidence: "high", tokenizer: "o200k" };
const category = { ...metric, name: "Skills", percentTokens: 12.5, source: "skills" };
out("buildCategoryBreakdown hit", usage.buildCategoryBreakdown(new Map([["skills", category]]), "skills", []));
out("buildCategoryBreakdown miss", usage.buildCategoryBreakdown(new Map([["skills", category]]), "messages", []));
out("sectionContributor", usage.sectionContributor("system_prompt", { ...metric, cacheHint: "stable", injectionTarget: "system", name: "env", source: "runtime" }));
out("toolContributor", usage.toolContributor("mcp_tool_schemas", { ...metric, name: "mcp__x__y", readOnly: true, serverName: "x", sideEffectScope: "none", source: "mcp_tool" }));
out("skillContributor", usage.skillContributor("skills", { ...metric, name: "pdf", path: "/s/pdf", scope: "user", source: "skill" }));
out("messageRoleContributor", usage.messageRoleContributor({ ...metric, count: 4, role: "user" }));

// turn-file-changes
{
  const map = new Map();
  changes.recordTurnFileChange(map, { beforeContent: "a\nb\n", afterContent: "a\nc\nd\n", path: "src/b.ts", structuredPatch: [{ oldStart: 1, oldLines: 2, newStart: 1, newLines: 3, lines: [" a", "-b", "+c", "+d"] }], toolName: "Write" });
  changes.recordTurnFileChange(map, { beforeContent: null, path: "A.md", structuredPatch: [{ oldStart: 0, oldLines: 0, newStart: 1, newLines: 2, lines: ["+x", "+y"] }], toolName: "Edit" });
  changes.recordTurnFileChange(map, { beforeContent: null, path: "A.md", structuredPatch: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ["-x", "+z"] }], toolName: "Bash" });
  changes.recordTurnFileChange(map, { beforeContent: null, afterContent: "new\n", path: "_c.txt", structuredPatch: [], toolName: "Write" });
  changes.recordTurnFileChange(map, { beforeContent: "x", path: "src/b.ts", structuredPatch: [], toolName: "Edit" });
  out("recorded", [...map.values()].map((entry) => ({ ...entry, toolNames: [...entry.toolNames] })));
  out("summary", changes.buildTurnFileChangeSummary(map));
  out("summary empty", changes.buildTurnFileChangeSummary(new Map()));
}

// attachment-image
for (const path of ["a.JPG", "b.jpeg", "c.gif", "d.WebP", "e.bmp", "f"]) out(`inferImageMimeFromPath ${path}`, image.inferImageMimeFromPath(path));
out("prepare no port", await image.prepareImageDataUrl("data:image/png;base64,aGk=", "image/png", { traceContext: { traceId: "t" } }));
out("prepare empty payload", await image.prepareImageDataUrl("data:image/png;base64,", "image/png", { traceContext: { traceId: "t" } }));
out("prepare not base64", await image.prepareImageDataUrl("data:image/png,aGk=", "image/png", { traceContext: { traceId: "t" } }));

// compact-media
{
  const messages = [
    { role: "system", content: "sys" },
    { role: "user", content: [
      { type: "text", text: "look" },
      { type: "image", mediaType: "image/png", dataUrl: "data:image/png;base64,aGk=" },
      { type: "video", mediaType: "video/mp4", dataUrl: "data:video/mp4;base64,aGk=" },
      { type: "file", mediaType: "application/pdf", dataUrl: "data:application/pdf;base64,aGk=" },
      { type: "file", mediaType: "text/plain", uri: "file:///x", text: "body" },
      { type: "file", mediaType: "application/pdf", uri: "zcode-artifact://doc" },
      { type: "file", mediaType: "application/pdf", name: "empty" },
    ] },
    { role: "assistant", content: [{ type: "text", text: "ok" }] },
  ];
  const projection = compact.projectCompactMediaForRetry(messages);
  out("compact projection", projection);
  out("compact same", projection.messages[2] === messages[2]);
}

// tool-allowlist
out("disallowed plain", allowlist.resolveRuntimeDisallowedTools({ toolDisallowlist: ["Bash"] }));
out("disallowed none", allowlist.resolveRuntimeDisallowedTools({}));
out("disallowed workflow child", allowlist.resolveRuntimeDisallowedTools({ taskType: "workflow_child", toolDisallowlist: ["Bash", "SaveWorkflow"] }));
out("disallowed workflow child none", allowlist.resolveRuntimeDisallowedTools({ taskType: "workflow_child" }));
out("dynamic on", allowlist.resolveRuntimeDynamicWorkflowToolsIncluded({ config: {}, dynamicWorkflowToolsActivated: true }));
out("dynamic disabled", allowlist.resolveRuntimeDynamicWorkflowToolsIncluded({ config: { dynamicWorkflowEnabled: false }, dynamicWorkflowToolsActivated: true }));
out("dynamic inactive", allowlist.resolveRuntimeDynamicWorkflowToolsIncluded({ config: { dynamicWorkflowEnabled: true }, dynamicWorkflowToolsActivated: false }));
out("allow none", allowlist.resolveBuiltInToolAllowlist({}));
out("allow alias", allowlist.resolveBuiltInToolAllowlist({ toolAllowlist: ["Read", "web_search"] }));
out("allow subagent", allowlist.resolveBuiltInToolAllowlist({ taskType: "subagent_child", toolAllowlist: ["Read"] }));
out("allow subagent has", allowlist.resolveBuiltInToolAllowlist({ taskType: "subagent_child", toolAllowlist: ["RespondToCoordinator", "Read"] }));
out("allow explore", allowlist.resolveBuiltInToolAllowlist({ toolset: "explore" }));
out("allow explore filter", allowlist.resolveBuiltInToolAllowlist({ toolset: "explore", toolAllowlist: ["Read", "Write", "web_search", "Grep"] }));
out("allow explore subagent", allowlist.resolveBuiltInToolAllowlist({ toolset: "explore", taskType: "subagent_child", toolAllowlist: ["Write"] }));

// model-errors
const core = (error: unknown) => {
  const e = error as Record<string, unknown>;
  return { type: e.type, code: e.code, message: e.message, context: e.context, recoverable: e.recoverable, retryable: e.retryable };
};
out("readRawFinishReason", [errors.readRawFinishReason(undefined), errors.readRawFinishReason({ rawFinishReason: "length" }), errors.readRawFinishReason({ rawFinishReason: 3 })]);
out("isContextExceededFinishReason", [
  errors.isContextExceededFinishReason("stop", undefined),
  errors.isContextExceededFinishReason(" Context_Length_Exceeded ", undefined),
  errors.isContextExceededFinishReason(undefined, "prompt_too_long"),
  errors.isContextExceededFinishReason("MODEL_CONTEXT_EXCEEDED", undefined),
]);
out("finish error", core(errors.createModelContextExceededFinishError({ finishReason: "length", rawFinishReason: undefined })));
out("rapid refill", core(errors.createCompactRapidRefillError({ consecutiveRapidRefills: 3, maxConsecutiveRapidRefills: 3, toolTurnThreshold: 2, toolTurnsSinceCompact: 1 })));
out("suspicious", [
  errors.isSuspiciousEmptyModelResult("length", 0, 0, undefined),
  errors.isSuspiciousEmptyModelResult("stop", 0, 0, undefined),
  errors.isSuspiciousEmptyModelResult(" Tool_Calls ", 0, 0, undefined),
  errors.isSuspiciousEmptyModelResult(undefined, 0, 0, { inputTokens: 0, outputTokens: 0 }),
  errors.isSuspiciousEmptyModelResult(undefined, 0, 0, { inputTokens: 5 }),
  errors.isSuspiciousEmptyModelResult(undefined, 0, 0, { totalTokens: 0, inputTokens: 5 }),
  errors.isSuspiciousEmptyModelResult("other", 1, 0, undefined),
  errors.isSuspiciousEmptyModelResult("other", 0, 1, undefined),
]);
out("suspicious error", core(errors.createSuspiciousEmptyModelResultError(undefined, "x", { modelId: "m", providerId: "p" })));
out("suspicious error bare", core(errors.createSuspiciousEmptyModelResultError("other", undefined)));
out("diagnostics", errors.buildSuspiciousEmptyDiagnostics({ finishReason: undefined, providerMetadata: { b: 1, a: { success: false, msg: "busy", code: 1305 } }, rawFinishReason: "r" }));
out("diagnostics bare", errors.buildSuspiciousEmptyDiagnostics({ finishReason: "f", providerMetadata: undefined, rawFinishReason: undefined, outboundHeaderKeys: ["x-a"] }));
for (const metadata of [undefined, { ok: true }, { zai: { code: 3007, message: "plan" } }]) {
  try {
    errors.finalizeSuspiciousEmptyModelResult({ finishReason: "other", model: { modelId: "m", providerId: "p" }, providerMetadata: metadata, rawFinishReason: undefined });
  } catch (error) {
    out(`finalize ${JSON.stringify(metadata)}`, core(error));
  }
}
out("business none", errors.tryCreateProviderBusinessModelErrorFromMetadata({ ok: 1 }, undefined));
out("business", core(errors.tryCreateProviderBusinessModelErrorFromMetadata({ e: { success: false } }, { modelId: "m", providerId: "p" })));
const normalized = (value: unknown) => {
  const e = errors.normalizeStreamError(value) as Record<string, unknown>;
  return { name: e.name, message: e.message, type: e.type, code: e.code };
};
out("normalize string", normalized("boom"));
out("normalize number", normalized(42));
out("normalize null", normalized(null));
out("normalize object", normalized({ reason: "x" }));
out("normalize business", normalized({ isProviderBusinessError: true, message: "quota", code: 1113 }));
const walk = (value: unknown) => [errors.isModelContextExceededError(value), errors.isModelMediaTooLargeError(value)];
const cases: [string, unknown][] = [
  ["core", { type: "model_context_exceeded", code: "MODEL_CONTEXT_EXCEEDED", message: "m" }],
  ["code marker", { code: " Context_Window_Exceeded " }],
  ["stopReason", { stopReason: "prompt_too_long" }],
  ["message", { message: "This model's maximum context length was exceeded" }],
  ["message too long", { message: "Prompt is too long" }],
  ["context reason", { context: { reason: "context_exceeded" } }],
  ["cause chain", { cause: { lastError: { error: { code: "context_length_exceeded" } } } }],
  ["deep chain", { cause: { cause: { cause: { cause: { cause: { cause: { cause: { code: "prompt_too_long" } } } } } } } }],
  ["media type", { type: "image_too_large" }],
  ["media message", { message: "Image exceeds the limit" }],
  ["media context", { context: { code: "media_payload_too_large" } }],
  ["string", "context exceeded"],
  ["null cause", { cause: null, lastError: { reason: "document_too_large" } }],
];
for (const [label, value] of cases) out(`walk ${label}`, walk(value));
