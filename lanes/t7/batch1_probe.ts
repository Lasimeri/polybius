// What the original answers for the pure functions of lane t7's first batch: executor utils,
// display text bounds, published artifact lines, report sections, hook display metadata, the
// configured runner's input helpers and the workspace hook telemetry fields.
// Run from lanes/t7/scratch: ../../../x js ../batch1_probe.ts
const C = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/src";
const utils = await import(`${C}/tool/executor/utils.ts`);
const dt = await import(`${C}/tool/executor/display-text.ts`);
const wpa = await import(`${C}/tool/executor/workflow-published-artifacts.ts`);
const wa = await import(`${C}/tool/executor/workflow-artifact.ts`);
const bash = await import(`${C}/tool/executor/bash-result-display.ts`);
const dm = await import(`${C}/hooks/display-metadata.ts`);
const cri = await import(`${C}/hooks/configured-runner-input.ts`);
const tel = await import(`${C}/hooks/workspace-hook-telemetry.ts`);

const show = (label: string, value: unknown) => console.log(`${label}\t${JSON.stringify(value)}`);

console.log("# utils");
const many: Record<string, number> = {};
for (let i = 0; i < 25; i += 1) many[`k${i}`] = i;
show("summarize null", utils.summarizeInput(null));
show("summarize array", utils.summarizeInput([1, 2, 3]));
show("summarize object", utils.summarizeInput({ b: 1, "2": 0, a: 2 }));
show("summarize many", utils.summarizeInput(many));
show("summarize string", utils.summarizeInput("héllo\u{1F600}"));
show("summarize number", utils.summarizeInput(5));
show("summarize boolean", utils.summarizeInput(true));
show("preview string", utils.previewHookValue("x"));
show("preview object", utils.previewHookValue({ a: "é", n: 1.5 }));
show("preview empty", utils.previewHookValue(""));
const long = utils.previewHookValue("y".repeat(4001));
show("preview long", [long.length, long.slice(3995)]);
show("preview number", utils.previewHookValue(5));

console.log("# boundDisplayText");
for (const [value, max] of [
  ["hello", 10],
  ["abcdefghijklmnopqrstuvwxyz", 20],
  ["中文中文中文", 20],
  ["中文中文中文中文", 20],
  ["\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}", 23],
  ["hello world", 5],
] as const) {
  show(`bound ${JSON.stringify(value)} ${max}`, dt.boundDisplayText(value, max));
}

console.log("# published artifacts");
const arts = [
  { id: "a1", kind: "file", version: 2, contentType: "text/plain", bytes: 120, title: " Notes " },
  { id: "c1", kind: "chart", version: 1, itemCount: 1 },
  { id: "t1", kind: "table", version: 3, itemCount: 4, title: "   " },
  { id: "r1", kind: "markdown", version: 1, primary: true, description: " the report ", contentType: "" },
  { id: "w1", kind: "weird", version: 1 },
  { id: "x".repeat(65), kind: "file", version: 1 },
  { id: "v0", kind: "board", version: 0 },
  { id: "f2", kind: "file", version: 1.5 },
  { id: "ct", kind: "file", version: 1, contentType: "m".repeat(256), title: "T".repeat(130) },
];
for (const artifact of arts) show(`line ${artifact.id.slice(0, 4)}`, wpa.formatPublishedArtifactLine(artifact));
show("notification 3", wpa.buildWorkflowArtifactsNotificationSection(arts, 3));
show("notification none", wpa.buildWorkflowArtifactsNotificationSection([], 3) ?? null);
show("manifest", wpa.buildWorkflowArtifactsManifestSection(arts));
show("manifest bad only", wpa.buildWorkflowArtifactsManifestSection([arts[4]]) ?? null);
show("manifest one", wpa.buildWorkflowArtifactsManifestSection([arts[0]]));
show(
  "summaries",
  wpa.toPublishedArtifactSummaries([
    { id: "a", kind: "file", version: 1, title: "A", versions: [{ bytes: 1 }, { bytes: 99 }], primary: true },
    { id: "b", kind: "chart", version: 2, itemCount: 7, contentType: "x/y", description: "d" },
    null,
    "nope",
    { id: "c", kind: "file" },
    { id: "d", kind: "file", version: 1, versions: [null], primary: "yes" },
  ]),
);
show("summaries empty", wpa.toPublishedArtifactSummaries([null]) ?? null);
show("summaries not array", wpa.toPublishedArtifactSummaries({}) ?? null);

console.log("# report sections");
const items = ["short", { a: 1 }, "z".repeat(2500), 7, null];
show("reports notification", wa.buildWorkflowReportsNotificationSection(items, 11));
show("reports notification no total", wa.buildWorkflowReportsNotificationSection(["one"]));
const big = Array.from({ length: 6 }, (_, i) => `${i}`.repeat(1990));
const bigSection = wa.buildWorkflowReportsNotificationSection(big);
show("reports budget", [bigSection.count, bigSection.shown, bigSection.preview.length]);
show("reports single huge", wa.buildWorkflowReportsNotificationSection(["q".repeat(9000)]).preview.length);
const manyItems = Array.from({ length: 10 }, (_, i) => (i === 0 ? "w".repeat(600) : `item ${i}`));
show("reports manifest", wa.buildWorkflowReportsManifestSection(manyItems, 3));
show("reports none", wa.buildWorkflowReportsNotificationSection([]) ?? null);

console.log("# bash display");
const base = { stdout: "head", stderr: "", interrupted: false, isImage: false, status: "completed" };
const multi = bash.createBashResultDisplay({ ...base, stdout: `a${"中".repeat(60000)}`, persistedOutputPath: "/file" });
show("bash multibyte", [multi.output.length, Buffer.byteLength(multi.output), multi.truncated, multi.outputPath]);
show("bash raw path", bash.createBashResultDisplay({ ...base, rawOutputPath: "/raw", stderr: "e" }));
show("bash invalid", bash.createBashResultDisplay({ stdout: 1 }) ?? null);
show("bash structured", bash.createBashResultDisplay({ ...base, stdoutTruncated: true, structuredContent: [{}] }) ?? null);

console.log("# display metadata");
for (const text of [
  "curl https://user:pass@example.com/x",
  "curl -H 'Authorization: Bearer abc123' https://e.com",
  "https://e.com/?api_key=XYZ&x=1&my-token=q",
  "authorization = \"secret value\" next",
  "{\"api_key\": \"v1\", 'db_password': 'v2'}",
  "export GITHUB_TOKEN=ghp_1 and\nSECRET: s2",
  "tool --password hunter2 --secret 'a b' --other x",
  "",
  "nothing sensitive here",
]) {
  show(`sanitize ${JSON.stringify(text)}`, dm.sanitizeHookDisplayText(text));
}
const plugin = { dataPath: "/d", id: "pid", name: "pname", rootPath: "/r", sourcePath: "/src/plugin.json" };
show(
  "descriptor process",
  dm.createHookExecutionDescriptor(
    { type: "process", command: "/bin/run", args: ["a b", "--k=v", "$X", "é"], plugin, statusMessage: "Running" },
    5000,
    (value: string) => value.replace("$X", "expanded"),
  ),
);
show(
  "descriptor command",
  dm.createHookExecutionDescriptor({ type: "command", command: "echo token=abc", async: true, source: { kind: "project", path: "/p/.zcode" } }, 60000),
);
show("descriptor internal", dm.createHookExecutionDescriptor({ type: "command", command: "x" }, 1));

console.log("# configured runner input");
const baseInput = {
  agentName: "main",
  cwd: "",
  mode: "build",
  sessionId: "s-1",
  timestamp: "2026-01-01T00:00:00.000Z",
  traceId: "t-1",
};
const failure = {
  ...baseInput,
  hookEventName: "PostToolUseFailure",
  error: { message: "boom", type: "tool_error" },
  isInterrupt: false,
  toolCallId: "call-1",
  toolInput: { a: 1 },
  toolName: "Bash",
};
const pluginCtx = { dataPath: "/data", id: "p1", name: "Plug", rootPath: "/root" };
show("overlay none", cri.createPluginEnvOverlay(undefined, failure, "/wd"));
show("overlay plugin", cri.createPluginEnvOverlay(pluginCtx, { ...failure, cwd: "/cwd" }, "/wd"));
show(
  "expand",
  cri.expandPluginVariables("${CLAUDE_PLUGIN_ROOT}/x ${ZCODE_SESSION_ID} ${CLAUDE_PROJECT_DIR} ${UNKNOWN} $HOME", pluginCtx, failure, "/wd"),
);
show("expand no plugin", cri.expandPluginVariables("${ZCODE_PLUGIN_ROOT}:${CLAUDE_CODE_SESSION_ID}", undefined, failure, "/wd"));
try {
  cri.expandPluginVariables("${ZCODE_SKILL_DIR}", undefined, failure, "/wd");
} catch (error) {
  show("expand skill", [error.type, error.message, error.context, error.recoverable]);
}
show("timeout process", cri.resolveHookTimeoutMs({ type: "process", command: "x", timeoutMs: 1500.4 }, 60000));
show("timeout command seconds", cri.resolveHookTimeoutMs({ type: "command", command: "x", timeout: 2.5 }, 60000));
show("timeout default", cri.resolveHookTimeoutMs({ type: "command", command: "x" }, 0.2));
const stdins = [
  failure,
  { ...baseInput, agentName: undefined, hookEventName: "Stop", responsePreview: "pre", stopHookActive: true, toolCallCount: 2 },
  { ...baseInput, hookEventName: "UserPromptSubmit", prompt: "hi \"there\"" },
  {
    ...baseInput,
    hookEventName: "PermissionRequest",
    reason: "r",
    requestId: "q",
    riskLevel: "low",
    toolCallId: "c",
    toolInput: {},
    toolName: "Write",
  },
];
for (const input of stdins) {
  const result = await cri.createCompatibleHookStdin(input);
  const parsed = JSON.parse(result.value);
  const transcript = await Bun.file(parsed.transcript_path).text();
  parsed.transcript_path = "<path>";
  parsed.transcriptPath = "<path>";
  show(`stdin ${input.hookEventName}`, parsed);
  show(`transcript ${input.hookEventName}`, transcript);
  await result.cleanup();
}

console.log("# telemetry");
show("identity summary", tel.workspaceIdentitySummary("local:/workspace"));
show("digest summary", [tel.digestSummary("abc"), tel.digestSummary("0123456789abcdef")]);
const records: unknown[] = [];
const logger = { info: (message: string, context: unknown) => records.push([message, context]) };
tel.emitWorkspaceHookTelemetry(logger, "workspace_hook.revoked", {
  workspaceIdentity: "local:/workspace",
  bundleDigest: "c".repeat(64),
  declarationDigest: "short",
  reasonCode: "workspace_hooks_revoked",
  source: "",
  action: "revoke",
  generation: 0,
  errorMessage: "e".repeat(310),
  revokedCount: 2,
});
tel.emitWorkspaceHookTelemetry(logger, "workspace_hook.feature_disabled");
show("telemetry records", records);
